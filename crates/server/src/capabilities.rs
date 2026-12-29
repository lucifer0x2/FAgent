//! Machine-readable authored keys, generated from the live validator catalog, and what each
//! consumer does with them. Most keys are supported everywhere, so only the exceptions are
//! listed. Facts describe implemented behavior, never runtime font/asset readiness.
use fagent_storage::{allowed_props, instances::OVERRIDE_KEYS, NODE_KINDS, PROPS};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

pub(super) const URI: &str = "fagent://capabilities";
pub(super) const NAME: &str = "FAgent consumer capabilities";

pub(super) fn text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| serde_json::to_string(&document()).unwrap())
}

/// What a consumer does with a key the document does not list.
const DEFAULT_FACT: &str = "supported";

/// The consumers that treat `key` differently from `DEFAULT_FACT`.
fn exceptions(key: &str) -> serde_json::Map<String, Value> {
    let Value::Object(mut facts) = facts(key) else {
        unreachable!("facts is an object")
    };
    facts.retain(|_, fact| fact != DEFAULT_FACT);
    facts
}

fn document() -> Value {
    let exceptions: serde_json::Map<String, Value> = PROPS
        .iter()
        .map(|spec| (spec.key.into(), exceptions(spec.key)))
        .filter(|(_, facts): &(String, serde_json::Map<_, _>)| !facts.is_empty())
        .map(|(key, facts)| (key, Value::Object(facts)))
        .collect();
    let keys: serde_json::Map<String, Value> = NODE_KINDS
        .iter()
        .map(|kind| (kind.as_str().into(), json!(allowed_props(kind))))
        .collect();
    let mut value = json!({
        "capabilityVersion":2,
        "sceneVersion":pipeline_version("SCENE_VERSION"),
        "rendererVersion":pipeline_version("RENDERER_VERSION"),
        "keysByKind":keys,"overrideKeys":OVERRIDE_KEYS,
        "consumers":["canvasPng","preview","svg"],"default":DEFAULT_FACT,"exceptions":exceptions,
        "statusMeaning":{"supported":"Implemented here, subject to documented value/kind restrictions. Every consumer supports every key of keysByKind except as listed in exceptions","metadata":"Preserved for discovery/export or implementation; paints no pixels","resting":"Only the resting/default result; interaction is not played","diagnostic":"Accepted, omitted or approximate here with an explicit diagnostic"},
        "runtime":"Static support only; cache by catalogFingerprint, sceneVersion and rendererVersion. Read job provenance/readiness/diagnostics for loaded resources and glyph coverage. No implicit font fallback or pixel-parity guarantee.",
        "restrictions":{"stroke":"Per-side CSS shorthand; dash (one width/color) and extra list entries need Vello (Chromium/Canvas2D: solid, first only); SVG omits the stroke of boxes (SVG_STROKE_NOT_EXPORTED)","path":"Entries take solid paint only. A Chromium server's PNG leaves vectors out (VECTOR_NOT_DRAWN)","shadow":"Box layers only, at most 8; states replace all layers. SVG omits shadow (SVG_SHADOW_NOT_EXPORTED).","fill":"Solids on text; boxes and vectors take every paint of skill://fagent/effects.md. Fill animation needs a solid resting fill.","text":"Plain strings; no mixed-style runs or authored RTL. Chromium export: no ellipsis (TEXT_ELLIPSIS_UNAVAILABLE). SVG keeps measured lines and embedded fonts, not outlines (SVG_TEXT_NOT_OUTLINED).","states":"Flat paint variants only; render_frame previews one requested state on all declaring nodes, SVG export included; preview plays declared interaction."}
    });
    value["restrictions"]["layout"] = json!("Row/column/free, decimal 0%–100% child dimensions on definite parent axes, up to 8 full, non-nested breakpoints per container, 8 responsive patches per node; the first inclusive maxWidth match uses the requested frame viewport. Row wrap needs definite positive width and positive minWidth on fill children.");
    value["restrictions"]["theme"] = json!("Frame/instance scope; nearest scoped ancestor wins over render/export fallback. Scoped names must exist in tokens (UNKNOWN_THEME); default always exists. Instance placement scopes apply; an explicit instance theme replaces the master root's. Scene/context/inspect report effectiveTheme.");
    value["restrictions"]["animations"] = json!("Canvas/PNG/SVG show resting animation props; HTML preview plays declared animations, including ancestor hover via triggerNodeId (a literal authored group/frame ancestor ID in the same root frame, hover tracks only). get_design_context.animated lists explicit triggerNodeId as discovery metadata.");
    value["restrictions"]["overrides"] = json!("Patches keyed by master descendant ID or <nestedInstanceId>/<descendantId> (keys in overrideKeys; merge rules in skill://fagent/instances.md). The master root is no target: its props go on the instance itself (keysByKind.instance).");
    value["catalogFingerprint"] = json!(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&value).unwrap())
    ));
    value
}

fn pipeline_version(name: &str) -> &'static str {
    // Compile-time source inclusion keeps this resource in sync without a second list of versions.
    include_str!("../../layout/src/lib.rs")
        .lines()
        .find(|line| line.starts_with(&format!("pub const {name}:")))
        .and_then(|line| line.split('"').nth(1))
        .expect("layout pipeline version")
}

fn facts(key: &str) -> Value {
    let (canvas, preview, svg) = match key {
        "name" | "component" | "slot" | "exportSettings" | "flowStart" => {
            ("metadata", "metadata", "metadata")
        }
        "links" => ("metadata", "supported", "metadata"),
        "animations" => ("resting", "supported", "resting"),
        "states" => ("supported", "supported", "supported"),
        "stroke" | "shadow" => ("supported", "supported", "diagnostic"),
        "text" => ("supported", "supported", "diagnostic"),
        // Chromium-backend exports clip with TEXT_ELLIPSIS_UNAVAILABLE.
        "textOverflow" => ("diagnostic", "supported", "diagnostic"),
        // Chromium-backend PNGs leave vectors out with VECTOR_NOT_DRAWN.
        "path" => ("diagnostic", "supported", "supported"),
        // Chromium-backend PNGs have round corners, with CANVAS_NOT_DRAWN.
        "cornerSmoothing" => ("diagnostic", "supported", "supported"),
        "visible" | "styleId" | "x" | "y" | "width" | "height" | "minWidth" | "maxWidth"
        | "minHeight" | "maxHeight" | "layout" | "fontId" | "fontSize" | "lineHeight" | "fill"
        | "opacity" | "clip" | "radius" | "assetId" | "fit" | "crop" | "componentId"
        | "overrides" | "slotId" | "responsive" | "letterSpacing" | "textAlign"
        | "textDecoration" | "textTransform" | "fontFamily" | "textWrap" | "fontWeight"
        | "fontStyle" | "theme" | "maxLines" | "viewBox" | "fillRule" => {
            ("supported", "supported", "supported")
        }
        _ => ("unclassified", "unclassified", "unclassified"),
    };
    json!({"canvasPng":canvas,"preview":preview,"svg":svg})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The facts a reader derives for one key: the default, then its exceptions.
    fn derived(doc: &Value, key: &str) -> Value {
        let consumers = doc["consumers"].as_array().unwrap();
        let fact = |consumer: &Value| {
            let name = consumer.as_str().unwrap();
            let listed = doc["exceptions"][key].get(name);
            (name.to_owned(), listed.unwrap_or(&doc["default"]).clone())
        };
        Value::Object(consumers.iter().map(fact).collect())
    }

    /// Capability version 1 listed every key with its kinds and three consumer facts. These are
    /// its facts, copied from that document: `[canvasPng, preview, svg]` and the keys with them.
    const VERSION_1: &[([&str; 3], &str)] = &[
        (["metadata", "metadata", "metadata"], "component slot name exportSettings flowStart"),
        (["metadata", "supported", "metadata"], "links"),
        (["resting", "supported", "resting"], "animations"),
        (["supported", "supported", "diagnostic"], "text stroke shadow"),
        (["diagnostic", "supported", "diagnostic"], "textOverflow"),
        (
            ["supported", "supported", "supported"],
            "componentId slotId overrides theme visible styleId x y width height minWidth maxWidth \
             minHeight maxHeight layout responsive fontId fontFamily fontWeight fontStyle fontSize \
             lineHeight textWrap letterSpacing textAlign textDecoration textTransform maxLines \
             fill opacity clip radius assetId fit crop states",
        ),
    ];

    #[test]
    fn every_version_1_fact_is_derived_from_the_exceptions() {
        let doc: Value = serde_json::from_str(text()).unwrap();
        assert_eq!(doc["capabilityVersion"], 2);
        let mut keys = 0;
        for (facts, names) in VERSION_1 {
            let [canvas, preview, svg] = facts;
            let expected = json!({"canvasPng":canvas,"preview":preview,"svg":svg});
            for key in names.split_whitespace() {
                assert_eq!(derived(&doc, key), expected, "{key}");
                keys += 1;
            }
        }
        assert_eq!(keys, 47, "version 1 listed 47 keys");
    }

    #[test]
    fn every_accepted_key_has_consumer_facts_and_actual_kind_keys() {
        let doc: Value = serde_json::from_str(text()).unwrap();
        for spec in PROPS {
            // `keysByKind` publishes every key, so a missing exception means "supported".
            let kinds = NODE_KINDS.iter().filter(|kind| {
                let keys = doc["keysByKind"][kind.as_str()].as_array().unwrap();
                keys.contains(&json!(spec.key))
            });
            assert!(kinds.count() > 0, "{}", spec.key);
            assert_eq!(derived(&doc, spec.key), facts(spec.key), "{}", spec.key);
            assert!(
                !facts(spec.key).to_string().contains("unclassified"),
                "Classify {} against each consumer",
                spec.key
            );
        }
        for kind in NODE_KINDS {
            assert_eq!(
                doc["keysByKind"][kind.as_str()],
                json!(allowed_props(&kind))
            );
        }
        let types = include_str!("../../../renderer/types.ts");
        for key in ["SCENE_VERSION", "RENDERER_VERSION"] {
            assert!(types.contains(&format!("{key} = \"{}\"", pipeline_version(key))));
        }
        assert_eq!(doc["overrideKeys"], json!(OVERRIDE_KEYS));
        assert!(doc["restrictions"]["overrides"]
            .as_str()
            .unwrap()
            .contains("overrideKeys"));
        assert_eq!(facts("states")["svg"], "supported");
        let svg_export = [
            include_str!("jobs/export_svg.rs"),
            include_str!("jobs/undrawn.rs"),
        ]
        .concat();
        for (prop, diagnostic) in [
            ("stroke", "SVG_STROKE_NOT_EXPORTED"),
            ("shadow", "SVG_SHADOW_NOT_EXPORTED"),
            ("text", "SVG_TEXT_NOT_OUTLINED"),
        ] {
            assert_eq!(facts(prop)["svg"], "diagnostic");
            assert!(svg_export.contains(diagnostic));
            assert!(doc["restrictions"].to_string().contains(diagnostic));
        }
        let missing = crate::vector_diagnostics::NOT_DRAWN;
        assert_eq!(facts("path")["canvasPng"], "diagnostic");
        assert!(doc["restrictions"]["path"]
            .as_str()
            .unwrap()
            .contains(missing));
    }
}
