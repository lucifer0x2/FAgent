//! What stays of the text a board had.
use crate::resources::{Font, Resources};
use crate::shaped::Run;
use serde_json::json;
use std::sync::Arc;
use vello_common::kurbo::BezPath;

const SIZE: f32 = 16.0;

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
    let run = font.run(text, SIZE, 0.0).unwrap();
    font.outlines(&run, SIZE);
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
        let size = SIZE + step as f32 / 100.0;
        font.run("Aa", size, 0.0).unwrap();
        font.size(size).unwrap();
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
        let glyph = font.outline(40, SIZE).unwrap();
        let (first_lines, first_glyph) =
            first.get_or_insert_with(|| (lines.clone(), glyph.clone()));
        assert!(Arc::ptr_eq(first_glyph, &glyph), "{edit}");
        let mut both = first_lines.iter().zip(&lines);
        assert!(both.all(|(a, b)| Arc::ptr_eq(a, b)), "{edit}");
    }
    let font = font(&mut resources);
    assert!(font.shaped_bytes() < 200_000, "{}", font.shaped_bytes());
}
