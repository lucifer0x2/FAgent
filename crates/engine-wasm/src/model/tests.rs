use super::*;
use crate::draw::{draw, Backdrop, View};
use crate::frame::Placement;
use fagent_scene_wasm::SceneEngine;
use serde_json::{json, Value};

const FONT: &[u8] = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
const HASH: &str = "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d";

fn snapshot(revision: u64, title: &str) -> Value {
    json!({
        "schemaVersion":4,"projectId":"engine","slug":"test","name":"Test","revision":revision,
        "nodes":[
            {"id":"page","parentId":null,"sortKey":0,"kind":"page","props":{}},
            {"id":"frame","parentId":"page","sortKey":0,"kind":"frame",
                "props":{"width":200,"height":100,"clip":true,"fill":"#ffffff"}},
            {"id":"card","parentId":"frame","sortKey":0,"kind":"frame",
                "props":{"x":10,"y":10,"width":120,"height":60,"fill":"#2255ff","clip":true}},
            {"id":"inner","parentId":"card","sortKey":0,"kind":"frame",
                "props":{"x":100,"y":0,"width":80,"height":30,"fill":"#ff0000"}},
            {"id":"text","parentId":"frame","sortKey":1,"kind":"text",
                "props":{"text":title,"fontId":"font","fontSize":16,"lineHeight":24,
                    "width":160,"height":"hug","x":180,"y":70}},
            {"id":"other","parentId":"page","sortKey":1,"kind":"frame",
                "props":{"width":100,"height":100,"fill":"#00ff00"}}
        ],
        "tokens":[],"styles":[],"assets":[],
        "fonts":[{"id":"font","family":"Noto Sans","weight":400,"style":"normal",
            "assetId":null,"bundledId":"noto","contentHash":HASH,"license":"OFL","status":"ready"}],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    })
}

fn loaded(revision: u64) -> Model {
    let mut model = Model::new();
    model
        .load_snapshot(&snapshot(revision, "Hello engine").to_string())
        .unwrap();
    model.load_font("font", HASH, FONT).unwrap();
    model
}

fn place(id: &str, x: f64) -> Placement {
    Placement {
        id: id.into(),
        x,
        y: 0.0,
        width: 200.0,
        height: 100.0,
    }
}

fn digest(model: &Model, revision: u64, frame: &str) -> String {
    let keys: Value = serde_json::from_str(
        &model
            .frame_keys(
                revision,
                &json!([{"frameId":frame,"width":200,"height":100}]).to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    keys[0]["digest"].as_str().unwrap().to_owned()
}

#[test]
fn summary_matches_the_json_scene_the_canvas2d_path_receives() {
    let mut model = loaded(3);
    let summary = model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    let mut engine = SceneEngine::new();
    engine.load_font("font", HASH, FONT).unwrap();
    let scene: Value = serde_json::from_str(
        &engine
            .compute_json(
                &snapshot(3, "Hello engine").to_string(),
                "frame",
                200.,
                100.,
                "default",
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json!(summary.diagnostics), scene["diagnostics"]);
    assert_eq!(summary.node_count, scene["nodes"].as_array().unwrap().len());
    assert_eq!(
        summary.source_scene_key,
        scene["provenance"]["sourceSceneKey"]
    );
    assert_eq!(summary.fonts, vec!["font".to_owned()]);
    assert!(
        summary
            .diagnostics
            .iter()
            .any(|d| d["code"] == "TEXT_CONTENT_OUTSIDE_BOX"),
        "the text overflows the clipping frame"
    );
}

#[test]
fn staged_frames_are_invisible_until_committed() {
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0)]);
    model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    assert!(hit(&model, 20.0, 20.0, 3).is_none());
    assert!(model.commit("frame"));
    assert_eq!(hit(&model, 20.0, 20.0, 3), pair("frame", "card"));
}

#[test]
fn hit_test_follows_clip_ancestors_revision_and_board_offsets() {
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0), place("other", 300.0)]);
    for id in ["frame", "other"] {
        model.compute(3, id, 200.0, 100.0, "d").unwrap();
        model.commit(id);
    }
    // `inner` sticks out of the clipping `card`: only its visible part hits.
    assert_eq!(hit(&model, 115.0, 15.0, 3), pair("frame", "inner"));
    assert_eq!(hit(&model, 150.0, 15.0, 3), pair("frame", "frame"));
    assert_eq!(hit(&model, 310.0, 10.0, 3), pair("other", "other"));
    assert_eq!(hit(&model, 250.0, 10.0, 3), None);
    // A frame answering an older revision is not hit (stale until revalidated).
    assert_eq!(hit(&model, 20.0, 20.0, 4), None);
    let bounds = model.bounds("", Some(3), &["text".into(), "nope".into()]);
    assert_eq!(bounds[0].frame_id, "frame");
    assert!(model.bounds("other", Some(3), &["text".into()]).is_empty());
    assert!(model.bounds("frame", Some(4), &["text".into()]).is_empty());
    assert_eq!(bounds.len(), 1);
    assert_eq!(
        (bounds[0].x, bounds[0].y, bounds[0].kind.as_str()),
        (180.0, 70.0, "text")
    );
    assert!(bounds[0].lines >= 1);
}

#[test]
fn unchanged_content_moves_to_the_new_revision_without_recomputing() {
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0)]);
    let d3 = digest(&model, 3, "frame");
    model.compute(3, "frame", 200.0, 100.0, &d3).unwrap();
    model.commit("frame");
    model
        .load_snapshot(&snapshot(4, "Hello engine").to_string())
        .unwrap();
    assert_eq!(digest(&model, 4, "frame"), d3);
    assert!(model.reuse("frame", &d3, 4));
    assert_eq!(hit(&model, 20.0, 20.0, 4), pair("frame", "card"));
    model
        .load_snapshot(&snapshot(5, "Changed").to_string())
        .unwrap();
    assert!(!model.reuse("frame", &digest(&model, 5, "frame"), 5));
}

#[test]
fn layout_releases_frames_that_are_no_longer_placed() {
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0), place("other", 300.0)]);
    for id in ["frame", "other"] {
        model.compute(3, id, 200.0, 100.0, "d").unwrap();
        model.commit(id);
    }
    model.set_layout(vec![place("other", 0.0)]);
    assert!(model.frame("frame").is_none());
    assert_eq!(hit(&model, 10.0, 10.0, 3), pair("other", "other"));
}

#[test]
fn another_project_keeps_the_layout_the_page_sent_before_its_snapshot() {
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0)]);
    let d3 = digest(&model, 3, "frame");
    model.compute(3, "frame", 200.0, 100.0, &d3).unwrap();
    model.commit("frame");
    // Project switch: the page places the new project's frames, then syncs its snapshot.
    // Same revision and frame ids on purpose: nothing of the previous project carries over.
    model.set_layout(vec![place("frame", 0.0), place("other", 300.0)]);
    let mut next = snapshot(3, "Hello engine");
    next["projectId"] = json!("engine-next");
    model.load_snapshot(&next.to_string()).unwrap();
    assert!(
        model.frame("frame").is_none(),
        "the previous project's scene is dropped"
    );
    assert!(!model.reuse("frame", &d3, 3));
    assert_eq!(hit(&model, 20.0, 20.0, 3), None);
    for id in ["frame", "other"] {
        model.compute(3, id, 200.0, 100.0, "d").unwrap();
        assert!(model.commit(id));
    }
    let placed: Vec<_> = model.placed().map(|f| f.id().to_owned()).collect();
    assert_eq!(placed, ["frame", "other"], "committed frames are drawn");
    assert_eq!(hit(&model, 310.0, 10.0, 3), pair("other", "other"));
}

#[test]
fn compute_needs_the_accepted_revision_and_verified_fonts() {
    let mut model = Model::new();
    assert!(model.compute(3, "frame", 200.0, 100.0, "").is_err());
    model.load_snapshot(&snapshot(3, "x").to_string()).unwrap();
    assert_eq!(
        model
            .compute(3, "frame", 200.0, 100.0, "")
            .unwrap_err()
            .code,
        "FONT_MISSING"
    );
    assert!(model.load_font("font", &"0".repeat(64), FONT).is_err());
    assert!(!model.has_font("font", HASH));
}

#[test]
fn draws_placed_frames_with_backdrop_and_culls_offscreen_ones() {
    use fagent_paint_vello::vello_common::pixmap::Pixmap;
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0), place("other", 5000.0)]);
    for id in ["frame", "other"] {
        model.compute(3, id, 200.0, 100.0, "d").unwrap();
        model.commit(id);
    }
    let mut ctx = vello_cpu::RenderContext::new(240, 140);
    let view = View {
        scale: 1.0,
        tx: 20.0,
        ty: 20.0,
        width: 240.0,
        height: 140.0,
        ..View::default()
    };
    let stats = draw(&mut ctx, &mut model, &view);
    assert_eq!((stats.frames, stats.culled_frames), (1, 1));
    assert!(stats.glyphs > 0);
    assert!(!stats.analytic_shadows);
    let mut pixmap = Pixmap::new(240, 140);
    ctx.flush();
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    let px = |x: u16, y: u16| pixmap.sample(x, y);
    // Card fill (#2255ff) at frame-local (20, 20); backdrop shadow below the frame.
    let card = px(40, 40);
    assert_eq!((card.r, card.g, card.b, card.a), (0x22, 0x55, 0xff, 255));
    assert!(px(120, 126).a > 0, "drop shadow under the frame");
    assert_eq!(px(2, 2).a, 0);
    let small = View { scale: 0.1, ..view };
    let stats = draw(
        &mut vello_cpu::RenderContext::new(240, 140),
        &mut model,
        &small,
    );
    assert!(stats.analytic_shadows);
    assert_eq!(stats.glyphs, 0, "1.6 px text is drawn as LOD bars");
    assert!(stats.greeked > 0);
}

/// `[r, g, b, a]` of the frame drawn alone on a card, 40 px from the picture's corner.
fn on_a_card(props: Value, at: [(u16, u16); 3]) -> [[u8; 4]; 3] {
    use fagent_paint_vello::vello_common::pixmap::Pixmap;
    let mut document = snapshot(3, "Hello engine");
    document["nodes"][1]["props"] = props;
    let nodes = document["nodes"].as_array_mut().unwrap();
    nodes.retain(|node| node["parentId"] != "frame" && node["parentId"] != "card");
    let mut model = Model::new();
    model.load_snapshot(&document.to_string()).unwrap();
    model.set_layout(vec![place("frame", 0.0)]);
    model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    model.commit("frame");
    let view = View {
        tx: 40.0,
        ty: 40.0,
        width: 280.0,
        height: 180.0,
        backdrop: Backdrop::Card,
        ..View::default()
    };
    crate::make_pictures(
        &mut model,
        &view,
        &mut fagent_paint_vello::CpuShelf,
        &mut || true,
    );
    let mut ctx = vello_cpu::RenderContext::new(280, 180);
    draw(&mut ctx, &mut model, &view);
    let mut pixmap = Pixmap::new(280, 180);
    ctx.flush();
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    at.map(|(x, y)| {
        let pixel = pixmap.sample(x, y);
        [pixel.r, pixel.g, pixel.b, pixel.a]
    })
}

#[test]
fn a_card_follows_the_frame_radius_and_is_white_only_under_a_see_through_fill() {
    // The frame's corner, its middle, and below it.
    let at = [(41, 41), (140, 90), (140, 146)];
    let frame = |fill: &str, radius: u32| json!({"width":200,"height":100,"clip":true,"fill":fill,"radius":radius});
    let [corner, middle, below] = on_a_card(frame("#112233", 32), at);
    assert!(
        corner[3] < 40,
        "only shadow shows at a round corner: {corner:?}"
    );
    assert_eq!(middle, [0x11, 0x22, 0x33, 255]);
    assert!(below[3] > 0 && below[3] < 60, "a soft shadow: {below:?}");
    let [corner, middle, _] = on_a_card(frame("#00000000", 32), at);
    assert!(corner[3] < 40, "the white is rounded too: {corner:?}");
    assert_eq!(middle, [255; 4]);
    let [corner, ..] = on_a_card(frame("#112233", 0), at);
    assert_eq!(corner, [0x11, 0x22, 0x33, 255]);
}

/// The board is not seen through what a mask or an effect leaves of an opaque frame.
#[test]
fn a_card_is_white_under_a_frame_that_fades() {
    let with = |key: &str, value: Value| {
        let mut frame = json!({"width":200,"height":100,"clip":true,"fill":"#112233"});
        frame[key] = value;
        frame
    };
    // The left edge of the frame, its middle and its right edge.
    let at = [(41, 90), (140, 90), (238, 90)];
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#000"],[0.5,"#000"],[1,"#0000"]]});
    let [_, middle, right] = on_a_card(with("mask", fade), at);
    assert_eq!(middle, [0x11, 0x22, 0x33, 255]);
    assert!(right[3] == 255 && right[0] > 240, "{right:?}");
    let soft = json!([{"type":"blur","radius":6}]);
    let [left, middle, right] = on_a_card(with("effects", soft), at);
    assert_eq!(middle, [0x11, 0x22, 0x33, 255]);
    for edge in [left, right] {
        assert!(edge[3] == 255 && edge[0] > 0x60, "{edge:?}");
    }
}

fn hit(model: &Model, x: f64, y: f64, revision: u64) -> Option<(String, String)> {
    model.hit_test(x, y, revision).map(|b| (b.frame_id, b.id))
}

fn pair(frame: &str, node: &str) -> Option<(String, String)> {
    Some((frame.into(), node.into()))
}

#[test]
fn hit_results_carry_bounds_and_overlay_bounds_ignore_revision() {
    let mut model = loaded(3);
    model.set_layout(vec![place("frame", 0.0)]);
    model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    model.commit("frame");
    let hit = model.hit_test(20.0, 20.0, 3).unwrap();
    assert_eq!(
        (hit.x, hit.y, hit.width, hit.height),
        (10.0, 10.0, 120.0, 60.0)
    );
    assert_eq!(model.bounds("", None, &["card".into()]).len(), 1);
    assert!(model.bounds("", Some(4), &["card".into()]).is_empty());
}

#[test]
fn each_revision_is_resolved_once_and_never_reused_for_the_next() {
    let mut model = loaded(3);
    let first = digest(&model, 3, "frame");
    let a = model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    let again = model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    assert_eq!(a, again, "frames of one revision share its resolved nodes");
    model
        .load_snapshot(&snapshot(4, "A much longer title for the next revision").to_string())
        .unwrap();
    assert_ne!(
        digest(&model, 4, "frame"),
        first,
        "the new text is resolved"
    );
    let next = model.compute(4, "frame", 200.0, 100.0, "d").unwrap();
    assert_eq!(next.revision, 4);
    assert_ne!(next.source_scene_key, a.source_scene_key);
}

mod lod;
mod lod_bands;
mod records;
mod shared;
mod stack;
mod turns;

#[test]
fn hidden_nodes_report_hidden_bounds_and_are_never_hit() {
    let mut value = snapshot(3, "Hello engine");
    value["nodes"].as_array_mut().unwrap().push(json!(
        {"id":"ghost","parentId":"card","sortKey":1,"kind":"frame",
            "props":{"x":0,"y":0,"width":40,"height":40,"fill":"#000000","visible":false}}
    ));
    let mut model = Model::new();
    model.load_snapshot(&value.to_string()).unwrap();
    model.load_font("font", HASH, FONT).unwrap();
    model.set_layout(vec![place("frame", 0.0)]);
    model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    model.commit("frame");
    // `ghost` is a zero box at the card's origin (10, 10); edges are inclusive.
    let bounds = model.bounds("frame", Some(3), &["ghost".into()]);
    assert_eq!(
        (bounds[0].x, bounds[0].y, bounds[0].width),
        (10.0, 10.0, 0.0)
    );
    assert!(bounds[0].hidden, "the Inspector shows the node as hidden");
    let shown = model.bounds("frame", Some(3), &["card".into()]);
    assert!(!shown[0].hidden);
    let wire = serde_json::to_value(&bounds[0]).unwrap();
    assert_eq!(wire["hidden"], true);
    assert!(serde_json::to_value(&shown[0])
        .unwrap()
        .get("hidden")
        .is_none());
    assert_eq!(hit(&model, 10.0, 10.0, 3), pair("frame", "card"));
    assert_eq!(hit(&model, 30.0, 30.0, 3), pair("frame", "card"));
}

/// One image in two looks is two images for whoever loads them, of one asset.
#[test]
fn adjusted_images_are_images_of_their_own() {
    let mut snapshot = snapshot(1, "Hello");
    snapshot["assets"] = json!([{"id":"photo","contentHash":"abc","mediaType":"image/png",
        "byteSize":1,"relativeKey":"k","status":"ready"}]);
    let nodes = snapshot["nodes"].as_array_mut().unwrap();
    nodes.retain(|n| n["id"] != "text");
    let image = |adjust: Value| {
        json!({"id":format!("image{}", adjust["tint"]),"parentId":"frame","sortKey":5,"kind":"image",
            "props":{"width":50,"height":50,"assetId":"photo","adjust":adjust}})
    };
    nodes.push(image(json!({"tint":0.5})));
    nodes.push(json!({"id":"box","parentId":"frame","sortKey":6,"kind":"rectangle",
        "props":{"width":50,"height":50,"fill":{"type":"image","assetId":"photo","adjust":{"tint":0}}}}));
    let mut model = Model::new();
    model.load_snapshot(&snapshot.to_string()).unwrap();
    let summary = model.compute(1, "frame", 200.0, 100.0, "d").unwrap();
    let images: Vec<_> = summary.assets.iter().map(|a| (&*a.id, &*a.hash)).collect();
    let tinted = "photo?0,0,0,0,0.5,0,0";
    assert_eq!(images, [("photo", "abc"), (tinted, "abc")]);
    assert!(model.draws_image(tinted) && !model.draws_image("photo?0,0,0,0,0.25,0,0"));
}

/// Whatever is loaded first, the copies that takes have room together, and a small image keeps its pixels.
#[test]
fn adjusted_images_share_what_there_is_for_copies() {
    use fagent_paint_vello::pixmap_source;
    let mut snapshot = snapshot(1, "Hello");
    let asset = |id: &str| {
        json!({"id":id,"contentHash":"abc","mediaType":"image/png","byteSize":1,
        "relativeKey":"k","status":"ready"})
    };
    snapshot["assets"] = json!([asset("photo"), asset("icon")]);
    let nodes = snapshot["nodes"].as_array_mut().unwrap();
    nodes.retain(|n| n["id"] != "text");
    for asset in ["photo", "icon"] {
        for k in 0..41 {
            let adjust = json!({"tint": f64::from(k) / 64.0});
            nodes.push(
                json!({"id":format!("{asset}{k}"),"parentId":"frame","sortKey":5,"kind":"image",
                "props":{"width":50,"height":50,"assetId":asset,"adjust":adjust}}),
            );
        }
    }
    let mut model = Model::new();
    model.load_snapshot(&snapshot.to_string()).unwrap();
    let summary = model.compute(1, "frame", 200.0, 100.0, "d").unwrap();
    assert_eq!(summary.assets.len(), 82);
    let mut pixels = 0.0;
    for asset in &summary.assets {
        let (width, height) = if asset.id.starts_with("photo") {
            (4000, 3000)
        } else {
            (40, 30)
        };
        let side = model.longest_side(&asset.id, width, height);
        let is_whole = ["photo", "icon"].contains(&asset.id.as_str());
        assert!(
            side == width || width == 4000 && !is_whole,
            "{}: {side}",
            asset.id
        );
        if !is_whole {
            pixels += f64::from(side).powi(2) * 0.75;
        }
        // It says how large the image is, whatever its pixels are.
        let image = pixmap_source(vec![0; 4], 1, 1).unwrap();
        model.add_image(&asset.id, image.stretched(width, height));
    }
    assert!((32e6..=64e6).contains(&pixels), "{pixels}");
    assert_eq!(model.longest_side("elsewhere", 4000, 3000), 4000);
}

/// A board gets its frames one after the other: those that came first make room for the later ones, not each time
/// one comes, and whatever comes first.
#[test]
fn adjusted_images_make_room_for_those_that_come_later() {
    use fagent_paint_vello::pixmap_source;
    let mut snapshot = snapshot(1, "Hello");
    snapshot["assets"] = json!([{"id":"photo","contentHash":"abc","mediaType":"image/png",
        "byteSize":1,"relativeKey":"k","status":"ready"}]);
    const COUNT: usize = 41;
    let nodes = snapshot["nodes"].as_array_mut().unwrap();
    nodes.retain(|n| n["parentId"].is_null());
    let page = nodes[0]["id"].clone();
    for k in 0..COUNT {
        let frame = format!("f{k}");
        nodes.push(
            json!({"id":frame,"parentId":page,"sortKey":k,"kind":"frame",
            "props":{"width":200,"height":100}}),
        );
        // The keys of the later ones come before those of the first.
        let adjust = json!({"tint": 0.9 - k as f64 / 64.0});
        nodes.push(
            json!({"id":format!("i{k}"),"parentId":frame,"sortKey":1,"kind":"image",
            "props":{"width":50,"height":50,"assetId":"photo","adjust":adjust}}),
        );
    }
    let mut model = Model::new();
    model.load_snapshot(&snapshot.to_string()).unwrap();
    model.set_layout(
        (0..COUNT)
            .map(|k| place(&format!("f{k}"), 300.0 * k as f64))
            .collect(),
    );
    let size = (4000, 3000);
    let mut sides = std::collections::HashMap::new();
    let mut again = 0;
    for k in 0..COUNT {
        let frame = format!("f{k}");
        let summary = model.compute(1, &frame, 200.0, 100.0, "d").unwrap();
        let id = summary.assets[0].id.clone();
        let mut bring = |model: &mut Model, id: String| {
            let side = model.longest_side(&id, size.0, size.1);
            model.add_image(
                &id,
                pixmap_source(vec![0; 4], 1, 1)
                    .unwrap()
                    .stretched(size.0, size.1),
            );
            sides.insert(id, side);
        };
        bring(&mut model, id);
        for id in model.crowded() {
            bring(&mut model, id);
            again += 1;
        }
        assert!(model.crowded().is_empty(), "each is brought again once");
        model.commit(&frame);
        // The first way is no copy.
        let pixels: f64 = sides
            .values()
            .map(|side| f64::from(*side).powi(2) * 0.75)
            .sum();
        assert!(pixels <= 64e6 + 12e6, "{k}: {pixels}");
    }
    assert_eq!(sides.len(), COUNT);
    // Of a slow board with one more frame each time all would be brought again 820 times.
    assert!(again < 3 * COUNT, "{again}");
    let smallest = sides.values().min().unwrap();
    assert!(*smallest > 1000, "{smallest}");
}
