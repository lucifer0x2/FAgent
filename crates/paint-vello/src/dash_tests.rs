//! Dashed strokes drawn by `vello_cpu`, checked pixel by pixel against the solid ring.
use crate::tests::{node, px, render, scene};
use crate::EncodeOptions;
use serde_json::{json, Value};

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

#[test]
fn a_corner_radius_below_half_the_width_keeps_the_solid_outline() {
    // One dash longer than the perimeter covers the whole ring, sharp inner corners included.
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
        stroke(json!([8, 8, 8, 8]), "inside", Some([1000.0, 1.0])),
        2.0,
        56.0,
        46.0,
    )
    .0;
    for (i, (d, s)) in alphas(&dashed).zip(alphas(&solid)).enumerate() {
        assert!(d.abs_diff(s) <= 1, "pixel {i}: dashed {d}, solid {s}");
    }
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
