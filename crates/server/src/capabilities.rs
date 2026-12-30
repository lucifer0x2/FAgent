//! Machine-readable authored keys, generated from the live validator catalog, and what each
//! consumer does with them. Most keys are supported everywhere, so only the exceptions are
//! listed. Facts describe implemented behavior, never runtime font/asset readiness.
use fagent_storage::{allowed_props, instances::OVERRIDE_KEYS, NODE_KINDS, PROPS};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::OnceLock};

pub(super) const URI: &str = "fagent://capabilities";
pub(super) const NAME: &str = "FAgent consumer capabilities";

pub(super) fn text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| serde_json::to_string(&document()).unwrap())
}

/// What a consumer does with a key the document does not list.
const DEFAULT_FACT: &str = "supported";

const CONSUMERS: [&str; 3] = ["canvasPng", "preview", "svg"];
/// Stands for the names of all kinds in [`keys_by_kinds`].
const ALL: &str = "all";

/// The keys that a consumer treats differently from `DEFAULT_FACT`, by what it does with them.
fn exceptions(consumer: &str) -> BTreeMap<String, Vec<&'static str>> {
    let mut found = BTreeMap::<_, Vec<_>>::new();
    for spec in PROPS {
        let facts = facts(spec.key);
        let fact = facts[consumer].as_str().unwrap();
        if fact != DEFAULT_FACT {
            found.entry(fact.to_owned()).or_default().push(spec.key);
        }
    }
    found
}

/// Every key once, below the kinds that take it: their names with commas between, or [`ALL`].
fn keys_by_kinds() -> BTreeMap<String, Vec<&'static str>> {
    let mut found = BTreeMap::<_, Vec<_>>::new();
    for spec in PROPS {
        let takes = NODE_KINDS
            .iter()
            .filter(|kind| allowed_props(kind).contains(&spec.key));
        let kinds: Vec<&str> = takes.map(|kind| kind.as_str()).collect();
        let kinds = match kinds.len() == NODE_KINDS.len() {
            true => ALL.to_owned(),
            false => kinds.join(","),
        };
        found.entry(kinds).or_default().push(spec.key);
    }
    found
}

fn document() -> Value {
    let exceptions = CONSUMERS.map(|consumer| (consumer.to_owned(), json!(exceptions(consumer))));
    let exceptions = serde_json::Map::from_iter(exceptions);
    let mut value = json!({
        "capabilityVersion":3,
        "sceneVersion":pipeline_version("SCENE_VERSION"),
        "rendererVersion":pipeline_version("RENDERER_VERSION"),
        "keysByKinds":keys_by_kinds(),"overrideKeys":OVERRIDE_KEYS,
        "consumers":CONSUMERS,"default":DEFAULT_FACT,"exceptions":exceptions,
        "statusMeaning":{"supported":"Implemented here, subject to documented value/kind restrictions. Every consumer supports every key of keysByKinds except those in exceptions","metadata":"Preserved for discovery/export or implementation; paints no pixels","resting":"Only the resting/default result; interaction is not played","diagnostic":"Accepted, omitted or approximate here with an explicit diagnostic"},
        "runtime":"Static support only; cache by catalogFingerprint, sceneVersion and rendererVersion. Read job provenance/readiness/diagnostics for loaded resources and glyph coverage. No implicit font fallback or pixel-parity guarantee.",
        "restrictions":{"stroke":"Per-side CSS shorthand; dash (one width/color) and extra list entries need Vello (Chromium/Canvas2D: solid, first only); SVG omits the stroke of boxes (SVG_STROKE_NOT_EXPORTED). Paints: effects.md, dashes: shape.md, text: type.md","path":"Entries take solid paint only. A Chromium server's PNG leaves vectors out (VECTOR_NOT_DRAWN)","shadow":"At most 8 layers, 4 on text and vectors; states replace all layers. SVG has those of vectors only (SVG_SHADOW_NOT_EXPORTED).","fill":"Paints: skill://fagent/effects.md. Fill animation needs a solid resting fill.","text":"Plain strings; no mixed-style runs or authored RTL. Chromium server: no features, axes or skipInk in exports and preview (TEXT_FEATURES_UNAVAILABLE), no ellipsis in exports (TEXT_ELLIPSIS_UNAVAILABLE); its PNG has no paint, outline or shadow of a text and no style or color of a textDecoration (CANVAS_NOT_DRAWN). SVG keeps measured lines and embedded fonts, not outlines (SVG_TEXT_NOT_OUTLINED).","states":"Flat paint variants only; render_frame previews one requested state on all declaring nodes, SVG export included; preview plays declared interaction."}
    });
    value["restrictions"]["layout"] = json!("Row/column/free, decimal 0%–100% child dimensions on definite parent axes, up to 8 full, non-nested breakpoints per container, 8 responsive patches per node; the first inclusive maxWidth match uses the requested frame viewport. Row wrap needs definite positive width and positive minWidth on fill children.");
    value["restrictions"]["theme"] = json!("Frame/instance scope; nearest scoped ancestor wins over render/export fallback. Scoped names must exist in tokens (UNKNOWN_THEME); default always exists. Instance placement scopes apply; an explicit instance theme replaces the master root's. Scene/context/inspect report effectiveTheme.");
    value["restrictions"]["animations"] = json!("Canvas/PNG/SVG show resting animation props; HTML preview plays declared animations, including ancestor hover via triggerNodeId (a literal authored group/frame ancestor ID in the same root frame, hover tracks only). get_design_context.animated lists explicit triggerNodeId as discovery metadata.");
    value["restrictions"]["overrides"] = json!("Patches keyed by master descendant ID or <nestedInstanceId>/<descendantId> (keys in overrideKeys; merge rules in skill://fagent/instances.md). The master root is no target: its props go on the instance itself.");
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
        // Nor do these have any effect, with CANVAS_NOT_DRAWN.
        "effects" => ("diagnostic", "supported", "diagnostic"),
        // Chromium-backend PNGs leave vectors out with VECTOR_NOT_DRAWN.
        "path" => ("diagnostic", "supported", "supported"),
        // Chromium-backend PNGs have round corners, with CANVAS_NOT_DRAWN.
        "cornerSmoothing" => ("diagnostic", "supported", "supported"),
        // A Chromium backend measures without them, with TEXT_FEATURES_UNAVAILABLE: its exports and the
        // preview of its scenes have none.
        "fontFeatures" | "fontVariations" => ("diagnostic", "diagnostic", "diagnostic"),
        // Chromium-backend PNGs draw a text on a path straight, with CANVAS_NOT_DRAWN.
        "blendMode" | "mask" | "isMask" | "adjust" | "rotate" | "flip" | "repeat" | "textPath" => {
            ("diagnostic", "supported", "supported")
        }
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
    use std::collections::BTreeSet;

    /// The facts a reader derives for one key: the default, but where an exception lists it.
    fn derived(doc: &Value, key: &str) -> Value {
        let consumers = doc["consumers"].as_array().unwrap();
        let fact = |consumer: &Value| {
            let name = consumer.as_str().unwrap();
            let mut facts = doc["exceptions"][name].as_object().unwrap().iter();
            let listed = facts.find(|(_, keys)| keys.as_array().unwrap().contains(&json!(key)));
            let fact = listed.map_or(doc["default"].clone(), |(fact, _)| json!(fact));
            (name.to_owned(), fact)
        };
        Value::Object(consumers.iter().map(fact).collect())
    }

    /// The keys a reader derives for one kind.
    fn derived_keys<'a>(doc: &'a Value, kind: &str) -> BTreeSet<&'a str> {
        let groups = doc["keysByKinds"].as_object().unwrap().iter();
        let own = groups.filter(|(kinds, _)| *kinds == ALL || kinds.split(',').any(|k| k == kind));
        let keys = own.flat_map(|(_, keys)| keys.as_array().unwrap());
        keys.map(|key| key.as_str().unwrap()).collect()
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
        assert_eq!(doc["capabilityVersion"], 3);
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
            // `keysByKinds` publishes every key once, so a missing exception means "supported".
            let groups = doc["keysByKinds"].as_object().unwrap().values();
            let listed = groups.flat_map(|keys| keys.as_array().unwrap());
            assert_eq!(
                listed.filter(|key| **key == spec.key).count(),
                1,
                "{}",
                spec.key
            );
            assert_eq!(derived(&doc, spec.key), facts(spec.key), "{}", spec.key);
            assert!(
                !facts(spec.key).to_string().contains("unclassified"),
                "Classify {} against each consumer",
                spec.key
            );
        }
        for kind in NODE_KINDS {
            let keys = derived_keys(&doc, kind.as_str());
            assert_eq!(keys, allowed_props(&kind).into_iter().collect());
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
        // Its code is where the property is explained.
        assert_eq!(facts("effects")["svg"], "diagnostic");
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
