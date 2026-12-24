//! Props as attributes: the inverse of `super::super::props`. Each prop is written with its
//! shorthand when the whole value fits it, else as `key=<value>` or `key={json}`.
use super::super::keys::{effective_key, short_key};
use super::value::{attribute, is_plain_number, scalar};
use fagent_storage::PROPS;
use serde_json::{Map, Value};

/// Keys whose attributes come first, in this order, so a line starts with the box and how it
/// lays out its children; the rest follow in catalog order.
const FIRST: [&str; 9] = [
    "width",
    "height",
    "x",
    "y",
    "minWidth",
    "maxWidth",
    "minHeight",
    "maxHeight",
    "layout",
];
const FLAGS: [(&str, &str); 3] = [("row", "row"), ("column", "col"), ("free", "free")];

/// The attributes of `props`. On an instance `prefix` is `""`; for an override of its
/// descendant `ph` it is `ph.`, which leaves out what only a node line can say (`WxH`, flags).
pub fn attributes(props: &Map<String, Value>, prefix: &str) -> Vec<String> {
    let node = prefix.is_empty();
    let mut out = Vec::new();
    let mut done: Vec<&str> = Vec::new();
    if let (true, Some(w), Some(h)) = (node, plain(props, "width"), plain(props, "height")) {
        out.push(format!("{w}x{h}"));
        done.extend(["width", "height"]);
    }
    let catalog = PROPS.iter().map(|spec| spec.key);
    let known = FIRST.into_iter().chain(catalog);
    let unknown = props.keys().map(String::as_str);
    for key in known.chain(unknown) {
        let Some(value) = props.get(key).filter(|_| !done.contains(&key)) else {
            continue;
        };
        done.push(key);
        match key {
            "layout" => out.extend(layout(value, prefix)),
            "fontSize" => {
                let line = props.get("lineHeight").map(scalar);
                done.extend(line.is_some().then_some("lineHeight"));
                let line = line.map_or(String::new(), |line| format!("/{line}"));
                out.push(format!("{prefix}size={}{line}", scalar(value)));
            }
            "stroke" => out.push(format!("{prefix}stroke={}", stroke(value))),
            "overrides" if node => out.extend(overrides(value)),
            _ => out.push(format!("{prefix}{}={}", short_key(key), attribute(value))),
        }
    }
    out
}

fn plain(props: &Map<String, Value>, key: &str) -> Option<String> {
    let text = props.get(key).filter(|v| v.is_number())?.to_string();
    is_plain_number(&text).then_some(text)
}

/// `col p=16 gap=8 align=center`, or one `layout={json}` when a field has no shorthand
/// (breakpoints, `wrap:false`).
fn layout(value: &Value, prefix: &str) -> Vec<String> {
    let raw = || vec![format!("{prefix}layout={}", scalar(value))];
    let Some(fields) = value.as_object().filter(|o| !o.is_empty()) else {
        return raw();
    };
    let mut out = Vec::new();
    for key in ["mode", "wrap", "padding", "gap", "align", "justify"] {
        let Some(field) = fields.get(key) else {
            continue;
        };
        let text = match key {
            "mode" | "wrap" if !prefix.is_empty() => return raw(),
            "mode" => match FLAGS.iter().find(|(mode, _)| field == mode) {
                Some((_, flag)) => (*flag).to_owned(),
                None => return raw(),
            },
            "wrap" if *field == true => "wrap".to_owned(),
            "wrap" => return raw(),
            "padding" => format!("{prefix}p={}", attribute(field)),
            "justify" if field == "space-between" => format!("{prefix}justify=between"),
            _ => format!("{prefix}{key}={}", attribute(field)),
        };
        out.push(text);
    }
    match out.len() == fields.len() {
        true => out,
        false => raw(),
    }
}

/// `#E5E7EB,2,inside`, or the JSON object or list.
fn stroke(value: &Value) -> String {
    let short = value.as_object().and_then(|fields| {
        let mut parts = vec![fields.get("color").filter(|c| !is_json(c))?];
        for key in ["width", "align"] {
            match fields.get(key) {
                Some(part) if parts.len() < 3 && !is_json(part) => parts.push(part),
                Some(_) => return None,
                None => break,
            }
        }
        (parts.len() == fields.len()).then(|| parts.into_iter().map(scalar))
    });
    match short {
        Some(parts) => parts.collect::<Vec<_>>().join(","),
        None => scalar(value),
    }
}

/// Whether `value` prints as `{json}` or `[json]`.
fn is_json(value: &Value) -> bool {
    scalar(value).starts_with(['{', '['])
}

/// `ph="Email"` for a descendant's text and `ph.fill=$ink` for its other props.
fn overrides(value: &Value) -> Vec<String> {
    let whole = || vec![format!("overrides={}", scalar(value))];
    let Some(targets) = value.as_object().filter(|o| !o.is_empty()) else {
        return whole();
    };
    let mut out = Vec::new();
    for (target, patch) in targets {
        let Some(patch) = patch.as_object() else {
            return whole();
        };
        if patch.is_empty() {
            return whole();
        }
        let mut rest = patch.clone();
        // A bare target that is also an attribute name would set the instance's own prop.
        let named = effective_key(target).is_some() || matches!(&**target, "props" | "index");
        if let Some(text @ Value::String(_)) = patch.get("text").filter(|_| !named) {
            out.push(format!("{target}={}", quoted(text)));
            rest.remove("text");
        }
        out.extend(attributes(&rest, &format!("{target}.")));
    }
    out
}

/// Text is always quoted, so it never looks like a keyword or a number.
pub fn quoted(value: &Value) -> String {
    crate::text_escape::json(value)
}
