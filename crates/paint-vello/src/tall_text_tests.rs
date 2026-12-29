//! Letters that are taller than their font size, as Vietnamese ones with two marks are, in a view
//! that is drawn in parts and in a frame that clips.
use crate::direct_random_tests::resources;
use crate::direct_tests::{child, grounded, pair};
use crate::tests::node;
use crate::{encode_prepared, EncodeOptions, PaintScene, Prepared, Resources};
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const SIZE: f32 = 64.0;

/// `text` with its baseline at `y`.
fn text(parent: Option<&str>, text: &str, line_height: f32, y: f32) -> Value {
    let look = json!({"fill": "#000000", "fontId": "noto", "fontSize": SIZE,
        "lineHeight": line_height,
        "lines": [{"text": text, "x": 0, "y": SIZE, "width": 90}]});
    node("t", parent, "text", [120.0, y - SIZE, 100.0, SIZE], look)
}

/// The first `rows` of the view, drawn on their own.
fn draw(scene: &PaintScene, scale: f64, rows: u16, direct: bool, fonts: &mut Resources) -> Vec<u8> {
    let options = EncodeOptions {
        viewport: Some(Rect::new(0.0, 0.0, 400.0, rows.into())),
        whole_labels: true,
        direct,
        ..EncodeOptions::default()
    };
    let mut context = RenderContext::new(400, rows);
    let prepared = Prepared::new(scene);
    let camera = Affine::scale(scale);
    encode_prepared(&mut context, scene, &prepared, fonts, camera, options);
    context.flush();
    let mut pixmap = Pixmap::new(400, rows);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::Alpha)
}

/// A pan draws what comes into view beside what is there already: a part that ends within the
/// marks has to draw them, for the next one starts below.
#[test]
fn marks_over_the_line_are_drawn_in_the_part_they_reach_into() {
    const SEAM: u16 = 128;
    let mut fonts = resources();
    for (letters, line_height) in [("ẪM", 64.0), ("ỖM", 64.0), ("ẪM", 60.0), ("ẪM", 80.0)] {
        for scale in [1.0, 2.0] {
            let mut inked = 0;
            // The baseline from right under the seam to where nothing reaches over it.
            for below in (0..60).step_by(15).chain(60..70) {
                let y = (f32::from(SEAM) + below as f32 * scale as f32) / scale as f32;
                let scene = grounded(vec![text(None, letters, line_height, y)]);
                for direct in [false, true] {
                    let whole = draw(&scene, scale, 160, direct, &mut fonts);
                    let part = draw(&scene, scale, SEAM, direct, &mut fonts);
                    inked += usize::from(part.iter().any(|channel| *channel < 128));
                    let same = whole[..part.len()] == part[..];
                    assert!(same, "{letters}, {line_height}, {below} below, {scale}");
                }
            }
            assert!(inked > 10, "{inked}");
        }
    }
}

/// Whether a clip needs no layer is decided by the ink, and so has to be whether it cuts.
#[test]
fn marks_over_the_line_do_not_leave_the_frame_that_clips_them() {
    let mut fonts = resources();
    // More marks than any language stacks, as fonts for other scripts may be tall.
    let tower = "A\u{302}\u{301}\u{303}\u{306}\u{302}\u{301}M";
    for (letters, over) in [("ẪM", 0.0), ("ỖM", 0.0), ("Ẫ", 0.0), (tower, 40.0)] {
        for line_height in [60.0, 64.0, 80.0] {
            for top in (56..72).step_by(2) {
                let look = json!({"fill": "#ffffff", "clip": true});
                let nodes = vec![
                    node("card", None, "frame", [20.0, 60.0, 300.0, 400.0], look),
                    text(Some("card"), letters, line_height, 60.0 + top as f32 + over),
                    child(
                        "out",
                        [300.0, 150.0, 60.0, 20.0],
                        json!({"fill": "#2456d6"}),
                    ),
                ];
                let pair = pair(nodes, Affine::IDENTITY, &mut fonts);
                assert_eq!(pair.direct.layers, 0);
                let far = pair.over(8);
                assert_eq!(far, 0, "{letters}, {line_height}, {top} under the edge");
            }
        }
    }
}
