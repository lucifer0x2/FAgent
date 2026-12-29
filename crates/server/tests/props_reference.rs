#[allow(dead_code)] // `get` and `wait_job` are unused here.
mod support;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use support::{design, Server};

/// `props.md` and the resources it sends keys to.
const PROPS: [&str; 7] = [
    "skill://fagent/props.md",
    "skill://fagent/effects.md",
    "skill://fagent/shape.md",
    "skill://fagent/type.md",
    "skill://fagent/instances.md",
    "skill://fagent/animations.md",
    "skill://fagent/states.md",
];

/// The keys whose published row lists `kind`; `all` is every kind but `instance`, `all but page`
/// leaves out one more.
fn published_keys(doc: &str, kind: &str) -> BTreeSet<String> {
    let rows = doc.lines().filter(|line| line.starts_with("| `"));
    rows.filter_map(|row| {
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let listed = match cells[2].strip_prefix("all but ") {
            Some(other) => other != kind,
            None => cells[2] == "all" || cells[2].split(", ").any(|k| k == kind),
        };
        listed.then(|| cells[1].trim_matches('`').to_owned())
    })
    .collect()
}

/// A wrong key names itself, its node and kind, the kind's keys and a suggestion, and
/// the published property resources list exactly those keys for that kind.
#[tokio::test]
async fn unsupported_prop_error_matches_published_reference() {
    let s = Server::start().await;
    let listed = s.rpc("resources/list", json!({})).await;
    let mut doc = String::new();
    for uri in PROPS {
        assert!(listed["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["uri"] == uri && r["mimeType"] == "text/markdown"));
        let read = s.rpc("resources/read", json!({ "uri": uri })).await;
        doc.push_str(read["contents"][0]["text"].as_str().unwrap());
    }

    let p = s.project().await;
    s.batch(&p, 0, "design", design()).await;
    let cases = [
        (
            "rectangle",
            json!({"width":10,"height":10,"cornerRadius":6}),
            "cornerRadius",
            Some("radius"),
        ),
        (
            "text",
            json!({"text":"a","fontId":"font_bundled","fontSize":12,"lineHeight":16,"color":"#000"}),
            "color",
            Some("fill"),
        ),
        (
            "rectangle",
            json!({"width":10,"height":10,"assetId":"x"}),
            "assetId",
            None,
        ),
        ("vector", json!({"path":"M0 0h9","clip":true}), "clip", None),
        (
            "vector",
            json!({"path":"M0 0h9","svgPath":"M0 0h9"}),
            "svgPath",
            Some("path"),
        ),
    ];
    for (index, (kind, props, key, suggestion)) in cases.into_iter().enumerate() {
        let op =
            json!({"op":"create_node","id":"probe","kind":kind,"parentId":"frame","props":props});
        let result = s.batch(&p, 1, &format!("probe-{index}"), json!([op])).await;
        let error = &result["error"];
        assert_eq!(error["code"], "VALIDATION_FAILED", "{result}");
        assert_eq!(error["field"], format!("props.{key}"));
        assert_eq!(error["opIndex"], 0);
        assert_eq!(error["nodeId"], "probe");
        assert_eq!(error["nodeKind"], kind);
        assert_eq!(error.get("suggestion").and_then(Value::as_str), suggestion);
        let allowed = error["allowedKeys"].as_array().unwrap();
        let allowed: BTreeSet<String> = allowed
            .iter()
            .map(|key| key.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(published_keys(&doc, kind), allowed, "{kind}");
    }
}
