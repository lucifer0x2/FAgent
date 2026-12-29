//! An independent reader of the OCD form: from the pages alone it rebuilds what the object
//! form of the same read says. It uses the compiler for the props of one statement and
//! nothing else of the printer.
use crate::ocd::{compile, print::UNSAYABLE};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Read {
    /// Nodes in reading order, in the object form (`resolvedProps` complete).
    pub nodes: Vec<Value>,
    pub tokens: BTreeMap<String, Value>,
    pub styles: BTreeMap<String, Value>,
    /// Tokens and styles without a line, by ID, from the arrays beside the source.
    elsewhere: BTreeMap<(&'static str, String), Value>,
    /// The theme of the read.
    theme: String,
    /// `// =value theme=value` of each token; the key of the first is empty.
    values: BTreeMap<String, BTreeMap<String, Value>>,
    /// `bounds` and `lines` of virtual children by ID.
    pub virtual_children: BTreeMap<String, Value>,
    pub pages: Vec<String>,
    /// The printed children of each node, in the order their lines and `index=` give.
    pub children: BTreeMap<String, Vec<String>>,
    /// Parents with a child that has no line: where it stands among them is not said.
    pub incomplete: BTreeSet<String>,
}

/// The end of the comment in place of a node without a line.
pub const ELSEWHERE: &str = " is in nodes: OCD cannot say it";

/// Splits a line at the `//` that starts its comment: outside strings, after a space.
fn split(line: &str) -> (&str, &str) {
    let (mut quoted, mut skip) = (false, false);
    for (i, c) in line.char_indices() {
        match c {
            _ if skip => skip = false,
            '\\' if quoted => skip = true,
            '"' => quoted = !quoted,
            '/' if !quoted && line[i..].starts_with("//") && !line[..i].ends_with(|c| c != ' ') => {
                return (line[..i].trim_end(), line[i + 2..].trim_start());
            }
            _ => {}
        }
    }
    (line, "")
}

/// `key=value …`; a JSON value may hold spaces.
fn facts(comment: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = comment;
    while let Some((key, value)) = rest.split_once('=') {
        let end = match value.starts_with(['{', '[']) {
            true => {
                let mut stream = serde_json::Deserializer::from_str(value).into_iter::<Value>();
                stream.next().unwrap().unwrap();
                stream.byte_offset()
            }
            false => value.find(' ').unwrap_or(value.len()),
        };
        out.insert(key.to_owned(), value[..end].to_owned());
        rest = value[end..].trim_start();
    }
    assert!(rest.is_empty(), "{comment}");
    out
}

fn scalar(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!(text))
}

fn bounds(text: &str, viewports: usize) -> Value {
    let one = |part: &str| {
        let parts: Vec<_> = part.split(',').collect();
        if parts == ["null"] {
            return Value::Null;
        }
        let mut value = json!({"x":scalar(parts[0]),"y":scalar(parts[1]),"width":scalar(parts[2]),"height":scalar(parts[3])});
        if parts.get(4) == Some(&"hidden") {
            value["hidden"] = json!(true);
        }
        value
    };
    let mut values: Vec<_> = text.split(';').map(one).collect();
    if values.len() == 1 {
        values.resize(viewports, values[0].clone());
    }
    assert_eq!(values.len(), viewports);
    json!(values)
}

/// Reads every page; `theme` is the theme of the read.
pub fn read(pages: &[Value]) -> Read {
    // An outline has no theme and resolves nothing.
    let outline = pages[0].get("theme").is_none();
    let theme = pages[0]["theme"].as_str().unwrap_or("default");
    let viewports = pages[0]["computed"]["viewports"]
        .as_array()
        .map_or(0, Vec::len);
    let mut out = Read {
        theme: theme.to_owned(),
        ..Read::default()
    };
    for field in ["tokens", "styles"] {
        for item in all(pages, field) {
            let id = item["id"].as_str().unwrap().to_owned();
            out.elsewhere.insert((field, id), item);
        }
    }
    for page in pages {
        assert_eq!(page["nodeFormat"], "ocd-v1");
        // Nothing is open at the start of a page: each one nests on its own.
        let mut open: Vec<(String, String)> = Vec::new();
        let mut items = page["nodes"].as_array().into_iter().flatten();
        for line in page["source"].as_str().unwrap().lines() {
            let depth = (line.len() - line.trim_start().len()) / 2;
            let (statement, comment) = split(line.trim_start());
            if let Some(id) = comment.strip_suffix(ELSEWHERE) {
                let item = items.next().expect("the item of the comment");
                assert_eq!((statement, item["id"].as_str()), ("", Some(id)));
                assert!(UNSAYABLE.with_borrow(|ids| ids.contains(id)), "{item}");
                out.incomplete
                    .extend(item["parentId"].as_str().map(str::to_owned));
                out.nodes.push(item.clone());
                continue;
            }
            if statement.is_empty() {
                out.about_a_node(comment, viewports);
                continue;
            }
            let facts = facts(comment);
            let words: Vec<_> = statement.split(' ').collect();
            if let "@token" | "@style" = words[0] {
                out.resource(statement, &facts);
                continue;
            }
            open.truncate(depth);
            assert_eq!(open.len(), depth, "{line}");
            let outer = open.last().map_or(theme, |(_, theme)| theme).to_owned();
            let named = facts.get("theme").cloned();
            if words[0] == "@in" {
                assert_eq!(depth, 0);
                open.push((words[1].into(), named.unwrap_or(outer)));
                continue;
            }
            let parent = open.last().map(|(id, _)| id.clone());
            let (id, kind, props, index) = node(statement);
            if kind == "page" && !outline {
                out.pages.push(id.clone());
                assert_eq!(index, None);
                open.push((id, theme.into()));
                continue;
            }
            if let Some(parent) = &parent {
                let siblings = out.children.entry(parent.clone()).or_default();
                siblings.insert(index.unwrap_or(siblings.len()), id.clone());
            }
            let own = props["theme"].as_str().map(str::to_owned);
            let theme = named.or(own).unwrap_or(outer);
            let mut value =
                json!({"id":id,"parentId":parent,"kind":kind,"props":props,"effectiveTheme":theme});
            for count in ["omittedChildren", "childCount"] {
                if let Some(text) = facts.get(count) {
                    value[count] = scalar(text);
                }
            }
            if let Some(size) = facts.get("path") {
                assert!(kind == "vector" && value["props"].get("path").is_none());
                let (bytes, parts) = size.split_once('B').unwrap();
                value["pathBytes"] = scalar(bytes);
                if let Some(parts) = parts.strip_prefix('/') {
                    value["pathParts"] = scalar(parts);
                }
            }
            if let Some(states) = facts.get("resolvedStates") {
                value["resolvedStates"] = scalar(states);
            }
            if viewports > 0 {
                value["computedBounds"] = match facts.get("bounds") {
                    Some(text) => bounds(text, viewports),
                    None => json!(vec![Value::Null; viewports]),
                };
            }
            let known: &[&str] = match outline {
                true => &["omittedChildren", "childCount", "path"],
                false => &[
                    "path",
                    "theme",
                    "omittedChildren",
                    "resolvedStates",
                    "bounds",
                    "resolved",
                ],
            };
            assert!(facts.keys().all(|k| known.contains(&k.as_str())), "{line}");
            value["resolvedProps"] = facts.get("resolved").map_or(json!({}), |r| scalar(r));
            out.nodes.push(value);
            open.push((id, theme));
        }
        assert_eq!(items.next(), None);
    }
    if outline {
        out.nodes = out.nodes.into_iter().map(outline_item).collect();
        return out;
    }
    let nodes = std::mem::take(&mut out.nodes);
    let fonts: Vec<Value> = all(pages, "fonts");
    out.nodes = nodes
        .into_iter()
        .map(|node| out.resolve(node, &fonts))
        .collect();
    out
}

/// An outline entry as its line would be read: name, component and overrides among the props.
fn outline_item(mut node: Value) -> Value {
    if node.get("sortKey").is_some() {
        if node.get("props").is_none() {
            node["props"] = json!({});
        }
        for key in ["name", "componentId", "overrides"] {
            if let Some(value) = node.get(key).filter(|value| !value.is_null()) {
                node["props"][key] = value.clone();
            }
        }
    }
    node
}

pub fn all(pages: &[Value], field: &str) -> Vec<Value> {
    let lists = pages.iter().filter_map(|p| p[field].as_array());
    lists.flatten().cloned().collect()
}

/// ID, kind, authored props and `index=` of one node line. Under `@in` the compiler adds no default, so
/// these are the props as written.
fn node(statement: &str) -> (String, String, Value, Option<usize>) {
    let (head, rest) = statement.split_once(' ').unwrap_or((statement, ""));
    let (word, id) = head.split_once('#').unwrap();
    // A component takes its name from its ID. The path of a virtual node, which is none, may be
    // longer than any ID.
    let own = if id.contains('/') { "x" } else { id };
    let source = match word {
        "page" => format!("page#{own} {rest}"),
        _ => format!("@in -above-\n  {word}#{own} {rest}"),
    };
    let op = compile(&source)
        .unwrap_or_else(|e| panic!("{statement}\n{e:?}"))
        .operations
        .remove(0);
    (
        id.into(),
        op["kind"].as_str().unwrap().into(),
        op["props"].clone(),
        op["index"].as_u64().map(|at| at as usize),
    )
}

impl Read {
    fn about_a_node(&mut self, comment: &str, viewports: usize) {
        let (id, rest) = comment.split_once(' ').unwrap();
        assert!(id.contains('/'), "{comment}");
        let facts = facts(rest);
        let value = json!({
            "bounds": facts.get("bounds").map(|text| bounds(text, viewports)),
            "lines": facts.get("lines").map(|text| {
                let mut lines = scalar(text).as_array().unwrap().clone();
                if lines.len() == 1 {
                    lines.resize(viewports, lines[0].clone());
                }
                lines
            }),
        });
        assert!(self.virtual_children.insert(id.into(), value).is_none());
    }

    fn resource(&mut self, statement: &str, facts: &BTreeMap<String, String>) {
        let op = compile(statement).unwrap().operations.remove(0);
        for (field, list) in [("token", &mut self.tokens), ("style", &mut self.styles)] {
            if let Some(item) = op.get(field) {
                let id = item["id"].as_str().unwrap().to_owned();
                let facts = facts
                    .iter()
                    .map(|(key, value)| (key.clone(), scalar(value)));
                if field == "token" {
                    self.values.insert(id.clone(), facts.collect());
                }
                assert!(list.insert(id, item.clone()).is_none(), "{statement} twice");
            }
        }
    }

    /// A token's literal at `theme`: from its comment when it has one, else from its line. A
    /// token in its JSON form has its value at the theme of the read, else that of its branch.
    pub fn token(&self, id: &str, theme: &str) -> Value {
        let elsewhere = self.elsewhere.get(&("tokens", id.to_owned()));
        if let Some(value) = elsewhere.filter(|_| theme == self.theme) {
            return value["resolvedValue"].clone();
        }
        let values = self.values.get(id);
        if let Some(value) = values.and_then(|v| v.get(theme).or(v.get(""))) {
            return value.clone();
        }
        let value = &elsewhere.unwrap_or_else(|| &self.tokens[id])["value"];
        let branch = match value.get("default") {
            Some(default) => value["themes"].get(theme).unwrap_or(default),
            None => value,
        };
        if let Some(target) = branch["aliasId"].as_str().filter(|_| elsewhere.is_some()) {
            return self.token(target, theme);
        }
        assert!(
            !branch.is_object(),
            "{id} at {theme} is an alias without a value"
        );
        branch.clone()
    }

    fn style(&self, id: &str) -> &Value {
        let elsewhere = self.elsewhere.get(&("styles", id.to_owned()));
        elsewhere.unwrap_or_else(|| &self.styles[id])
    }

    fn resolve(&self, mut node: Value, fonts: &[Value]) -> Value {
        if node["kind"] == "instance" {
            node.as_object_mut().unwrap().remove("resolvedProps");
        }
        // An item of `nodes` has only the resolved props that differ, and no line to read.
        if node.get("sortKey").is_some() {
            if let Some(Value::Object(differing)) = node.get("resolvedProps").cloned() {
                let mut props = node["props"].as_object().unwrap().clone();
                props.remove("styleId");
                props.extend(differing);
                node["resolvedProps"] = Value::Object(props);
            }
            let object = node.as_object_mut().unwrap();
            object.remove("sortKey");
            object.remove("textEscaped");
            return node;
        }
        if node["kind"] == "instance" {
            return node;
        }
        let theme = node["effectiveTheme"].as_str().unwrap();
        let mut props = Map::new();
        if let Some(id) = node["props"]["styleId"].as_str() {
            let style = self.style(id);
            match style["kind"] == "fill" {
                true => _ = props.insert("fill".into(), style["value"].clone()),
                false => props.extend(style["value"].as_object().unwrap().clone()),
            }
        }
        props.extend(node["props"].as_object().unwrap().clone());
        props.remove("styleId");
        for value in props.values_mut() {
            *value = self.literal(value, theme);
        }
        // On a vector a state's stroke changes the resting one key by key.
        if let (true, Some(Value::Object(resting))) =
            (node["kind"] == "vector", props.get("stroke"))
        {
            let resting = resting.clone();
            let states = props.get_mut("states").and_then(Value::as_object_mut);
            for state in states.into_iter().flat_map(|s| s.values_mut()) {
                if let Some(Value::Object(own)) = state.get("stroke") {
                    let mut whole = resting.clone();
                    whole.extend(own.clone());
                    state["stroke"] = Value::Object(whole);
                }
            }
        }
        if props.get("visible") == Some(&json!(false)) && !props.contains_key("responsive") {
            props.insert("opacity".into(), json!(0));
        }
        if let Some(family) = props
            .get("fontFamily")
            .filter(|_| !props.contains_key("fontId"))
        {
            let weight = props.get("fontWeight").cloned().unwrap_or(json!(400));
            let style = props.get("fontStyle").cloned().unwrap_or(json!("normal"));
            let face = fonts
                .iter()
                .find(|f| f["family"] == *family && f["weight"] == weight && f["style"] == style);
            // A filter may have hidden the weight; the comment then names the face.
            if let Some(face) = face {
                props.insert("fontId".into(), face["id"].clone());
            }
        }
        // `null`: unset, whatever the line gives.
        props.extend(node["resolvedProps"].as_object().unwrap().clone());
        props.retain(|_, value| !value.is_null());
        node["resolvedProps"] = Value::Object(props);
        node
    }

    fn literal(&self, value: &Value, theme: &str) -> Value {
        if let Some(id) = value["tokenId"].as_str() {
            return self.token(id, theme);
        }
        if let Some(id) = value["styleId"].as_str() {
            return self.literal(&self.style(id)["value"], theme);
        }
        match value {
            Value::Object(o) => {
                let fields = o.iter().map(|(k, v)| (k.clone(), self.literal(v, theme)));
                Value::Object(fields.collect())
            }
            Value::Array(items) => items.iter().map(|v| self.literal(v, theme)).collect(),
            _ => value.clone(),
        }
    }
}
