//! The kinds of paint a fill may be: their keys and limits, tokens per theme, states, styles,
//! overrides and merge writes, and which images a scene needs for them.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{read_scope::*, validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn project() -> Snapshot {
    let mut snapshot = fixture(1, 0);
    let add = |value: Value| serde_json::from_value(value).unwrap();
    snapshot.tokens.extend([
        add(json!({"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111111","themes":{"night":"#eeeeee80"}}})),
        add(json!({"id":"half","name":"Half","type":"number",
            "value":{"default":0.5,"themes":{"night":2}}})),
    ]);
    for (id, media) in [
        ("tile", "image/png"),
        ("later", "image/webp"),
        ("raw", "font/ttf"),
    ] {
        snapshot.assets.push(
            serde_json::from_value(json!({"id":id,"contentHash":id,"mediaType":media,
                "byteSize":1,"relativeKey":id,"status":"ready"}))
            .unwrap(),
        );
    }
    snapshot
}

/// `project` after `ops`.
fn after(ops: &[Operation]) -> Result<Snapshot> {
    let before = project();
    let mut candidate = Candidate::from_snapshot(&before);
    for op in ops {
        candidate.apply(op, &mut BTreeSet::new())?;
    }
    candidate.validate()?;
    let mut snapshot = before;
    snapshot.nodes = candidate.nodes.into_values().collect();
    snapshot.styles = candidate.styles.into_values().collect();
    Ok(snapshot)
}

fn filled(fill: &Value) -> Result<Snapshot> {
    after(&[update("child0", json!({"width":"fill","fill":fill}))])
}

fn resolved(snapshot: &Snapshot, theme: &str, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, theme).unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

fn stops() -> Value {
    json!([[0, "#fff"], [1, "#0000"]])
}

#[test]
fn every_kind_in_its_forms_is_accepted_and_kept_as_written() {
    for fill in [
        json!({"type":"linear","from":[-0.5,0],"to":[1.5,1],"stops":stops()}),
        json!({"type":"radial","angle":-30,"radius":[40,20],"stops":stops()}),
        json!({"type":"conic","stops":stops()}),
        json!({"type":"conic","angle":360,"center":[0,1],"stops":stops()}),
        json!({"type":"diamond","stops":stops()}),
        json!({"type":"diamond","center":[0.2,0.3],"radius":50,"angle":45,"stops":stops()}),
        json!({"type":"image","assetId":"tile"}),
        json!({"type":"image","assetId":"tile","fit":"contain"}),
        json!({"type":"image","assetId":"tile","fit":"fit","crop":{"x":0,"y":0.5,"width":1,"height":0.5}}),
        json!({"type":"image","assetId":"tile","fit":"tile","scale":0.25}),
    ] {
        let snapshot = filled(&fill).unwrap_or_else(|e| panic!("{fill}: {e:?}"));
        assert_eq!(resolved(&snapshot, "default", "child0")["fill"], fill);
    }
}

#[test]
fn an_error_names_the_key_of_the_paint() {
    let crop = json!({"x":0.5,"y":0,"width":0.6,"height":1});
    for (fill, field, says) in [
        (
            json!({"type":"swirl","stops":stops()}),
            "type",
            "conic, diamond, image",
        ),
        (
            json!({"type":"linear","from":[0,0],"stops":stops()}),
            "to",
            "both",
        ),
        (
            json!({"type":"linear","from":[0],"to":[1,1],"stops":stops()}),
            "from",
            "fractions",
        ),
        (
            json!({"type":"linear","from":[0,0],"to":[0,11],"stops":stops()}),
            "to",
            "-10..10",
        ),
        (
            json!({"type":"linear","from":[0,1],"to":[0,1.0],"stops":stops()}),
            "to",
            "different",
        ),
        // The numbers of a scene are half as long.
        (
            json!({"type":"linear","from":[0.5,0.5],"to":[0.5,0.50000001],"stops":stops()}),
            "to",
            "different",
        ),
        (
            json!({"type":"radial","radius":[4,1e-46],"stops":stops()}),
            "radius",
            "positive",
        ),
        (
            json!({"type":"linear","angle":0,"from":[0,1],"to":[0,0],"stops":stops()}),
            "angle",
            "either",
        ),
        (
            json!({"type":"radial","from":[0,1],"to":[0,0],"stops":stops()}),
            "from",
            "a radial gradient, which takes center",
        ),
        (
            json!({"type":"conic","radius":4,"stops":stops()}),
            "radius",
            "a conic gradient",
        ),
        (
            json!({"type":"conic","angle":400,"stops":stops()}),
            "angle",
            "range",
        ),
        (
            json!({"type":"diamond","center":[0.5],"stops":stops()}),
            "center",
            "fractions",
        ),
        (
            json!({"type":"diamond","radius":0,"stops":stops()}),
            "radius",
            "positive",
        ),
        (json!({"type":"conic"}), "stops", "2 to 16"),
        (json!({"type":"image"}), "assetId", "needs the assetId"),
        (
            json!({"type":"image","assetId":"gone"}),
            "assetId",
            "`gone` does not exist",
        ),
        (
            json!({"type":"image","assetId":"raw"}),
            "assetId",
            "image asset",
        ),
        (
            json!({"type":"image","assetId":"tile","fit":"fill"}),
            "fit",
            "cover",
        ),
        (
            json!({"type":"image","assetId":"tile","scale":2}),
            "scale",
            "tile",
        ),
        (
            json!({"type":"image","assetId":"tile","fit":"tile","scale":0}),
            "scale",
            "range",
        ),
        (
            json!({"type":"image","assetId":"tile","fit":"tile","crop":crop}),
            "crop",
            "whole image",
        ),
        (
            json!({"type":"image","assetId":"tile","crop":crop}),
            "crop",
            "inside the source",
        ),
        (
            json!({"type":"image","assetId":"tile","stops":stops()}),
            "stops",
            "an image, which takes assetId",
        ),
    ] {
        let error = filled(&fill).unwrap_err();
        let expected = format!("fill.{field}");
        assert_eq!(
            error.field.as_deref(),
            Some(&*expected),
            "{fill}: {error:?}"
        );
        assert!(error.message.contains(says), "{fill}: {}", error.message);
        // The same in a state, with its place in front.
        let error = after(&[update(
            "child0",
            json!({"width":"fill","states":{"hover":{"fill":fill}}}),
        )])
        .unwrap_err();
        let expected = format!("props.states.hover.{expected}");
        assert_eq!(
            error.field.as_deref(),
            Some(&*expected),
            "{fill}: {error:?}"
        );
    }
    let missing = filled(&json!({"type":"image","assetId":"gone"})).unwrap_err();
    assert_eq!(missing.node.unwrap().missing.as_deref(), Some("asset:gone"));
}

#[test]
fn tokens_resolve_in_the_theme_of_the_node() {
    let conic = json!({"type":"conic","stops":[[0,{"tokenId":"ink"}],[1,"#fff"]]});
    let tile = json!({"type":"image","assetId":"tile","fit":"tile","scale":{"tokenId":"half"}});
    let snapshot = after(&[
        update("child0", json!({"width":"fill","fill":conic})),
        update("group0", json!({"width":100,"height":100,"fill":tile})),
    ])
    .unwrap();
    // `frame0` has the theme `night`.
    let night = resolved(&snapshot, "default", "child0");
    assert_eq!(night["fill"]["stops"][0][1], "#eeeeee80");
    let night = resolved(&snapshot, "default", "group0");
    assert_eq!(night["fill"]["scale"], 2);
    let error =
        filled(&json!({"type":"image","assetId":"tile","fit":"tile","scale":{"tokenId":"ink"}}));
    assert_eq!(error.unwrap_err().field.as_deref(), Some("fill.scale"));
}

fn style(id: &str, value: Value) -> Operation {
    serde_json::from_value(json!({"op":"upsert_style",
        "style":{"id":id,"name":id,"kind":"fill","value":value}}))
    .unwrap()
}

#[test]
fn a_fill_style_may_be_any_paint_and_no_color() {
    let image = json!({"type":"image","assetId":"tile","fit":"tile"});
    let snapshot = after(&[
        style("photo", image.clone()),
        update("child0", json!({"width":"fill","fill":{"styleId":"photo"}})),
        update(
            "group0",
            json!({"width":100,"height":100,"styleId":"photo"}),
        ),
    ])
    .unwrap();
    for id in ["child0", "group0"] {
        assert_eq!(resolved(&snapshot, "default", id)["fill"], image);
    }
    let gone = after(&[style("photo", json!({"type":"image","assetId":"gone"}))]).unwrap_err();
    assert_eq!(gone.field.as_deref(), Some("fill.assetId"));

    // Where only a color will do.
    for (value, noun) in [
        (image, "the fill style is an image"),
        (
            json!({"type":"conic","stops":stops()}),
            "the fill style is a conic gradient",
        ),
    ] {
        let shadow = json!({"shadow":[{"color":{"styleId":"photo"}}]});
        let error = after(&[style("photo", value), update("child0", shadow)]).unwrap_err();
        assert!(error.message.contains(noun), "{error:?}");
    }
}

#[test]
fn animated_fills_stay_solid() {
    let image = json!({"type":"image","assetId":"tile"});
    let animation =
        json!([{"name":"in","duration":100,"keyframes":[{"fill":"#000"},{"fill":"#fff"}]}]);
    let error = after(&[update(
        "child0",
        json!({"width":10,"fill":image,"animations":animation}),
    )]);
    assert!(error
        .unwrap_err()
        .message
        .contains("fill is an image, which"));
}

#[test]
fn an_override_and_a_merge_write_replace_the_whole_paint() {
    let tile = json!({"type":"image","assetId":"tile","fit":"tile","scale":2});
    let cover = json!({"type":"image","assetId":"later"});
    let merge = |id: &str, props: Value| Operation::UpdateNode {
        merge: true,
        id: id.into(),
        props,
    };
    let snapshot = after(&[
        update(
            "master",
            json!({"component":{"name":"Inner"},"width":100,"height":100,"fill":tile}),
        ),
        update(
            "instance0",
            json!({"componentId":"outer","overrides":{"nested":{"fill":cover}}}),
        ),
        update("child0", json!({"width":"fill","fill":tile})),
        merge("child0", json!({"fill":cover})),
    ])
    .unwrap();
    assert_eq!(
        resolved(&snapshot, "default", "instance0/nested")["fill"],
        cover
    );
    assert_eq!(resolved(&snapshot, "default", "child0")["fill"], cover);
    let input = scene(&snapshot, "default");
    assert_eq!(assets(&input), ["image", "later"], "not that of the master");
}

fn scene(snapshot: &Snapshot, state: &str) -> Value {
    let options = SceneOptions {
        frame_id: "frame0".into(),
        width: 800.,
        height: 600.,
        theme: "default".into(),
        state: state.into(),
    };
    make_input(snapshot, &options).unwrap()
}

fn assets(input: &Value) -> Vec<&str> {
    let mut ids: Vec<_> = input["assets"].as_array().unwrap().iter().collect();
    ids.sort_by_key(|a| a["id"].as_str());
    ids.into_iter().map(|a| a["id"].as_str().unwrap()).collect()
}

#[test]
fn a_scene_needs_the_images_of_its_paints_in_the_state_it_shows() {
    let tile = json!({"type":"image","assetId":"tile","fit":"tile"});
    let later = json!({"type":"image","assetId":"later"});
    let snapshot = after(&[
        style("photo", tile),
        update(
            "child0",
            json!({"width":"fill","fill":{"styleId":"photo"},"states":{"hover":{"fill":later}}}),
        ),
    ])
    .unwrap();
    assert_eq!(assets(&scene(&snapshot, "default")), ["image", "tile"]);
    assert_eq!(
        assets(&scene(&snapshot, "hover")),
        ["image", "later", "tile"]
    );
    assert_eq!(assets(&scene(&snapshot, "focus")), ["image", "tile"]);

    // The guards of a page and the identity of a frame depend on it too.
    let scoped = ScopedSnapshot::validate(&snapshot).unwrap();
    let nodes = scoped.expand(ReadScope::Page("page0"), true).unwrap();
    let keys = validate::reference_keys(
        &nodes
            .expanded
            .iter()
            .find(|n| n.id == "child0")
            .unwrap()
            .props,
    );
    assert!(keys.contains("style:photo") && keys.contains("asset:later"));
    let basis = |snapshot: &Snapshot| {
        let resolved = ResolvedNodes::new(snapshot, "default").unwrap();
        let options = SceneOptions {
            frame_id: "frame0".into(),
            width: 800.,
            height: 600.,
            theme: "default".into(),
            state: "default".into(),
        };
        frame_content_basis(snapshot, &resolved, &options).unwrap()
    };
    let before = basis(&snapshot);
    let mut changed = snapshot;
    changed
        .assets
        .iter_mut()
        .find(|a| a.id == "tile")
        .unwrap()
        .content_hash = "new".into();
    assert_ne!(basis(&changed), before);
}

/// A vector's own fill takes them all, an entry of its path a color.
#[test]
fn a_vector_is_filled_like_a_box() {
    let icon = |props: Value| {
        let mut all = json!({"path":[{"d":"M0 0h9v9H0z"}],"viewBox":[24,24]});
        all.as_object_mut()
            .unwrap()
            .extend(props.as_object().unwrap().clone());
        let op =
            json!({"op":"create_node","id":"icon","kind":"vector","parentId":"frame0","props":all});
        after(&[serde_json::from_value(op).unwrap()])
    };
    let photo = json!({"type":"image","assetId":"tile"});
    let later = json!({"type":"image","assetId":"later","fit":"tile"});
    let conic = json!({"type":"conic","stops":[[0,{"tokenId":"ink"}],[1,"#fff"]]});
    let snapshot = icon(json!({"fill":photo,"states":{"hover":{"fill":later}}})).unwrap();
    assert_eq!(resolved(&snapshot, "default", "icon")["fill"], photo);
    assert_eq!(assets(&scene(&snapshot, "default")), ["image", "tile"]);
    assert_eq!(
        assets(&scene(&snapshot, "hover")),
        ["image", "later", "tile"]
    );
    let snapshot = icon(json!({"fill":conic})).unwrap();
    let fill = &resolved(&snapshot, "default", "icon")["fill"];
    assert_eq!(fill["stops"][0][1], "#eeeeee80");
    for (props, field) in [
        (
            json!({"fill":{"type":"image","assetId":"gone"}}),
            "fill.assetId",
        ),
        (json!({"fill":{"type":"conic"}}), "fill.stops"),
        (
            json!({"path":[{"d":"M0 0h9v9H0z","fill":photo}]}),
            "props.path[0].fill",
        ),
    ] {
        let error = icon(props).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field), "{error:?}");
    }
}

#[test]
fn every_asset_that_a_scene_node_names_is_found() {
    let node = json!({"assetId":"own","fill":"#fff","lines":[],
        "extraFills":[{"type":"image","assetId":"under"},{"type":"image","assetId":"over"}]});
    let found: BTreeSet<_> = asset_ids(&node).into_iter().collect();
    assert_eq!(found, ["over", "own", "under"].into());
    assert!(asset_ids(&json!({"assetId":null,"fill":"#fff"})).is_empty());
}
