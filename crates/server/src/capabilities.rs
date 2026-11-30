//! Machine-readable authored keys, generated from the live validator catalog.
//! Consumer facts describe implemented behavior, never runtime font/asset readiness.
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

fn document() -> Value {
    let properties: serde_json::Map<String, Value> = PROPS
        .iter()
        .map(|spec| {
            let kinds: Vec<_> = NODE_KINDS
                .iter()
                .filter(|kind| allowed_props(kind).contains(&spec.key))
                .map(|kind| kind.as_str())
                .collect();
            (
                spec.key.into(),
                json!({"authored":true,"kinds":kinds,"consumers":facts(spec.key)}),
            )
        })
        .collect();
    let keys: serde_json::Map<String, Value> = NODE_KINDS
        .iter()
        .map(|kind| (kind.as_str().into(), json!(allowed_props(kind))))
        .collect();
    let mut value = json!({
        "capabilityVersion":1,
        "sceneVersion":pipeline_version("SCENE_VERSION"),
        "rendererVersion":pipeline_version("RENDERER_VERSION"),
        "keysByKind":keys,"overrideKeys":OVERRIDE_KEYS,"properties":properties,
        "statusMeaning":{"supported":"Implemented here, subject to documented value/kind restrictions","metadata":"Preserved for discovery/export or implementation; paints no pixels","resting":"Only the resting/default result; interaction is not played","diagnostic":"Accepted, omitted or approximate here with an explicit diagnostic","unclassified":"No consumer claim; integration must classify this catalog addition"},
        "runtime":"Static support only. Read job provenance/readiness/diagnostics for loaded resources and glyph coverage. No implicit font fallback or pixel-parity guarantee.",
        "restrictions":{"stroke":"Per-side CSS shorthand; dash (one width/color) and extra list entries need Vello (Chromium/Canvas2D: solid, first only); SVG omits stroke (SVG_STROKE_NOT_EXPORTED)","shadow":"Box layers only, at most 8; states replace all layers. SVG omits shadow (SVG_SHADOW_NOT_EXPORTED).","fill":"Solids on text; boxes also take linear/radial gradients with 2..16 ordered solid-color/color-token stops. Fill animation needs a solid resting fill.","radius":"Scalar or CSS 1..4 corner shorthand; overlapping radii scale together.","text":"Plain strings; no mixed-style runs or authored RTL. Chromium export: no ellipsis (TEXT_ELLIPSIS_UNAVAILABLE). SVG keeps measured lines and embedded fonts, not outlines (SVG_TEXT_NOT_OUTLINED).","states":"Flat fill/opacity/radius/stroke/shadow variants only; render_frame previews one requested state on all declaring nodes, SVG export included; preview plays declared interaction."}
    });
    value["restrictions"]["layout"] = json!("Row/column/free, decimal 0%–100% child dimensions on definite parent axes, up to 8 full, non-nested breakpoints per container, 8 responsive patches per node; the first inclusive maxWidth match uses the requested frame viewport. Row wrap needs definite positive width and positive minWidth on fill children.");
    value["restrictions"]["theme"] = json!("Frame/instance scope; nearest scoped ancestor wins over render/export fallback. Scoped names must exist in tokens (UNKNOWN_THEME); default always exists. Instance placement scopes apply; an explicit instance theme replaces the master root's. Scene/context/inspect report effectiveTheme.");
    value["restrictions"]["animations"] = json!("Canvas/PNG/SVG show resting animation props; HTML preview plays declared animations, including ancestor hover via triggerNodeId (a literal authored group/frame ancestor ID in the same root frame, hover tracks only). get_design_context.animated lists explicit triggerNodeId as discovery metadata.");
    value["restrictions"]["overrides"] = json!("Patches keyed by master descendant ID, or <nestedInstanceId>/<descendantId> through nested instances (keys in overrideKeys): stroke and layout merge per key (breakpoints replace), shadow arrays and stroke lists replace, states merge per state. The master root is no target: its props (paint, size, layout) go on the instance itself (keysByKind.instance). Font keys, x/y and structure are not overridable.");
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
        "name" | "component" | "exportSettings" | "flowStart" => {
            ("metadata", "metadata", "metadata")
        }
        "links" => ("metadata", "supported", "metadata"),
        "animations" => ("resting", "supported", "resting"),
        "states" => ("supported", "supported", "supported"),
        "stroke" | "shadow" => ("supported", "supported", "diagnostic"),
        "text" => ("supported", "supported", "diagnostic"),
        // Chromium-backend exports clip with TEXT_ELLIPSIS_UNAVAILABLE.
        "textOverflow" => ("diagnostic", "supported", "diagnostic"),
        "visible" | "styleId" | "x" | "y" | "width" | "height" | "minWidth" | "maxWidth"
        | "minHeight" | "maxHeight" | "layout" | "fontId" | "fontSize" | "lineHeight" | "fill"
        | "opacity" | "clip" | "radius" | "assetId" | "fit" | "crop" | "componentId"
        | "overrides" | "responsive" | "letterSpacing" | "textAlign" | "textDecoration"
        | "textTransform" | "fontFamily" | "textWrap" | "fontWeight" | "fontStyle" | "theme"
        | "maxLines" => ("supported", "supported", "supported"),
        _ => ("unclassified", "unclassified", "unclassified"),
    };
    json!({"canvasPng":canvas,"preview":preview,"svg":svg})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_accepted_key_has_consumer_facts_and_actual_kind_keys() {
        let doc: Value = serde_json::from_str(text()).unwrap();
        assert_eq!(doc["properties"].as_object().unwrap().len(), PROPS.len());
        for spec in PROPS {
            assert!(doc["properties"].get(spec.key).is_some());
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
        let svg_export = include_str!("jobs/export_svg.rs");
        for (prop, diagnostic) in [
            ("stroke", "SVG_STROKE_NOT_EXPORTED"),
            ("shadow", "SVG_SHADOW_NOT_EXPORTED"),
            ("text", "SVG_TEXT_NOT_OUTLINED"),
        ] {
            assert_eq!(facts(prop)["svg"], "diagnostic");
            assert!(svg_export.contains(diagnostic));
            assert!(doc["restrictions"].to_string().contains(diagnostic));
        }
    }
}
