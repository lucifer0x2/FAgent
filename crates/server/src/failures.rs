//! `otherErrors`: the further failures of a rejected batch. The first error keeps its code,
//! message and position; the others are the ones the same fix will not remove, so a caller
//! can correct them in one attempt. Collected where each kind of failure is known: the
//! compiler (`ocd::issues`), the published schema (`schemas`), and the node engine
//! (`NodeErrorContext::others`). At most `MAX_FAILURES` failures are told in all.
use crate::{error::ApiError, ocd, schemas};
use fagent_storage::MAX_FAILURES;
use serde_json::{json, Value};
use std::collections::HashSet;

/// Adds `others` to `first` as `otherErrors`, in the order of the source or the operations,
/// and `moreErrors:true` when some do not fit or there are, or may be, `more` than `others`.
pub fn report(first: ApiError, others: Vec<ApiError>, more: bool) -> ApiError {
    let told = first.value();
    // The keys a node kind takes are long: one copy per kind.
    let mut kinds: HashSet<String> = HashSet::new();
    let mut explained = |error: &Value| match error["nodeKind"].as_str() {
        Some(kind) if error.get("allowedKeys").is_some() => !kinds.insert(kind.to_owned()),
        _ => false,
    };
    explained(&told["error"]);
    let mut values: Vec<Value> = others
        .iter()
        .map(|error| error.value()["error"].take())
        .collect();
    let place = |error: &Value, key: &str| error[key].as_u64().unwrap_or(u64::MAX);
    values.sort_by_key(|e| (place(e, "line"), place(e, "column"), place(e, "opIndex")));
    let mut list: Vec<Value> = Vec::new();
    for mut error in values {
        if repeated(&mut list, &error) {
            continue;
        }
        let known = explained(&error);
        if let Some(object) = error.as_object_mut() {
            object.remove("retryable");
            if known {
                object.remove("allowedKeys");
            }
        }
        list.push(error);
    }
    let more = more || list.len() >= MAX_FAILURES;
    list.truncate(MAX_FAILURES - 1);
    let first = match list.is_empty() {
        true => first,
        false => first.with_detail("otherErrors", json!(list)),
    };
    match more {
        true => first.with_detail("moreErrors", json!(true)),
        false => first,
    }
}

/// The same mistake on another line (or operation) only adds its place to the one listed.
fn repeated(list: &mut [Value], error: &Value) -> bool {
    let same = |a: &Value, key: &str| a[key] == error[key];
    let keys = ["code", "message", "field", "suggestion"];
    let Some(listed) = list.iter_mut().find(|a| keys.iter().all(|k| same(a, k))) else {
        return false;
    };
    let (place, also) = match error.get("line") {
        Some(_) => ("line", "alsoLines"),
        None => ("opIndex", "alsoOpIndexes"),
    };
    // A line and an operation are never the same place: the `opIndex` of an error on a line
    // counts the operations of the source.
    let elsewhere = place == "opIndex" && listed.get("line").is_some();
    if error.get(place).is_some() && (elsewhere || listed[place] != error[place]) {
        let places = &mut listed[also];
        match places.as_array_mut() {
            Some(places) if places.contains(&error[place]) => {}
            Some(places) => places.push(error[place].clone()),
            None => *places = json!([error[place]]),
        }
    }
    true
}

/// The failures of batch arguments the published schema rejects: `first`, every other
/// operation or field with one of its own, and the errors of a `source` sent with them.
pub fn of_arguments(tool: &str, args: &Value, first: ApiError) -> ApiError {
    let mut others = schemas::field_errors(tool, args);
    let operations = args["operations"].as_array();
    others.extend(schemas::operation_errors(
        operations.map_or(&[][..], Vec::as_slice),
    ));
    others.retain(|e| match (first.0.op_index, e.0.op_index) {
        (None, None) => e.0.field != first.0.field,
        (a, b) => a != b,
    });
    let mut more = others.len() >= MAX_FAILURES;
    // A source of the wrong type or length is an error of its field.
    let source = args["source"].as_str().filter(|_| {
        let field = Some("source");
        first.0.field.as_deref() != field && others.iter().all(|e| e.0.field.as_deref() != field)
    });
    if let Some(Err(failed)) = source.map(ocd::compile) {
        others.extend(failed.issues.errors.iter().map(ApiError::from));
        more |= failed.issues.more;
    }
    report(first, others, more)
}

/// A storage error with the failures it carries, each placed by `locate`.
pub fn of_storage(mut error: ApiError, locate: impl Fn(ApiError) -> ApiError) -> ApiError {
    let others = error.0.node.as_mut().map(|n| std::mem::take(&mut n.others));
    let others = others.unwrap_or_default();
    // The engine stops at one more than a report holds.
    let more = others.len() >= MAX_FAILURES;
    let others = others.into_iter().map(|e| locate(e.into())).collect();
    report(locate(error), others, more)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fagent_storage::StorageError;

    fn error(message: &str, line: u64) -> ApiError {
        let mut error = StorageError::validation("props.x", message);
        let node = error.node_context();
        node.node_kind = Some("text".into());
        node.allowed_keys = Some(vec!["fill".into()]);
        ApiError::from(error).with_detail("line", json!(line))
    }

    #[test]
    fn others_are_ordered_bounded_and_say_each_thing_once() {
        let first = error("first", 9);
        let plain = first.value();
        assert_eq!(report(first.clone(), vec![], false).value(), plain);
        let told = report(first.clone(), vec![], true).value();
        assert_eq!(told["error"]["moreErrors"], true);
        assert!(told["error"].get("otherErrors").is_none());
        let others = vec![error("b", 7), error("a", 3), error("b", 5), error("b", 7)];
        let told = report(first.clone(), others, false).value();
        // A node kind's keys are told once, here by the first error.
        assert_eq!(
            told["error"]["otherErrors"],
            json!([
                {"code":"VALIDATION_FAILED","message":"a","field":"props.x","nodeKind":"text","line":3},
                {"code":"VALIDATION_FAILED","message":"b","field":"props.x","nodeKind":"text","line":5,
                 "alsoLines":[7]}
            ])
        );
        assert!(told["error"].get("moreErrors").is_none());
        let mut rest = told.clone();
        rest["error"].as_object_mut().unwrap().remove("otherErrors");
        assert_eq!(rest, plain);
        let many = (0..8).map(|n| error(&n.to_string(), n)).collect();
        let told = report(first, many, false).value();
        let list = told["error"]["otherErrors"].as_array().unwrap();
        assert_eq!(
            (list.len(), &told["error"]["moreErrors"]),
            (7, &json!(true))
        );
    }
}
