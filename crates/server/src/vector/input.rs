//! The way in for `svg` on a new vector: before a batch reaches storage, the markup, or the file
//! of the project's inbox it names, is replaced by the props it converts to. After [`take`] no
//! operation has an `svg` left, whether or not it converted, so storage, history and the
//! idempotency hash only ever see the result. One written deeper, in an override or a state, is
//! an unknown key there, which storage refuses without repeating its value.
use super::{convert, Recolor};
use crate::ApiError;
use fagent_storage::{Result, StorageError, MAX_BATCH_BYTES, MAX_FAILURES};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

/// The field of every error here.
const FIELD: &str = "props.svg";
pub(crate) const ONLY_VECTORS: &str = "Only a vector takes svg";
const ONLY_CREATES: &str = "svg only creates a vector: set path (and viewBox) to change what it draws, or delete the node and create it again";
/// Most markup one batch converts, each use of a file counted: as much as a batch may hold.
const MAX_MARKUP: usize = MAX_BATCH_BYTES;
/// Most icons a result lists, as for generated IDs.
const MAX_LISTED: usize = 20;
/// Draws nothing. It stands in for markup that did not convert, so that a preview of the batch
/// still finds what else is wrong.
const NOTHING: &str = "M0 0";

/// What `take` made of the `svg` values of a batch.
#[derive(Default)]
pub(crate) struct Taken {
    icons: Icons,
    /// In the order of the operations, at most one more than a caller is told.
    pub errors: Vec<StorageError>,
}

/// The vectors that came from markup.
#[derive(Default)]
pub(crate) struct Icons {
    operations: BTreeSet<usize>,
    /// The icons of one color, with the keys that recolor them.
    recolor: Vec<(String, Recolor)>,
}

/// Whether there is anything to `take`.
pub(crate) fn any(operations: &[Value]) -> bool {
    operations.iter().any(|op| op["props"].get("svg").is_some())
}

/// Replaces every `svg` in `operations`. `read` gives the text of a file in the inbox; it is
/// asked once for each name.
pub(crate) fn take(operations: &mut [Value], read: impl Fn(&str) -> Result<String>) -> Taken {
    let mut taken = Taken::default();
    let mut source = Source {
        read,
        files: HashMap::new(),
        left: Some(MAX_MARKUP),
    };
    for (index, op) in operations.iter_mut().enumerate() {
        let text = |key: &str| op[key].as_str().unwrap_or_default().to_owned();
        let (name, id, kind) = (text("op"), text("id"), text("kind"));
        let props = op.get_mut("props").and_then(Value::as_object_mut);
        let Some((props, svg)) = props.and_then(|p| p.remove("svg").map(|svg| (p, svg))) else {
            continue;
        };
        let creates = name == "create_node";
        let vector = creates && kind == "vector";
        // With enough wrong already, only the value has to go.
        let over = source.left.is_none() || taken.errors.len() > MAX_FAILURES;
        let made =
            match (creates, vector) {
                _ if over => None,
                (true, true) => Some(source.markup(svg).and_then(|markup| {
                    convert(&markup, props).map_err(|message| invalid(&message))
                })),
                (true, false) => Some(Err(invalid(ONLY_VECTORS))),
                (false, _) => Some(Err(invalid(ONLY_CREATES))),
            };
        match made {
            Some(Ok(converted)) => {
                *props = converted.props;
                taken.icons.operations.insert(index);
                let recolor = converted.recolor.map(|key| (id, key));
                taken.icons.recolor.extend(recolor);
                continue;
            }
            Some(Err(mut error)) => {
                let node = error.node_context();
                node.node_id = Some(id);
                node.node_kind = creates.then_some(kind);
                taken.errors.push(error.at(index));
            }
            None => {}
        }
        if vector {
            props.entry("path").or_insert(json!(NOTHING));
        }
    }
    taken
}

fn invalid(message: &str) -> StorageError {
    StorageError::validation(FIELD, message)
}

/// Where the markup of one batch comes from.
struct Source<R> {
    read: R,
    files: HashMap<String, Result<String>>,
    /// The bytes that may still be converted; `None` once a value went over them.
    left: Option<usize>,
}

impl<R: Fn(&str) -> Result<String>> Source<R> {
    /// The markup that `svg` holds or names.
    fn markup(&mut self, svg: Value) -> Result<String> {
        let markup = match svg {
            // An XML declaration has to be the very first.
            Value::String(svg) if svg.trim_start().starts_with("<?xml") => svg.trim_start().into(),
            Value::String(svg) if svg.trim_start().starts_with('<') => svg,
            Value::String(name) => self.file(name)?,
            _ => {
                return Err(invalid(
                    "svg takes SVG markup, or the name of a file in the project's inbox",
                ))
            }
        };
        self.left = self.left.and_then(|left| left.checked_sub(markup.len()));
        self.left.map(|_| markup).ok_or_else(|| {
            invalid("The SVG markup of this batch exceeds 2 MiB, each use of a file counted; split it into batches")
        })
    }

    fn file(&mut self, name: String) -> Result<String> {
        let read = |name: &String| {
            (self.read)(name).map_err(|mut error| {
                error.field = Some(FIELD.into());
                error
            })
        };
        self.files.entry(name).or_insert_with_key(read).clone()
    }
}

impl Taken {
    /// The icons, or the first error with the others that no fix of it removes.
    pub fn checked(mut self) -> Result<Icons> {
        if self.errors.is_empty() {
            return Ok(self.icons);
        }
        let mut first = self.errors.remove(0);
        first.node_context().others = self.errors;
        Err(first)
    }
}

impl Icons {
    /// Names `svg` in an error of storage about the `path` made from it, which nobody wrote.
    pub fn blame(&self, mut error: ApiError) -> ApiError {
        let inner = &mut error.0;
        let made = |index: usize| self.operations.contains(&index);
        let path = |field: &str| field.starts_with("props.path");
        if inner.op_index.is_some_and(made) && inner.field.as_deref().is_some_and(path) {
            inner.field = Some(FIELD.into());
        }
        error
    }

    /// Adds to a batch result which keys recolor which icons, `svg:{stroke:[…],fill:[…]}`, and the
    /// `count` of these icons when only the first of them are listed. One that fills and strokes is
    /// in both lists, one with several colors in neither.
    pub fn report(&self, result: &mut Value) {
        if self.recolor.is_empty() || !result.is_object() {
            return;
        }
        let mut svg = json!({});
        for (key, one) in [("stroke", Recolor::Stroke), ("fill", Recolor::Fill)] {
            let listed = self.recolor.iter().take(MAX_LISTED);
            let listed = listed.filter(|(_, recolor)| [one, Recolor::Both].contains(recolor));
            let ids: Vec<&str> = listed.map(|(id, _)| id.as_str()).collect();
            if !ids.is_empty() {
                svg[key] = json!(ids);
            }
        }
        if self.recolor.len() > MAX_LISTED {
            svg["count"] = json!(self.recolor.len());
        }
        result["svg"] = svg;
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
