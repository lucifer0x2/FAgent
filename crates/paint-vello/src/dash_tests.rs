//! Dashed strokes drawn by `vello_cpu`, checked pixel by pixel against the solid ring.
use crate::tests::{node, px, render, scene};
use crate::{encode, EncodeOptions, Resources};
use serde_json::{json, Value};
use vello_common::kurbo::Affine;
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

/// Straight RGBA8 pixels of one stroked frame on a `w`×`h` canvas.
fn draw(b: [f32; 4], stroke: Value, radius: f32, w: f64, h: f64) -> (Vec<u8>, u16) {
    let s = scene(
        vec![node(
            "box",
            None,
            "frame",
            b,
            json!({"stroke": stroke, "radius": radius}),
        )],
        w,
        h,
    );
    let (data, width, _) = render(&s, EncodeOptions::default());
    (data, width)
}

fn alphas(data: &[u8]) -> impl Iterator<Item = u8> + '_ {
    data.chunks(4).map(|p| p[3])
}

fn stroke(width: Value, align: &str, dash: Option<[f32; 2]>) -> Value {
    let mut s = json!({"color": ["#000000", "#000000", "#000000", "#000000"], "width": width, "align": align});
    if let Some(d) = dash {
        s["dash"] = json!(d);
    }
    s
}

#[test]
fn square_box_dashes_start_at_the_top_left_and_run_clockwise() {
    // Centreline (3,3)-(43,23): perimeter 120 = 12 periods of [6, 4].
    let b = [2.0, 2.0, 42.0, 22.0];
    let (data, w) = draw(
        b,
        stroke(json!([2, 2, 2, 2]), "inside", Some([6.0, 4.0])),
        0.0,
        46.0,
        26.0,
    );
    for y in [2, 3] {
        assert_eq!(
            px(&data, w, 2, y)[3],
            0,
            "corner square before the first dash"
        );
        for x in (3..9).chain(13..19) {
            assert_eq!(px(&data, w, x, y), [0, 0, 0, 255], "dash at x={x}, y={y}");
        }
        for x in 9..13 {
            assert_eq!(px(&data, w, x, y)[3], 0, "gap at x={x}, y={y}");
        }
    }
    // Right edge: the fifth dash starts at the top-right corner and runs down.
    for y in 3..9 {
        assert_eq!(px(&data, w, 42, y), [0, 0, 0, 255], "right dash at y={y}");
    }
    assert_eq!(px(&data, w, 42, 10)[3], 0, "right gap");
    assert_eq!(px(&data, w, 20, 12)[3], 0, "inside the box");
}

#[test]
fn rounded_dashes_stay_inside_the_solid_ring_with_their_share_of_ink() {
    for align in ["center", "outside"] {
        let b = [12.0, 12.0, 60.0, 40.0];
        let solid = draw(
            b,
            stroke(json!([4, 4, 4, 4]), align, None),
            12.0,
            84.0,
            64.0,
        )
        .0;
        let dashed = draw(
            b,
            stroke(json!([4, 4, 4, 4]), align, Some([6.0, 4.0])),
            12.0,
            84.0,
            64.0,
        )
        .0;
        for (i, (d, s)) in alphas(&dashed).zip(alphas(&solid)).enumerate() {
            assert!(d <= s.saturating_add(1), "{align}: pixel {i} {d} > {s}");
        }
        let sum = |data: &[u8]| alphas(data).map(f64::from).sum::<f64>();
        let share = sum(&dashed) / sum(&solid);
        assert!((share - 0.6).abs() < 0.1, "{align}: coverage {share}");
    }
}

/// `dashed` equals `solid` (straight RGBA8 on a 56-px-wide canvas) outside `skip(x, y)`.
fn same_ink_outside(dashed: &[u8], solid: &[u8], skip: impl Fn(usize, usize) -> bool) {
    for (i, (d, s)) in alphas(dashed).zip(alphas(solid)).enumerate() {
        let (x, y) = (i % 56, i / 56);
        assert!(
            skip(x, y) || d.abs_diff(s) <= 1,
            "pixel ({x}, {y}): dashed {d}, solid {s}"
        );
    }
}

#[test]
fn a_corner_radius_below_half_the_width_keeps_the_solid_outline() {
    // Centreline (12,12)-(44,34), perimeter 108: [60, 1] leaves one gap on the bottom edge
    // (x 37..38) and covers every sharp inner corner.
    let b = [8.0, 8.0, 40.0, 30.0];
    let solid = draw(
        b,
        stroke(json!([8, 8, 8, 8]), "inside", None),
        2.0,
        56.0,
        46.0,
    )
    .0;
    let dashed = draw(
        b,
        stroke(json!([8, 8, 8, 8]), "inside", Some([60.0, 1.0])),
        2.0,
        56.0,
        46.0,
    )
    .0;
    same_ink_outside(&dashed, &solid, |x, y| (35..=40).contains(&x) && y >= 28);
    assert_eq!(px(&dashed, 56, 37, 34)[3], 0, "the gap");
}

#[test]
fn a_pattern_finer_than_two_device_pixels_draws_a_lighter_solid_ring() {
    let b = [4.0, 4.0, 30.0, 20.0];
    let solid = draw(
        b,
        stroke(json!([2, 2, 2, 2]), "inside", None),
        0.0,
        38.0,
        28.0,
    )
    .0;
    let fine = draw(
        b,
        stroke(json!([2, 2, 2, 2]), "inside", Some([0.5, 0.5])),
        0.0,
        38.0,
        28.0,
    )
    .0;
    for (i, (f, s)) in alphas(&fine).zip(alphas(&solid)).enumerate() {
        let expected = f64::from(s) * 0.5;
        assert!(
            (f64::from(f) - expected).abs() <= 1.0,
            "pixel {i}: {f} vs {expected}"
        );
    }
    assert!(px(&fine, 38, 10, 4)[3] > 100, "the ring is drawn");
}

#[test]
fn per_side_widths_with_a_dash_draw_the_solid_border() {
    // The validators reject this; a raw scene still draws, as the solid stroke.
    let b = [4.0, 4.0, 30.0, 20.0];
    let solid = draw(
        b,
        stroke(json!([2, 4, 2, 4]), "inside", None),
        3.0,
        38.0,
        28.0,
    )
    .0;
    let dashed = draw(
        b,
        stroke(json!([2, 4, 2, 4]), "inside", Some([6.0, 4.0])),
        3.0,
        38.0,
        28.0,
    )
    .0;
    assert_eq!(dashed, solid);
}

#[test]
fn a_centreline_radius_of_half_the_width_stays_round_inside_the_solid_outline() {
    // Inside, w = 8, outer radius 9: centreline radius 5 >= 4 keeps the corners round; the
    // overshoot's inverted inner offset falls outside the ring and is clipped away. The
    // centreline perimeter is about 99: [60, 1] leaves one gap on the bottom edge (x 27..29).
    let b = [8.0, 8.0, 40.0, 30.0];
    let solid = draw(
        b,
        stroke(json!([8, 8, 8, 8]), "inside", None),
        9.0,
        56.0,
        46.0,
    )
    .0;
    let dashed = draw(
        b,
        stroke(json!([8, 8, 8, 8]), "inside", Some([60.0, 1.0])),
        9.0,
        56.0,
        46.0,
    )
    .0;
    same_ink_outside(&dashed, &solid, |x, y| (24..=29).contains(&x) && y >= 28);
    let gap = (24..=29).map(|x| px(&dashed, 56, x, 34)[3]).min();
    assert!(gap < Some(128), "the gap: {gap:?}");
    // One dash longer than the loop draws the solid ring.
    let whole = draw(
        b,
        stroke(json!([8, 8, 8, 8]), "inside", Some([1000.0, 1.0])),
        9.0,
        56.0,
        46.0,
    )
    .0;
    same_ink_outside(&whole, &solid, |_, _| false);
}

/// Alpha of `nodes` drawn with the camera scaled by `scale`, on the viewport times `scale`.
fn scaled_alphas(s: &crate::PaintScene, scale: f64, w: u16, h: u16) -> Vec<u8> {
    let mut ctx = RenderContext::new(w, h);
    encode(
        &mut ctx,
        s,
        &mut Resources::new(),
        Affine::scale(scale),
        EncodeOptions::default(),
    );
    ctx.flush();
    let mut pixmap = Pixmap::new(w, h);
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    alphas(&pixmap.take_rgba8(ImageAlphaType::Alpha)).collect()
}

#[test]
fn dash_placement_and_corners_do_not_depend_on_the_device_scale() {
    // Inside, w = 2, radius 4: centreline radius 3. The 2-device-px overshoot is 4 px wide at
    // 0.5x; it must not turn the corners sharp there and shift the dashes after them.
    let s = scene(
        vec![node(
            "box",
            None,
            "frame",
            [4.0, 4.0, 54.0, 34.0],
            json!({"stroke": stroke(json!([2, 2, 2, 2]), "inside", Some([8.0, 4.0])), "radius": 4}),
        )],
        64.0,
        44.0,
    );
    let full = scaled_alphas(&s, 1.0, 64, 44);
    let half = scaled_alphas(&s, 0.5, 32, 22);
    let mut worst = 0.0f64;
    for y in 0..22 {
        for x in 0..32 {
            let at = |dx: usize, dy: usize| f64::from(full[(2 * y + dy) * 64 + 2 * x + dx]);
            let mean = (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4.0;
            worst = worst.max((mean - f64::from(half[y * 32 + x])).abs());
        }
    }
    assert!(worst < 48.0, "0.5x differs from 1x downsampled by {worst}");
}

#[test]
fn a_ring_without_a_hole_draws_the_solid_square() {
    // 6x6 box, inside width 4: the centreline is non-empty but the ring has no hole.
    let b = [4.0, 4.0, 6.0, 6.0];
    let solid = draw(
        b,
        stroke(json!([4, 4, 4, 4]), "inside", None),
        0.0,
        14.0,
        14.0,
    )
    .0;
    let dashed = draw(
        b,
        stroke(json!([4, 4, 4, 4]), "inside", Some([4.0, 2.0])),
        0.0,
        14.0,
        14.0,
    )
    .0;
    assert_eq!(dashed, solid);
}

/// Boxes of 60×40 with `strokes`, each somewhere else.
fn boxes(count: usize, stroke: impl Fn(usize) -> Value) -> crate::PaintScene {
    let nodes = (0..count).map(|i| {
        let at = [(i % 20) as f32 * 70.0, (i / 20) as f32 * 50.0, 60.0, 40.0];
        let look = json!({"stroke": stroke(i), "radius": 8, "cornerSmoothing": 0.6});
        node(&format!("b{i}"), None, "rectangle", at, look)
    });
    scene(nodes.collect(), 1400.0, 500.0)
}

fn dotted(on: f64) -> Value {
    let mut s = stroke(json!([2, 2, 2, 2]), "inside", None);
    s["dash"] = json!([on, 4]);
    s["cap"] = json!("round");
    s
}

fn drawn(s: &crate::PaintScene, prepared: &crate::Prepared, scale: f64) {
    let mut ctx = RenderContext::new(8, 8);
    let options = EncodeOptions::default();
    let camera = Affine::scale(scale);
    crate::encode_prepared(
        &mut ctx,
        s,
        prepared,
        &mut Resources::new(),
        camera,
        options,
    );
}

#[test]
fn equal_rings_share_their_dashes_and_keep_them() {
    let one = boxes(1, |_| dotted(0.01));
    let all = boxes(200, |_| dotted(0.01));
    let (first, prepared) = (crate::Prepared::new(&one), crate::Prepared::new(&all));
    let before = [&first, &prepared].map(|p| p.rings.heap_bytes());
    drawn(&one, &first, 1.0);
    drawn(&all, &prepared, 1.0);
    let grown = |p: &crate::Prepared, before: usize| p.rings.heap_bytes() - before;
    let lines = grown(&first, before[0]);
    assert!(lines > 10_000, "{lines}");
    assert_eq!(grown(&prepared, before[1]), lines);
    // A second frame takes nothing, another size takes lines of its own, and no more than two stay.
    drawn(&all, &prepared, 1.0);
    assert_eq!(grown(&prepared, before[1]), lines);
    for power in (-1..12).rev() {
        drawn(&all, &prepared, 1.3_f64.powi(power));
    }
    let two = grown(&prepared, before[1]);
    assert!(
        (3 * lines / 2..5 * lines / 2).contains(&two),
        "{two} {lines}"
    );
    // Other lengths are other dashes.
    let other = boxes(200, |i| dotted(0.01 + i as f64 / 1e4));
    let prepared = crate::Prepared::new(&other);
    let before = prepared.rings.heap_bytes();
    drawn(&other, &prepared, 1.0);
    assert!(grown(&prepared, before) > 100 * lines);
}

/// What the dashes of a wide box cover, in px².
fn ink_of(dash: [f64; 2], cap: &str, width: f64, scale: f64) -> f64 {
    let mut s = stroke(json!([width, width, width, width]), "inside", None);
    s["dash"] = json!(dash);
    s["cap"] = json!(cap);
    let all = scene(
        vec![node(
            "a",
            None,
            "frame",
            [8.0, 8.0, 184.0, 104.0],
            json!({"stroke": s}),
        )],
        200.0,
        120.0,
    );
    let (w, h) = ((200.0 * scale) as u16, (120.0 * scale) as u16);
    let sum: f64 = scaled_alphas(&all, scale, w, h)
        .into_iter()
        .map(f64::from)
        .sum();
    sum / 255.0 / (scale * scale)
}

#[test]
fn dots_are_as_large_as_circles_and_thin_dashes_stay() {
    // With the edges of the ring between two px: a dot that touches one within a px loses a little there.
    for scale in [1.0, 2.0, 3.0] {
        for width in [2.0_f64, 4.0, 8.0] {
            // As many as periods on the centreline.
            let count = |period: f64| (2.0 * (184.0 + 104.0 - 2.0 * width) / period).ceil();
            let dots = ink_of([0.01, 12.0], "round", width, scale);
            let circles = count(12.01) * std::f64::consts::FRAC_PI_4 * width * width;
            assert!(
                (dots / circles - 1.0).abs() < 0.04,
                "{scale} {width}: {dots} {circles}"
            );
            let thin = ink_of([0.1, 11.9], "butt", width, scale);
            let expected = count(12.0) * 0.1 * width;
            assert!(
                (thin / expected - 1.0).abs() < 0.3,
                "{scale} {width}: {thin} {expected}"
            );
        }
    }
}
