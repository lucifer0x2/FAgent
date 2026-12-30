//! Shapes with a nearly straight curve are drawn (upstream linebender/vello#2104).
use vello_common::kurbo::{Affine, BezPath, ParamCurve as _, PathSeg};
use vello_common::peniko::Color;

/// Each was lost as a whole by the flattening of `vello_common` 0.4.0.
const SHAPES: [&str; 3] = [
    "M100,100 C93,130 89,140 82,170 Z",
    "M9.5,6.5 C9,10 11.5,14 11,17.5 L19.5,8.5 Z",
    "M30,10 C23,40 19,50 12,80 L85,80 L85,10 Z",
];

fn drawn(path: &BezPath) -> Vec<u8> {
    use vello_cpu::{Pixmap, RenderContext, Resources};
    let mut context = RenderContext::new(200, 200);
    context.set_transform(Affine::IDENTITY);
    context.set_paint(Color::BLACK);
    context.fill_path(path);
    context.flush();
    let mut pixels = Pixmap::new(200, 200);
    context.render(&mut pixels, &mut Resources::new());
    pixels.data().iter().map(|p| p.a).collect()
}

/// The same shape with 64 lines for every curve.
fn as_lines(path: &BezPath) -> BezPath {
    let mut lines = BezPath::new();
    for (index, segment) in path.segments().enumerate() {
        if index == 0 {
            lines.move_to(segment.start());
        }
        let steps = if matches!(segment, PathSeg::Line(_)) {
            1
        } else {
            64
        };
        for step in 1..=steps {
            lines.line_to(segment.eval(f64::from(step) / f64::from(steps)));
        }
    }
    lines.close_path();
    lines
}

fn path(shape: &str) -> BezPath {
    BezPath::from_svg(shape).unwrap()
}

#[test]
fn nearly_straight_curves_are_exported() {
    let missing = SHAPES.map(|shape| drawn(&path(shape)).iter().all(|a| *a == 0));
    assert_eq!(missing, [false; 3]);
    for shape in SHAPES {
        let (curve, lines) = (drawn(&path(shape)), drawn(&as_lines(&path(shape))));
        assert!(lines.iter().any(|a| *a > 0), "{shape}");
        let off = curve.iter().zip(&lines).map(|(a, b)| a.abs_diff(*b)).max();
        // Lines may be nearly half a pixel off a curve, as for any other shape.
        assert!(off.unwrap() <= 128, "{shape}: off by {off:?}");
    }
}

#[cfg(feature = "gpu")]
#[test]
fn nearly_straight_curves_are_on_the_board() {
    let missing = SHAPES.map(|shape| {
        let mut scene = vello_gpu::Scene::new(200, 200);
        scene.set_paint(Color::BLACK);
        scene.fill_path(&path(shape));
        scene.recorded().1.is_empty()
    });
    assert_eq!(missing, [false; 3]);
}
