use super::{id, node_id, object, text};
use serde_json::{json, Value};
pub fn schema() -> Value {
    let mut variants = Vec::new();
    let mut add = |op: &str, mut props: Value, required: &[&str]| {
        props["op"] = json!({"const":op});
        let mut required = required.to_vec();
        required.push("op");
        variants.push(object(props, &required));
    };
    let props = json!({"type":"object","maxProperties":50});
    let index = json!({"type":"integer","minimum":0,"maximum":fagent_storage::MAX_NODES});
    add(
        "create_node",
        json!({"id":node_id(),"kind":{"enum":["page","frame","group","rectangle","text","image","instance","vector"]},"parentId":{"type":["string","null"],"maxLength":1160},"props":props,"index":index}),
        &["id", "kind", "parentId", "props"],
    );
    add(
        "update_node",
        json!({"id":node_id(),"props":props,"merge":{"type":"boolean"}}),
        &["id", "props"],
    );
    add(
        "reparent_node",
        json!({"id":node_id(),"parentId":node_id(),"index":index}),
        &["id", "parentId"],
    );
    add(
        "reorder_node",
        json!({"id":node_id(),"index":index}),
        &["id", "index"],
    );
    add("delete_subtree", json!({"id":node_id()}), &["id"]);
    let prefix = json!({"type":"string","maxLength":fagent_storage::validate::MAX_DUPLICATE_PREFIX,"pattern":"^[A-Za-z0-9_-]+$"});
    add(
        "duplicate_subtree",
        json!({"id":node_id(),"prefix":prefix,"parentId":node_id(),"index":index}),
        &["id", "prefix"],
    );
    add(
        "upsert_token",
        json!({"token":object(json!({"id":id(),"name":text(256),"type":{"enum":["color","dimension","number"]},"value":token_value()}),&["id","name","type","value"])}),
        &["token"],
    );
    add(
        "upsert_style",
        json!({"style":object(json!({"id":id(),"name":text(256),"kind":{"enum":["fill","text"]},"value":{"oneOf":[{"type":"string","maxLength":16},{"type":"object","maxProperties":50},{"type":"array","maxItems":8}]}}),&["id","name","kind","value"])}),
        &["style"],
    );
    let limits = fagent_storage::note_limits();
    let note = text(limits.text as u64);
    let author = text(limits.author as u64);
    add(
        "create_note",
        json!({"id":id(),"nodeId":node_id(),"text":note,"author":author}),
        &["id", "nodeId", "text"],
    );
    add(
        "reply_note",
        json!({"id":id(),"text":note,"author":author}),
        &["id", "text"],
    );
    add(
        "update_note",
        json!({"id":id(),"text":note,"resolved":{"type":"boolean"},"nodeId":node_id()}),
        &["id"],
    );
    add("delete_note", json!({"id":id()}), &["id"]);
    for (op, text) in [
        (
            "delete_subtree",
            "Also deletes notes on these nodes (deletedNoteIds).",
        ),
        (
            "duplicate_subtree",
            "Copies id and descendants as prefix+id, after id by default; notes and flowStart are not copied; result idMap.",
        ),
    ] {
        let found = variants
            .iter_mut()
            .find(|v| v["properties"]["op"]["const"] == op);
        if let Some(variant) = found {
            variant["description"] = json!(text);
        }
    }
    json!({"oneOf":variants})
}
fn token_value() -> Value {
    let branch = json!({"oneOf":[{"type":"number"},{"type":"string","maxLength":16},object(json!({"aliasId":id()}),&["aliasId"])]});
    json!({"oneOf":[branch.clone(),object(json!({"default":branch.clone(),"themes":{"type":"object","maxProperties":32,"additionalProperties":branch}}),&["default","themes"])]})
}
