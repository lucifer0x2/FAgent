//! Pages of a source. Statements keep their order across pages, and each page nests on its
//! own: a node whose parent has no line above on the page goes under `@in <parentId>`, so the
//! pages also read as one source.
use super::{Line, Writer};
use crate::error::Result;
use crate::reads::{pagination, too_large};
use serde_json::{json, Value};

/// As `pagination::page`: every entry is consumed once and the bytes of the whole response
/// stay within `budget`. Without `limit` the budget alone ends a page.
pub(in crate::reads) fn page(
    mut response: Value,
    writer: &Writer,
    offset: usize,
    limit: Option<usize>,
    budget: usize,
    scope: &str,
) -> Result<Value> {
    if offset > writer.items.len() {
        return Err(pagination::invalid());
    }
    response["truncated"] = json!(false);
    response["nextCursor"] = Value::Null;
    let base = pagination::json_len(&response)?;
    if base > budget {
        return Err(too_large::metadata(&response, base, budget)?);
    }
    let mut source = String::new();
    // The IDs the last line nests under, itself included.
    let mut open: Vec<String> = Vec::new();
    let (mut added, mut next) = (0, offset);
    while limit.is_none_or(|limit| next - offset < limit) {
        let Some(entry) = writer.entry(next)? else {
            break;
        };
        let (text, nested) = match &entry.line {
            Some(line) => place(line, &open),
            None => (String::new(), Vec::new()),
        };
        // Escaped as in the response, without the quotes.
        let mut grow = pagination::json_len(&text)? - 2;
        if let Some((field, item)) = &entry.item {
            grow += match response[field].as_array() {
                Some(_) => pagination::json_len(item)? + 1,
                None => pagination::json_len(&json!({ field: [item] }))? - 1,
            };
        }
        if base + added + grow + pagination::cursor(scope, next + 1).len() - 3 > budget {
            if next == offset {
                let id = entry
                    .line
                    .as_ref()
                    .and_then(|l| l.place.as_ref()?.id.clone());
                let (field, value) = match entry.item {
                    Some((field, item)) => (field, item),
                    None => ("source".to_owned(), json!({"id":id,"line":text})),
                };
                let error = too_large::item(&response, &field, &value, base, budget);
                return Err(error?);
            }
            break;
        }
        if entry.line.is_some() {
            source.push_str(&text);
            open = nested;
        }
        if let Some((field, item)) = entry.item {
            match response[&field].as_array_mut() {
                Some(list) => list.push(item),
                None => response[&field] = json!([item]),
            }
        }
        added += grow;
        next += 1;
    }
    response["source"] = json!(source);
    if next < writer.items.len() {
        response["truncated"] = json!(true);
        response["nextCursor"] = json!(pagination::cursor(scope, next));
    }
    Ok(response)
}

/// `line` with its indentation under the open lines, and what is open after it.
fn place(line: &Line, open: &[String]) -> (String, Vec<String>) {
    let Some(place) = &line.place else {
        return (format!("{}\n", line.text), Vec::new());
    };
    let mut text = String::new();
    let mut nested = match open.iter().position(|id| *id == place.parent) {
        Some(at) => open[..=at].to_vec(),
        None => {
            text = format!("{}\n", place.open);
            vec![place.parent.clone()]
        }
    };
    for (i, part) in line.text.lines().enumerate() {
        let depth = nested.len() + usize::from(i > 0);
        text.push_str(&"  ".repeat(depth));
        text.push_str(part);
        text.push('\n');
    }
    nested.extend(place.id.clone());
    (text, nested)
}
