//! The printed entries, and the comment that follows a statement: `// key=value …` with what
//! the JSON forms put beside `props` and the statement itself does not show.
use super::items::{Item, Placed};
use super::resolve::{effective, unexplained};
use super::{Entries, Entry, Line, Parent, Writer};
use crate::error::Result;
use crate::ocd::print;
use crate::reads::{compact, instances, path_data, states};
use crate::text_escape;
use fagent_storage::{Node, NodeKind, Token};
use serde_json::{json, Map, Value};

impl Entries for Writer<'_> {
    fn len(&self) -> usize {
        self.items.len()
    }

    fn entry(&self, offset: usize) -> Result<Option<Entry>> {
        let entry = match self.items.get(offset) {
            None => return Ok(None),
            Some(Item::Field(field, item)) => item_only(field, item.clone()),
            Some(Item::Token(token)) => {
                let resolved = &self.themes[self.source.theme][&token.id];
                match print::token(token) {
                    Some(line) => statement(line, self.token_facts(token, resolved)),
                    None => item_only("tokens", with_resolved(json!(token), resolved.clone())),
                }
            }
            Some(Item::Style(style)) => match print::style(style) {
                Some(line) => statement(line, Vec::new()),
                None => {
                    let tokens = &self.themes[self.source.theme];
                    let resolved =
                        super::super::tree_resources::resolve_style(&style.value, tokens);
                    item_only("styles", with_resolved(json!(style), resolved))
                }
            },
            Some(Item::Node(placed)) => self.node(placed),
        };
        Ok(Some(entry))
    }
}

impl Writer<'_> {
    /// What a token is worth when its line does not say it, because a branch is an alias or
    /// the read's theme is not the first value: `=<value>` at the read's theme, and
    /// `<theme>=<value>` where another theme in use gives a different one.
    fn token_facts(&self, token: &Token, resolved: &Value) -> Vec<String> {
        let first = token.value.get("default").unwrap_or(&token.value);
        let written = |theme: &str| token.value["themes"].get(theme).unwrap_or(first);
        let themes = self
            .themes
            .iter()
            .map(|(theme, values)| (theme, &values[&token.id]));
        if first == resolved && themes.clone().all(|(theme, value)| written(theme) == value) {
            return Vec::new();
        }
        let others = themes.filter(|(_, value)| *value != resolved);
        let others = others.map(|(theme, value)| format!("{theme}={}", print::scalar(value)));
        let own = format!("={}", print::scalar(resolved));
        std::iter::once(own).chain(others).collect()
    }

    fn node(&self, placed: &Placed) -> Entry {
        let source = &self.source;
        let node = placed.node;
        let shown = self.shown(placed);
        let index = match placed.definition {
            true => source.authored,
            false => source.index,
        };
        let parent = node.parent_id.as_deref().and_then(|id| index.get(id));
        let mut facts: Vec<_> = path_data::fact(node, source.req.properties.as_ref())
            .into_iter()
            .collect();
        facts.extend(self.theme(node, &shown));
        if placed.omitted > 0 {
            facts.push(format!("omittedChildren={}", placed.omitted));
        }
        if !placed.definition {
            facts.extend(self.bounds(&node.id));
        }
        facts.extend(self.resolved(placed, &shown));
        let line = print::node(node, &shown, parent, placed.index);
        let (text, item) = match line {
            Some(line) => (commented(line, facts), None),
            None => (
                super::elsewhere(&node.id),
                Some(("nodes".to_owned(), self.json(placed))),
            ),
        };
        let mut line = Line {
            text,
            id: item.is_none().then(|| node.id.clone()),
            parent: node.parent_id.as_ref().map(|id| Parent {
                id: id.clone(),
                open: self.open(id, placed.page),
            }),
        };
        if !placed.definition && source.req.instances.as_deref() != Some("expand") {
            self.virtual_children(node, &mut line.text);
        }
        Entry {
            line: Some(line),
            item,
        }
    }

    /// The props a statement prints. An instance always names its component and overrides; path
    /// data is printed only when asked for (`path_data`).
    fn shown(&self, placed: &Placed) -> Map<String, Value> {
        let mut shown = placed.node.props.as_object().cloned().unwrap_or_default();
        if let Some(keys) = self
            .source
            .req
            .properties
            .as_ref()
            .filter(|_| !placed.complete)
        {
            let instance = placed.node.kind == NodeKind::Instance;
            shown.retain(|key, _| {
                keys.contains(key) || (instance && matches!(&**key, "componentId" | "overrides"))
            });
        }
        if path_data::fact(placed.node, self.source.req.properties.as_ref()).is_some() {
            shown.remove(path_data::KEY);
        }
        shown
    }

    /// The theme in force at `id`: the read's own when the read did not resolve that node.
    fn theme_at(&self, id: Option<&str>) -> &str {
        let node = id.and_then(|id| self.source.resolved.get(id));
        node.map_or(self.source.theme, |n| effective(n))
    }

    /// `theme=…` when the nearest `theme` above does not tell it.
    fn theme(&self, node: &Node, shown: &Map<String, Value>) -> Vec<String> {
        let theme = self.theme_at(Some(&node.id));
        let written = shown.get("theme").and_then(Value::as_str);
        let expected = written.unwrap_or_else(|| self.theme_at(node.parent_id.as_deref()));
        let differs = (theme != expected).then(|| format!("theme={theme}"));
        differs.into_iter().collect()
    }

    /// The line that opens `parent`: the page itself the first time, else `@in`.
    fn open(&self, parent: &str, page: Option<&Node>) -> String {
        let page = page.and_then(|page| {
            let mut shown = page.props.as_object()?.clone();
            if let Some(keys) = &self.source.req.properties {
                shown.retain(|key, _| keys.contains(key));
            }
            print::node(page, &shown, None, None)
        });
        let theme = self.theme_at(Some(parent));
        let facts = (theme != self.source.theme).then(|| format!("theme={theme}"));
        let line = page.unwrap_or_else(|| format!("@in {parent}"));
        commented(line, facts.into_iter().collect())
    }

    /// `bounds=x,y,width,height` per viewport, once when they are all equal; nothing while no
    /// viewport is ready.
    fn bounds(&self, id: &str) -> Option<String> {
        let bounds = self.source.computed?.bounds.get(id)?;
        if bounds.iter().all(Value::is_null) {
            return None;
        }
        let texts: Vec<_> = once_if_equal(bounds).iter().map(bound).collect();
        Some(format!("bounds={}", texts.join(";")))
    }

    fn resolved(&self, placed: &Placed, shown: &Map<String, Value>) -> Vec<String> {
        let node = placed.node;
        let Some(resolved) = self.source.resolved.get(node.id.as_str()) else {
            return Vec::new();
        };
        let mut facts = Vec::new();
        // The props of an instance patch its component: its own values are no complete node.
        if node.kind != NodeKind::Instance {
            let tokens = &self.themes[effective(resolved)];
            let mut props = unexplained(shown, resolved, self.source.snapshot, tokens);
            if let Some(keys) = self
                .source
                .req
                .properties
                .as_ref()
                .filter(|_| !placed.complete)
            {
                props.retain(|key, _| keys.contains(key));
            }
            if !props.is_empty() {
                facts.push(format!(
                    "resolved={}",
                    text_escape::json(&Value::Object(props))
                ));
            }
        }
        let states = self.states(node);
        facts.extend(states.map(|s| format!("resolvedStates={}", text_escape::json(&s))));
        facts
    }

    fn states(&self, node: &Node) -> Option<Value> {
        let resolved = self.source.resolved.get(node.id.as_str())?;
        states::requested(self.source.req)
            .then(|| states::differing(&resolved.props, &node.kind))
            .flatten()
    }

    /// One comment line under a reference instance for each virtual child with a measurement.
    fn virtual_children(&self, node: &Node, text: &mut String) {
        let Some(computed) = self
            .source
            .computed
            .filter(|_| node.kind == NodeKind::Instance)
        else {
            return;
        };
        for (child, _) in instances::virtual_nodes(node, self.source.expanded) {
            let mut facts: Vec<_> = self.bounds(&child.id).into_iter().collect();
            let lines = computed.lines.get(&child.id).filter(|lines| {
                lines
                    .iter()
                    .any(|l| l.as_array().is_some_and(|l| !l.is_empty()))
            });
            facts.extend(lines.map(|lines| {
                let lines = json!(once_if_equal(lines));
                format!("lines={}", text_escape::json(&lines))
            }));
            if !facts.is_empty() {
                text.push_str(&format!("\n// {} {}", child.id, facts.join(" ")));
            }
        }
    }

    /// The object form of a node that OCD cannot say, with all that would follow its line.
    fn json(&self, placed: &Placed) -> Value {
        let node = placed.node;
        let mut value = json!(node);
        if let Value::Object(shown) = &mut value["props"] {
            *shown = self.shown(placed);
        }
        text_escape::annotate(&mut value);
        if let Some(resolved) = self.source.resolved.get(node.id.as_str()) {
            value["effectiveTheme"] = json!(effective(resolved));
            let mut props = resolved.props.clone();
            if let Some(props) = props.as_object_mut() {
                props.remove("effectiveTheme");
            }
            value["resolvedProps"] = compact::resolved_props(true, &node.props, props);
        }
        if let Some(states) = self.states(node) {
            value["resolvedStates"] = states;
        }
        if placed.omitted > 0 {
            value["omittedChildren"] = json!(placed.omitted);
        }
        if let Some(computed) = self.source.computed.filter(|_| !placed.definition) {
            value["computedBounds"] = json!(computed.bounds.get(&node.id));
        }
        path_data::omit(&mut value, node, self.source.req.properties.as_ref());
        value
    }
}

fn statement(line: String, facts: Vec<String>) -> Entry {
    let line = Line {
        text: commented(line, facts),
        id: None,
        parent: None,
    };
    Entry {
        line: Some(line),
        item: None,
    }
}

fn item_only(field: &str, item: Value) -> Entry {
    Entry {
        line: None,
        item: Some((field.to_owned(), item)),
    }
}

fn with_resolved(mut item: Value, resolved: Value) -> Value {
    item["resolvedValue"] = resolved;
    item
}

pub(super) fn commented(mut line: String, facts: Vec<String>) -> String {
    if !facts.is_empty() {
        line.push_str(" // ");
        line.push_str(&facts.join(" "));
    }
    line
}

/// Values of the viewports in order; one alone stands for all of them.
fn once_if_equal(values: &[Value]) -> &[Value] {
    match values.iter().all(|value| *value == values[0]) {
        true => &values[..values.len().min(1)],
        false => values,
    }
}

fn bound(bounds: &Value) -> String {
    if bounds.is_null() {
        return "null".into();
    }
    let edges = ["x", "y", "width", "height"].map(|key| print::scalar(&bounds[key]));
    let hidden = if bounds["hidden"] == true {
        ",hidden"
    } else {
        ""
    };
    format!("{}{hidden}", edges.join(","))
}
