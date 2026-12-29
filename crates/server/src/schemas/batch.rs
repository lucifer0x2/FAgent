//! `apply_batch` takes `operations` (JSON), `source` (OCD, compiled to the same operations), or
//! both (source first, one batch). Like `render_frame`, clients see a flat object because MCP
//! and the Anthropic API reject top-level combinators; the server validates the strict form.
use super::*;
use crate::ApiError;

pub(super) const INLINE_DESCRIPTION: &str = "Atomically apply 1–500 ordered JSON operations (2 MiB). update_node merge:true: props are a JSON merge patch (null deletes). Or send source: OCD line DSL (skill://fagent/ocd.md) compiled to operations run first. Only invalid batches fail, writing nothing and naming node, field and current value, or source line/column; otherErrors lists further independent failures: fix all, then resend. Last writer wins per top-level props key; parent+position is one property. Pass expectedRevision from your read: results list concurrent (≤20 {nodeId,key,revision} written since and overwritten here; concurrentTotal, or concurrentUnknown). strict:true rejects a stale one (REVISION_CONFLICT; with pageIds, only for those pages). Results list changedIds; above 20, changedCount and collateralIds: changed nodes no operation targets or creates (absent: none). dryRun:true returns the same minus concurrent, no writes. Replay identical key/body after lost responses; changed bodies need new keys. preview (longest edge, px) also returns the changed root frames (up to 8) as one image, with its revision, nodeIds and warnings.";
pub(super) const FILE_DESCRIPTION: &str = "apply_batch from a file in the project inbox (inboxDir): same rules, limits and results; preferred for large or iterative batches. A .ocd file is OCD source (line/column are the file's); others hold a pure JSON operation array. path: inbox-relative, or absolute inside it; no symlinks. The key covers the content, not the filename.";
const REQUIRED: [&str; 2] = ["projectId", "idempotencyKey"];
/// OCD source shares the 2 MiB cap of an inline batch. JSON Schema counts characters; the
/// compiler also enforces it in UTF-8 bytes (`ocd::apply`).
const SOURCE_MAX: u64 = 2 * 1024 * 1024;

fn common() -> Value {
    json!({"projectId":id(),"expectedRevision":{"type":"integer","minimum":0},
        "pageIds":{"type":"array","minItems":1,"maxItems":100,"uniqueItems":true,"items":id()},
        "idempotencyKey":id(),"dryRun":{"type":"boolean"},"strict":{"type":"boolean"},"preview":export::preview()})
}
fn operations() -> Value {
    json!({"type":"array","minItems":1,"maxItems":500,"items":operations::schema()})
}
/// One error for each operation that fails the published operation schema, up to one more
/// than `MAX_FAILURES`, only called after a batch failed. One each: a renamed field shows both
/// as an unknown and as a missing one.
pub(super) fn operation_errors(items: &[Value]) -> Vec<ApiError> {
    let schema = operations::schema();
    let check = |(i, op)| validation::validate_element(&schema, op, "operations", i).err();
    let errors = items.iter().enumerate().filter_map(check);
    errors.take(fagent_storage::MAX_FAILURES + 1).collect()
}
/// One error for each field but `operations` whose value the strict `schema` rejects.
pub(super) fn field_errors(schema: &Value, args: &Value) -> Vec<ApiError> {
    let fields = schema["properties"].as_object().into_iter().flatten();
    let fields = fields.filter(|(name, _)| *name != "operations");
    let check = |(name, field): (&String, &Value)| {
        let value = args.get(name)?;
        validation::validate_field(field, value, name).err()
    };
    fields.filter_map(check).collect()
}
/// What `tools/list` shows: both inputs, neither required.
pub(super) fn inline() -> Value {
    let mut properties = common();
    properties["operations"] = operations();
    properties["source"] = text(SOURCE_MAX);
    object(properties, &REQUIRED)
}
/// What `validate` enforces: `operations`, `source` or both (the combined count is checked
/// after compiling).
pub(super) fn inline_validation() -> Value {
    let mut with_operations = common();
    with_operations["operations"] = operations();
    let mut with_source = common();
    with_source["source"] = text(SOURCE_MAX);
    let mut with_both = with_operations.clone();
    with_both["source"] = text(SOURCE_MAX);
    let required = |inputs: &[&'static str]| [REQUIRED.as_slice(), inputs].concat();
    json!({"oneOf":[
        object(with_operations, &required(&["operations"])),
        object(with_source, &required(&["source"])),
        object(with_both, &required(&["source", "operations"])),
    ]})
}
pub(super) fn file() -> Value {
    let mut properties = common();
    properties["path"] = text(4096);
    object(properties, &["projectId", "idempotencyKey", "path"])
}
