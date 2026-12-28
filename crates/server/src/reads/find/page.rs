//! Retain only the requested response prefix while still counting every match.
use super::super::{pagination, too_large};
use crate::error::{ApiError, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Map, Value};

pub(super) struct Matches {
    pub total: usize,
    /// Move each match's `path` into one `ancestors` map per page.
    pub shared: bool,
    offset: usize,
    limit: usize,
    budget: usize,
    bytes: usize,
    closed: bool,
    entries: Vec<Value>,
    pub materialized: usize,
}

impl Matches {
    pub fn new(offset: usize, limit: usize, budget: usize) -> Self {
        Self {
            total: 0,
            shared: false,
            offset,
            limit,
            budget,
            bytes: 0,
            closed: false,
            entries: Vec::new(),
            materialized: 0,
        }
    }

    pub fn push(&mut self, make: impl FnOnce() -> Value) -> Result<()> {
        let position = self.total;
        self.total += 1;
        if position < self.offset || self.closed || self.entries.len() >= self.limit {
            return Ok(());
        }
        let value = make();
        self.materialized += 1;
        let mut bytes = pagination::json_len(&value)?;
        if self.shared {
            // What `finish` takes off the match; the ancestors it adds are charged there.
            for key in ["path", "matchedOn"] {
                bytes -= pagination::json_len(&value[key])? + key.len() + r#","":"#.len();
            }
        }
        // An oversized first entry must reach finish(): the full reference reports its
        // item error only after scope/cursor/count validation and metadata sizing.
        if self.entries.is_empty() || self.bytes.saturating_add(bytes) <= self.budget {
            self.bytes = self.bytes.saturating_add(bytes);
            self.entries.push(value);
        } else {
            self.closed = true;
        }
        Ok(())
    }

    pub fn retained(&self) -> usize {
        self.entries.len()
    }

    pub fn finish(self, mut response: Value, scope: &str) -> Result<Value> {
        if self.offset > self.total {
            return Err(ApiError::new(
                "INVALID_CURSOR",
                "Cursor is malformed, stale or belongs to another read scope; restart the read",
            ));
        }
        response["truncated"] = json!(false);
        response["nextCursor"] = Value::Null;
        let base = pagination::json_len(&response)?;
        if base > self.budget {
            return Err(too_large::metadata(&response, base, self.budget)?);
        }
        let mut added = 0;
        let mut next = self.offset;
        for mut value in self.entries {
            let new = match self.shared {
                true => ancestors(&mut value, &response["ancestors"]),
                false => Map::new(),
            };
            let mut grow = pagination::json_len(&value)? + usize::from(next > self.offset);
            if !new.is_empty() {
                // Its members without the braces, and a comma after those already there.
                let first = response["ancestors"] == json!({});
                grow += pagination::json_len(&new)? - 2 + usize::from(!first);
            }
            if base + added + grow + cursor(scope, next + 1).len() - 3 > self.budget {
                if next == self.offset {
                    // Around the match: the page itself, and the ancestors it would add.
                    let metadata = base + grow - pagination::json_len(&value)?;
                    let error = too_large::item(&response, "nodes", &value, metadata, self.budget);
                    return Err(error?);
                }
                break;
            }
            response["nodes"].as_array_mut().unwrap().push(value);
            if let Some(known) = response.get_mut("ancestors").and_then(Value::as_object_mut) {
                known.extend(new);
            }
            added += grow;
            next += 1;
        }
        let truncated = next < self.total;
        response["truncated"] = json!(truncated);
        response["nextCursor"] = if truncated {
            json!(cursor(scope, next))
        } else {
            Value::Null
        };
        Ok(response)
    }
}

/// Takes the `path` and `matchedOn` off a match and returns the ancestors that `known` lacks:
/// `{"<id>":{"kind","name"?,"parentId"?}}`.
fn ancestors(value: &mut Value, known: &Value) -> Map<String, Value> {
    let mut new = Map::new();
    let Some(object) = value.as_object_mut() else {
        return new;
    };
    object.remove("matchedOn");
    let path = object.remove("path").unwrap_or_default();
    for mut ancestor in path.as_array().cloned().unwrap_or_default() {
        let Some(fields) = ancestor.as_object_mut() else {
            continue;
        };
        fields.retain(|key, value| key != "name" || !value.is_null());
        if let Some(Value::String(id)) = fields.remove("id") {
            if known.get(&id).is_none() {
                new.insert(id, ancestor);
            }
        }
    }
    new
}

fn cursor(scope: &str, offset: usize) -> String {
    URL_SAFE_NO_PAD.encode(json!({"scope":scope,"offset":offset}).to_string())
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
