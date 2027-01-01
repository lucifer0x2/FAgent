//! Lines in place of curves: which are kept, and shapes that Vello lost when it got the curves.
use super::*;
use crate::lod_tests::Rng;
use crate::tests::{px, render, scene};
use crate::vector::tests::vector;
use crate::{EncodeOptions, Prepared};
use fagent_vector::{scan, StrokeStyle, ViewBox};
use serde_json::json;
use vello_common::kurbo::{Affine, Cap, Join, Shape};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

fn drawn(d: &str) -> Drawn {
    let path = scan(d).unwrap().outline;
    Drawn::new(Outline::fill(&path, false), 24.0, Kept::default())
}

/// `path` as very fine lines, by code that is not ours.
fn exact(path: &BezPath) -> BezPath {
    let mut lines = BezPath::new();
    vello_common::kurbo::flatten(path, 1e-3, |element| lines.push(element));
    lines
}

/// What `path` covers of 200×200 px, in px, drawn by Vello as it is.
fn covered(path: &BezPath, scale: f64) -> f64 {
    let mut context = RenderContext::new(200, 200);
    context.set_transform(Affine::scale(scale));
    context.set_paint(vello_common::peniko::Color::BLACK);
    context.fill_path(path);
    context.flush();
    let mut pixmap = Pixmap::new(200, 200);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    let data = pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied);
    data.chunks(4).map(|p| f64::from(p[3]) / 255.0).sum()
}

#[test]
fn lines_change_with_a_step_of_the_scale_and_two_steps_are_kept() {
    let circle = drawn("M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20");
    let one = circle.lines(1.0);
    let is_line = |el: &PathEl| !matches!(el, PathEl::QuadTo(..) | PathEl::CurveTo(..));
    assert!(one.path().elements().iter().all(is_line));
    assert!(Arc::ptr_eq(&one, &circle.lines(0.9)), "the same step");
    let two = circle.lines(2.0);
    assert!(two.len() > one.len(), "{} {}", two.len(), one.len());
    // Both stay while a board is drawn at one scale and something else at another.
    for _ in 0..3 {
        assert!(Arc::ptr_eq(&one, &circle.lines(1.0)));
        assert!(Arc::ptr_eq(&two, &circle.lines(2.0)));
    }
    let kept = |drawn: &Drawn| drawn.lines.kept.load(Ordering::Relaxed);
    assert_eq!(kept(&circle), one.len() + two.len());
    // A zoom through many steps leaves the last two.
    for step in 0..40 {
        circle.lines(2.0_f64.powf(f64::from(step) / 4.0));
    }
    assert_eq!(circle.lines.steps.lock().unwrap().lines.len(), STEPS);
    let last: usize = [9.5_f64, 9.75].map(|power| circle.lines(2.0_f64.powf(power)).len())[1];
    assert!(kept(&circle) >= last && kept(&circle) < 3 * last);
    // Nothing gets coarser than what is right for 16 px.
    assert!(Arc::ptr_eq(&circle.lines(0.6), &circle.lines(0.01)));
    for odd in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(circle.lines(odd).len() > 2);
    }
}

#[test]
fn each_size_of_an_icon_adds_two_steps_and_no_zoom_does() {
    let circle = drawn("M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20");
    // 1 and 0.9 are the same step.
    for size in [1.0, 1.4, 2.0, 1.0, 0.9] {
        circle.add_size(size);
    }
    for step in 0..40 {
        circle.lines(2.0_f64.powf(f64::from(step) / 4.0));
    }
    let steps = circle.lines.steps.lock().unwrap();
    assert_eq!(steps.lines.len(), 3 * STEPS);
    let all: usize = steps.lines.iter().map(|(_, lines)| lines.len()).sum();
    assert_eq!(circle.lines.kept.load(Ordering::Relaxed), all);
}

/// What one outline kept makes room for what it needs now.
#[test]
fn a_full_scene_gives_up_old_lines_first() {
    let circle = drawn("M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20");
    for size in [1.0, 1.4, 2.0] {
        circle.add_size(size);
    }
    let (old, other) = (circle.lines(4.0), circle.lines(4.8));
    // As if the rest of the scene had taken all there is.
    circle.lines.kept.store(MOST_KEPT, Ordering::Relaxed);
    let new = circle.lines(1.0);
    assert!(new.len() < old.len());
    assert!(Arc::ptr_eq(&new, &circle.lines(1.0)));
    assert!(Arc::ptr_eq(&other, &circle.lines(4.8)));
    assert!(circle.lines.kept.load(Ordering::Relaxed) <= MOST_KEPT);
}

/// 700 curves of 90,000 units each, at scales that make them larger than any screen.
#[test]
fn a_scene_keeps_no_more_lines_than_it_may() {
    let d = format!("M0 0{}", "c90000 0 0 90000 9 9".repeat(700));
    let path = scan(&d).unwrap();
    let kept = Kept::default();
    let huge: Vec<Drawn> = (0..4)
        .map(|_| Drawn::new(Outline::fill(&path.outline, false), 24.0, kept.clone()))
        .collect();
    for scale in [1.0, 10.0, 100.0] {
        for drawn in &huge {
            let lines = drawn.lines(scale);
            assert!(lines.len() <= 1024 * 700 + 2, "{}", lines.len());
            assert!(kept.load(Ordering::Relaxed) <= MOST_KEPT);
        }
    }
    // Four at a time would be more than that.
    assert!(4 * huge[0].lines(100.0).len() > MOST_KEPT);
}

/// A cubic that is almost straight made Vello 0.4 lose the whole shape (linebender/vello#2104, fixed
/// in our copy of `vello_common`). Lines have nothing to lose.
#[test]
fn shapes_with_an_almost_straight_cubic_are_drawn() {
    for d in [
        "M100,100 C93,130 89,140 82,170 Z",
        "M9.5,6.5 C9,10 11.5,14 11,17.5 L19.5,8.5 Z",
    ] {
        let path = scan(d).unwrap().outline;
        let area = covered(&exact(&path), 1.0);
        // The first is thinner than how closely Vello follows a curve, so not all of it is there.
        assert!(covered(&path, 1.0) > area / 4.0, "{d}: Vello loses it");
        let lines = covered(drawn(d).lines(1.0).path(), 1.0);
        // In px along the edge of the shape.
        let off = (lines - area).abs() / path.perimeter(1e-3);
        assert!(off < 0.02, "{d}: {lines} {area}");
        // As a node, and what its stroke covers.
        let ink = json!({"color": "#000000", "width": 2});
        for paint in [
            json!({"fill": "#000000"}),
            json!({"fill": "none", "stroke": ink}),
        ] {
            let mut own = json!({"viewBox": [0, 0, 200, 200], "parts": [{"d": d}]});
            let fields = own.as_object_mut().unwrap();
            fields.extend(paint.as_object().unwrap().clone());
            let node = vector("v", [0.0, 0.0, 200.0, 200.0], own);
            let (data, w, _) = render(&scene(vec![node], 200.0, 200.0), EncodeOptions::default());
            let all: usize = (0..200 * 200)
                .filter(|i| px(&data, w, i % 200, i / 200)[3] > 0)
                .count();
            assert!(all > 20, "{d} {paint}: {all}");
        }
    }
}

/// Triangles with one side bent a little, filled and stroked, against their area.
/// `ROUNDS=200000` tries more of them than the test does by itself.
#[test]
fn random_shapes_with_a_gentle_curve_are_never_lost() {
    let rounds = std::env::var("ROUNDS").map_or(500, |rounds| rounds.parse().unwrap());
    let mut rng = Rng::new(2104);
    let (mut lost, mut worst) = (0, 0.0_f64);
    for round in 0..rounds {
        let mut at = |low: f64, high: f64| rng.range(low, high);
        let [a, b, c] = [(); 3].map(|()| [at(4.0, 28.0), at(4.0, 28.0)]);
        let bend = [0.0, 1e-6, 1e-3, 0.05, 0.4][round % 5];
        let on = |t: f64, off: f64| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            [a[0] + t * dx - off * dy, a[1] + t * dy + off * dx]
        };
        let (t, u) = (at(0.1, 0.5), at(0.5, 0.9));
        let (mut p, mut q) = (on(t, at(-bend, bend)), on(u, at(-bend, bend)));
        let (mut a, mut b) = (a, b);
        if round % 2 == 1 {
            // As drawn by hand on a grid, and the same from both ends: that is what Vello lost.
            let grid = |v: [f64; 2]| v.map(|v| (v * 2.0).round() / 2.0);
            (a, b, p) = (grid(a), grid(b), grid(p));
            q = [a[0] + b[0] - p[0], a[1] + b[1] - p[1]];
        }
        let mut path = BezPath::new();
        path.move_to((a[0], a[1]));
        path.curve_to((p[0], p[1]), (q[0], q[1]), (b[0], b[1]));
        path.line_to((c[0], c[1]));
        path.close_path();
        let scale = [1.0, 2.0, 0.7][round % 3];
        let area = covered(&exact(&path), scale);
        if area < 4.0 {
            continue;
        }
        let vello = covered(&path, scale);
        lost += usize::from(vello == 0.0);
        let fill = Drawn::new(Outline::fill(&path, false), 24.0, Kept::default());
        let own = covered(fill.lines(scale).path(), scale);
        // In px along the edge of the shape.
        let off = (own - area).abs() / (path.perimeter(1e-3) * scale);
        worst = worst.max(off);
        assert!(off < 0.05, "{round}: {own} {area} {path:?}");
        let style = StrokeStyle {
            width: 1.0,
            cap: Cap::Round,
            join: Join::Round,
            miter_limit: 4.0,
            dash: None,
        };
        let stroke = Outline::stroke(&path, &style, &ViewBox::DEFAULT, &mut 0);
        let fine = covered(&exact(&stroke.path), scale);
        let own = covered(
            Drawn::new(stroke, 24.0, Kept::default())
                .lines(scale)
                .path(),
            scale,
        );
        let off = (own - fine).abs() / (2.0 * path.perimeter(1e-3) * scale);
        assert!(own > 1.0 && off < 0.05, "{round}: {own} {fine} {path:?}");
    }
    println!("{rounds} shapes; lines are off by {worst:.4} px at most");
    assert_eq!(lost, 0, "of {rounds} shapes are lost by Vello");
}

#[test]
fn the_lines_are_counted_with_the_rest_of_the_scene() {
    let circle =
        json!({"fill": "#000000", "parts": [{"d": "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20"}]});
    let own = scene(
        vec![vector("v", [0.0, 0.0, 24.0, 24.0], circle)],
        24.0,
        24.0,
    );
    let prepared = Prepared::new(&own);
    let before = prepared.heap_bytes();
    let drawn = &prepared.vectors.get(0).unwrap().ink;
    assert!(drawn.width() > 19.9);
    let mut context = RenderContext::new(24, 24);
    let mut resources = crate::Resources::new();
    let options = EncodeOptions::default();
    let camera = Affine::IDENTITY;
    crate::encode_prepared(
        &mut context,
        &own,
        &prepared,
        &mut resources,
        camera,
        options,
    );
    assert!(prepared.heap_bytes() > before);
}
