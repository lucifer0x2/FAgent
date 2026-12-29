//! A native export observes only the selected subtree's paint resources. Hidden nodes
//! (`visible:false`) paint nothing, so their fonts and images stay out of the export.
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn resources(scene: &mut Value, readiness: &Value) -> Value {
    let nodes: Vec<&Value> = scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["hidden"] != true)
        .collect();
    let fonts: HashSet<String> = nodes
        .iter()
        .filter_map(|n| n["fontId"].as_str().map(str::to_owned))
        .collect();
    let assets: HashSet<String> = nodes
        .iter()
        .flat_map(|n| fagent_scene_input::asset_ids(n))
        .map(str::to_owned)
        .collect();
    for (field, ids) in [("fonts", &fonts), ("assets", &assets)] {
        if let Some(list) = scene[field].as_array_mut() {
            list.retain(|r| r["id"].as_str().is_some_and(|id| ids.contains(id)));
        }
    }
    Value::Array(
        readiness
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                r["id"].as_str().is_some_and(|id| {
                    if r["kind"] == "font" {
                        fonts.contains(id)
                    } else {
                        assets.contains(id)
                    }
                })
            })
            .cloned()
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn hidden_nodes_keep_their_resources_out_of_the_export() {
        let mut scene = json!({
            "nodes":[
                {"id":"shown","kind":"text","fontId":"body"},
                {"id":"ghost","kind":"text","fontId":"display","hidden":true},
                {"id":"photo","kind":"image","assetId":"photo","hidden":true}],
            "fonts":[{"id":"body"},{"id":"display"}],
            "assets":[{"id":"photo"}]});
        let readiness = json!([
            {"id":"body","kind":"font","status":"ready"},
            {"id":"display","kind":"font","status":"failed"},
            {"id":"photo","kind":"asset","status":"failed"}]);
        let kept = super::resources(&mut scene, &readiness);
        assert_eq!(kept, json!([{"id":"body","kind":"font","status":"ready"}]));
        assert_eq!(scene["fonts"], json!([{"id":"body"}]));
        assert_eq!(scene["assets"], json!([]));
    }

    #[test]
    fn an_asset_that_only_a_fill_names_stays_in_the_export() {
        let fill = |id: &str| json!([{"type":"image","assetId":id,"fit":"tile"}]);
        let mut scene = json!({
            "nodes":[{"id":"a","kind":"frame","assetId":null,"extraFills":fill("shown")},
                {"id":"b","kind":"frame","assetId":null,"extraFills":fill("ghost"),"hidden":true}],
            "fonts":[],"assets":[{"id":"shown"},{"id":"ghost"},{"id":"elsewhere"}]});
        let readiness = json!([
            {"id":"shown","kind":"asset","status":"ready"},
            {"id":"ghost","kind":"asset","status":"failed"}]);
        let kept = super::resources(&mut scene, &readiness);
        assert_eq!(
            kept,
            json!([{"id":"shown","kind":"asset","status":"ready"}])
        );
        assert_eq!(scene["assets"], json!([{"id":"shown"}]));
    }
}
