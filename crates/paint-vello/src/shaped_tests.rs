//! What stays of the text a board had.
use crate::resources::{Font, Resources};
use crate::shaped::Run;
use fagent_layout::SceneNode;
use serde_json::{json, Value};
use std::sync::Arc;
use vello_common::kurbo::BezPath;

const SIZE: f32 = 16.0;

/// A text of `size` with the fields of `look`.
fn text(size: f32, look: Value) -> SceneNode {
    let mut node = json!({"id":"t","parentId":null,"kind":"text","fontId":"noto","fontSize":size,
        "bounds":{"x":0,"y":0,"width":10,"height":10},"lines":[],"lineHeight":24,"assetId":null,
        "fit":"contain","opacity":1,"clip":false,"radius":0,"crop":null,"fill":"#000"});
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    serde_json::from_value(node).unwrap()
}

fn resources() -> Resources {
    let manifest: fagent_layout::Font = serde_json::from_value(json!({
        "id": "noto", "family": "FAgent Noto Sans", "weight": 400, "style": "normal",
        "hash": "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d", "url": "/resources/noto.ttf"
    }))
    .unwrap();
    let font = include_bytes!("../../../renderer/fonts/NotoSans.ttf");
    let mut resources = Resources::new();
    resources.add_font(&manifest, font).unwrap();
    resources
}

fn font(resources: &mut Resources) -> &mut Font {
    resources.fonts.get_mut("noto").unwrap()
}

/// Draws a line, as far as the caches are concerned.
fn draw(font: &mut Font, text: &str) -> Arc<Run> {
    let set = font.setting(&self::text(SIZE, json!({})));
    let run = font.run(text, set).unwrap();
    font.outlines(&run, set);
    run
}

#[test]
fn labels_that_are_gone_are_forgotten() {
    const LIMIT: usize = 200_000;
    let mut resources = resources();
    let mut most = 0;
    for edit in 0..3000 {
        resources.forget_beyond(LIMIT);
        let font = font(&mut resources);
        draw(
            font,
            &format!("The label after edit {edit} of this long session"),
        );
        most = most.max(font.shaped_bytes());
    }
    assert!((LIMIT..2 * LIMIT + 5000).contains(&most), "{most} bytes");
}

/// As when someone drags a font size: every step is a size of its own.
#[test]
fn sizes_that_are_gone_are_forgotten() {
    let mut resources = resources();
    let mut most = 0;
    for step in 0..3000 {
        resources.forget_beyond(100_000);
        let font = font(&mut resources);
        let set = font.setting(&text(SIZE + step as f32 / 100.0, json!({})));
        font.run("Aa", set).unwrap();
        font.size(set).unwrap();
        most = most.max(font.sizes());
    }
    assert!((10..1500).contains(&most), "{most} sizes");
}

#[test]
fn what_is_on_screen_is_not_shaped_again() {
    let mut resources = resources();
    let screen: Vec<_> = (0..40)
        .map(|line| format!("Line {line} of the page"))
        .collect();
    let mut first: Option<(Vec<Arc<Run>>, Arc<BezPath>)> = None;
    for edit in 0..500 {
        // Less than one picture has.
        resources.forget_beyond(1000);
        let font = font(&mut resources);
        draw(font, &format!("Edit {edit}"));
        let lines: Vec<_> = screen.iter().map(|line| draw(font, line)).collect();
        let set = font.setting(&text(SIZE, json!({})));
        let glyph = font.outline(40, set).unwrap();
        let (first_lines, first_glyph) =
            first.get_or_insert_with(|| (lines.clone(), glyph.clone()));
        assert!(Arc::ptr_eq(first_glyph, &glyph), "{edit}");
        let mut both = first_lines.iter().zip(&lines);
        assert!(both.all(|(a, b)| Arc::ptr_eq(a, b)), "{edit}");
    }
    let font = font(&mut resources);
    assert!(font.shaped_bytes() < 200_000, "{}", font.shaped_bytes());
}

/// A label with tabular digits must never be drawn with the glyphs, or at the places, of one without.
#[test]
fn each_setting_has_lines_of_its_own_and_outlines_where_they_differ() {
    let mut resources = resources();
    let font = font(&mut resources);
    let looks = [
        json!({}),
        json!({"fontFeatures":{"smcp":1}}),
        json!({"fontFeatures":{"pnum":1}}),
        json!({"fontVariations":{"wdth":62.5}}),
        json!({"fontVariations":{"wdth":62.5},"fontFeatures":{"pnum":1}}),
        json!({"letterSpacing":1}),
    ];
    let nodes = looks.map(|look| text(SIZE, look));
    let settings = nodes.each_ref().map(|n| font.setting(n));
    let runs = settings.map(|set| font.run("office 11", set).unwrap());
    let glyphs: Vec<_> = runs.iter().map(|run| run.glyphs.to_vec()).collect();
    for (i, a) in glyphs.iter().enumerate() {
        assert!(glyphs[..i].iter().all(|b| a != b), "{i}");
        // Asked again, in any order, it is the same line.
        let set = font.setting(&nodes[i]);
        assert_eq!(set, settings[i]);
        assert!(Arc::ptr_eq(&runs[i], &font.run("office 11", set).unwrap()));
    }
    let o = settings.map(|set| font.outline(82, set).unwrap());
    let shared = |a: usize, b: usize| Arc::ptr_eq(&o[a], &o[b]);
    assert!(
        shared(0, 1) && shared(0, 2) && shared(0, 5),
        "features do not change a glyph"
    );
    assert!(shared(3, 4) && !shared(0, 3));
    assert_ne!(o[0], o[3]);
    let coords = settings.map(|set| font.size(set).unwrap().coords);
    assert_eq!(coords[3], coords[4]);
    assert_ne!(coords[0], coords[3]);
}

/// As when someone drags an axis.
#[test]
fn a_setting_that_was_dropped_is_not_mixed_up_with_a_new_one() {
    let mut resources = resources();
    let font = font(&mut resources);
    let narrow = |step: i32| {
        text(
            SIZE,
            json!({"fontVariations":{"wdth":62.5 + step as f32 / 8.0}}),
        )
    };
    let width = |font: &mut Font, step| {
        let set = font.setting(&narrow(step));
        font.run("mm", set).unwrap().glyphs[1].x
    };
    let first: Vec<f32> = (0..300).map(|step| width(font, step)).collect();
    assert!(first.is_sorted() && first[0] < first[299]);
    let again: Vec<f32> = (0..300).rev().map(|step| width(font, step)).collect();
    assert!(first.iter().eq(again.iter().rev()));
}
