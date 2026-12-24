//! An independent reader of the OCD form: from the pages alone it rebuilds what the object
//! form of the same read says. It uses the compiler for the props of one statement and
//! nothing else of the printer.
use crate::ocd::compile;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Read {
    /// Nodes in reading order, in the object form (`resolvedProps` complete).
    pub nodes: Vec<Value>,
    pub tokens: BTreeMap<String, Value>,
    pub styles: BTreeMap<String, Value>,
    /// `// =value theme=value` of each token; the key of the first is empty.
    values: BTreeMap<String, BTreeMap<String, Value>>,
    /// `bounds` and `lines` of virtual children by ID.
    pub virtual_children: BTreeMap<String, Value>,
    pub pages: Vec<String>,
}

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
    let mut out = Read::default();
    for page in pages {
        assert_eq!(page["nodeFormat"], "ocd-v1");
        // Nothing is open at the start of a page: each one nests on its own.
        let mut open: Vec<(String, String)> = Vec::new();
        for line in page["source"].as_str().unwrap().lines() {
            let depth = (line.len() - line.trim_start().len()) / 2;
            let (statement, comment) = split(line.trim_start());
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
            let (id, kind, props) = node(statement);
            if kind == "page" && !outline {
                out.pages.push(id.clone());
                open.push((id, theme.into()));
                continue;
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
                true => &["omittedChildren", "childCount"],
                false => &[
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
    }
    if outline {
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

pub fn all(pages: &[Value], field: &str) -> Vec<Value> {
    let lists = pages.iter().filter_map(|p| p[field].as_array());
    lists.flatten().cloned().collect()
}

/// ID, kind and authored props of one node line. Under `@in` the compiler adds no default, so
/// these are the props as written.
fn node(statement: &str) -> (String, String, Value) {
    let (head, rest) = statement.split_once(' ').unwrap_or((statement, ""));
    let (word, id) = head.split_once('#').unwrap();
    let source = match word {
        "page" => format!("page#x {rest}"),
        _ => format!("@in x\n  {word}#x {rest}"),
    };
    let op = compile(&source)
        .unwrap_or_else(|e| panic!("{statement}\n{e:?}"))
        .operations
        .remove(0);
    (
        id.into(),
        op["kind"].as_str().unwrap().into(),
        op["props"].clone(),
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

    /// A token's literal at `theme`: from its comment when it has one, else from its line.
    pub fn token(&self, id: &str, theme: &str) -> Value {
        let values = &self.values[id];
        if let Some(value) = values.get(theme).or(values.get("")) {
            return value.clone();
        }
        let value = &self.tokens[id]["value"];
        let branch = match value.get("default") {
            Some(default) => value["themes"].get(theme).unwrap_or(default),
            None => value,
        };
        assert!(
            !branch.is_object(),
            "{id} at {theme} is an alias without a value"
        );
        branch.clone()
    }

    fn resolve(&self, mut node: Value, fonts: &[Value]) -> Value {
        if node["kind"] == "instance" {
            node.as_object_mut().unwrap().remove("resolvedProps");
            return node;
        }
        let theme = node["effectiveTheme"].as_str().unwrap();
        let mut props = Map::new();
        if let Some(id) = node["props"]["styleId"].as_str() {
            let style = &self.styles[id];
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
            let face = face.unwrap()["id"].clone();
            props.insert("fontId".into(), face);
        }
        props.extend(node["resolvedProps"].as_object().unwrap().clone());
        node["resolvedProps"] = Value::Object(props);
        node
    }

    fn literal(&self, value: &Value, theme: &str) -> Value {
        if let Some(id) = value["tokenId"].as_str() {
            return self.token(id, theme);
        }
        if let Some(id) = value["styleId"].as_str() {
            return self.literal(&self.styles[id]["value"], theme);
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
