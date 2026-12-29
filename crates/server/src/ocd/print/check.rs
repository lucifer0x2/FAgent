//! Reads a printed line back with the compiler and compares the result with what it prints.
use super::super::compile;
use super::value;
use fagent_storage::{Node, NodeKind};
use serde_json::{Map, Value};

/// Whether `line` compiles, under `parent` at `index`, to `node` with exactly the props
/// `shown`. The parent decides the defaults the compiler writes; without one it writes none, as
/// under `@in`.
pub fn reads_back(
    node: &Node,
    shown: &Map<String, Value>,
    parent: Option<&Node>,
    index: Option<usize>,
    line: &str,
) -> bool {
    // A virtual ID (`card/title`) is readable, but no batch may create it, and its path may be
    // longer than any ID: check the rest.
    let id = match node.id.contains('/') {
        true => "n",
        false => &node.id,
    };
    let line = line.replacen(&format!("#{}", node.id), &format!("#{id}"), 1);
    let above = if id == "p" { "q" } else { "p" };
    let source = match parent.map(|p| (&p.kind, p.props.as_object())) {
        _ if node.kind == NodeKind::Page => line,
        Some((NodeKind::Page, _)) => format!("page#{above}\n  {line}"),
        None | Some((NodeKind::Instance, _) | (_, None)) => format!("@in {above}\n  {line}"),
        Some((_, Some(props))) => {
            // What the defaults of a child depend on.
            let keys = ["width", "layout"].into_iter();
            let props =
                keys.filter_map(|key| Some(format!("{key}={}", value::scalar(props.get(key)?))));
            let props = props.collect::<Vec<_>>().join(" ");
            format!("@in {id}\n  frame#{above} {props}\n    {line}")
        }
    };
    let Some(op) = last_operation(&source) else {
        return false;
    };
    op["id"] == id
        && op["kind"] == node.kind.as_str()
        && op.get("index").and_then(Value::as_u64) == index.map(|at| at as u64)
        && op["props"]
            .as_object()
            .is_some_and(|props| same_map(props, shown))
}

/// The operation the last line of `source` compiles to.
pub fn last_operation(source: &str) -> Option<Value> {
    compile(source).ok()?.operations.pop()
}

/// Equal values; `24` and `24.0` are the same number, as the compiler writes integers.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => same_map(a, b),
        _ => a == b,
    }
}

fn same_map(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|b| same(v, b)))
}
