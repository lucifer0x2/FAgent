//! Vello's fork draws the straight part of a box, and a blur over a rectangle, without strips.
//! `vello_gpu`'s own tests compare what they cover; here are the pixels, with every kind of paint
//! and in every kind of place.
use super::{
    tests::{difference, gpu, rendered, Depth},
    Gpu,
};
use fagent_paint_vello::vello_common::{
    filter_effects::{EdgeMode, Filter, FilterPrimitive},
    kurbo::{Affine, BezPath, PathEl, Rect, Shape, Vec2},
    paint::PaintType,
    peniko::{BlendMode, Color, Gradient, Mix},
};
use vello_gpu::Scene;

const SIZE: (u16, u16) = (700, 500);

/// The generator of `java.util.SplittableRandom`.
struct Random(u64);

impl Random {
    fn between(&mut self, start: f64, end: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        start + (end - start) * (z >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Over the view and its edges.
    fn rect(&mut self) -> Rect {
        let most = [6.0, 90.0, 600.0][self.between(0.0, 3.0) as usize];
        let at = (self.between(-150.0, 650.0), self.between(-150.0, 450.0));
        let rect = Rect::from_origin_size(at, (self.between(1.5, most), self.between(1.5, most)));
        if self.between(0.0, 1.0) < 0.3 {
            rect.expand()
        } else {
            rect
        }
    }

    fn color(&mut self, alpha: u8) -> Color {
        let [r, g, b] = [(); 3].map(|()| self.between(0.0, 256.0) as u8);
        Color::from_rgba8(r, g, b, alpha)
    }
}

/// A box with one radius for all corners or one for each, as the encoder makes it.
fn rounded(random: &mut Random) -> BezPath {
    let rect = random.rect();
    let most = rect.width().min(rect.height()) / 2.0;
    let radius = random.between(0.0, most.min(40.0));
    let even = random.between(0.0, 1.0) < 0.5;
    let radii = [(); 4].map(|()| match even {
        true => radius,
        false => random.between(0.0, most.min(40.0)),
    });
    with_radii(rect, radii)
}

/// `rect` with the radii of its corners clockwise from the upper left.
fn with_radii(rect: Rect, [a, b, c, d]: [f64; 4]) -> BezPath {
    let Rect { x0, y0, x1, y1 } = rect;
    // The part of the radius that a corner's controls are from the corner.
    let k = 1.0 - 0.552_284_8;
    let mut path = BezPath::new();
    path.move_to((x0 + a, y0));
    path.line_to((x1 - b, y0));
    path.curve_to((x1 - b * k, y0), (x1, y0 + b * k), (x1, y0 + b));
    path.line_to((x1, y1 - c));
    path.curve_to((x1, y1 - c * k), (x1 - c * k, y1), (x1 - c, y1));
    path.line_to((x0 + d, y1));
    path.curve_to((x0 + d * k, y1), (x0, y1 - d * k), (x0, y1 - d));
    path.line_to((x0, y0 + a));
    path.curve_to((x0, y0 + a * k), (x0 + a * k, y0), (x0 + a, y0));
    path.close_path();
    path
}

/// The same shape with one more point in its first line, so that it is a path like any other.
fn whole(path: &BezPath) -> BezPath {
    let mut elements = path.elements().to_vec();
    let (PathEl::MoveTo(from), PathEl::LineTo(to)) = (elements[0], elements[1]) else {
        panic!("it starts with a line");
    };
    elements.insert(1, PathEl::LineTo(from.midpoint(to)));
    BezPath::from_vec(elements)
}

/// Where boxes are drawn, and whether they still are as rectangles there.
const PLACES: [(&str, bool); 9] = [
    ("plain", true),
    ("scaled", true),
    ("turned", false),
    ("skewed", false),
    ("in a rectangular clip", true),
    ("in a round clip", false),
    ("in half transparent layers", true),
    ("in blurred layers", true),
    ("multiplied", true),
];

/// Draws 40 shapes in the given place by `draw`, over each other.
fn record(place: &str, mut draw: impl FnMut(&mut Scene, &mut Random)) -> Scene {
    let mut random = Random(7);
    let mut scene = Scene::new(SIZE.0, SIZE.1);
    scene.set_paint(Color::from_rgb8(238, 240, 244));
    scene.fill_rect(&Rect::new(0.0, 0.0, 700.0, 500.0));
    let about = Rect::new(0.0, 0.0, 700.0, 500.0).center();
    match place {
        "scaled" => scene.set_transform(Affine::new([0.731, 0.0, 0.0, 1.213, 31.7, -40.3])),
        "turned" => scene.set_transform(Affine::rotate_about(0.4, about)),
        "skewed" => scene.set_transform(Affine::skew(0.2, 0.0)),
        "in a rectangular clip" => scene.push_clip_rect(&Rect::new(40.0, 33.0, 611.0, 402.0)),
        "in a round clip" => {
            scene.push_clip_path(
                &Rect::new(40.3, 33.0, 611.0, 402.0)
                    .to_ellipse()
                    .to_path(0.1),
            );
        }
        "multiplied" => scene.set_blend_mode(BlendMode::from(Mix::Multiply)),
        _ => {}
    }
    for _ in 0..40 {
        match place {
            "in half transparent layers" => scene.push_opacity_layer(0.6),
            "in blurred layers" => {
                let blur = FilterPrimitive::gaussian_blur(2.0, EdgeMode::None);
                scene.push_filter_layer(Filter::from_primitive(blur));
            }
            _ => {}
        }
        draw(&mut scene, &mut random);
        if place.ends_with("layers") {
            scene.pop_layer();
        }
    }
    if place.ends_with("clip") {
        scene.pop_clip();
    }
    scene
}

/// Compares the pixels of two scenes, and returns how many strips they have.
fn compare(gpu: &Gpu, about: &str, [parts, whole]: [Scene; 2], limit: (usize, u8)) -> [usize; 2] {
    let [now, before] = [&parts, &whole].map(|scene| rendered(gpu, scene, Depth::Stored).0);
    let (count, most) = difference(&now, &before);
    let strips = [&parts, &whole].map(|scene| scene.recorded().1.len());
    println!("{about}: {strips:?} strips, {count} pixels differ, by {most} of 255 at most");
    assert!(
        count <= limit.0 && most <= limit.1,
        "{about}: {count}, {most}"
    );
    let mut colors = before.chunks(4);
    let first = colors.next();
    assert!(
        colors.any(|pixel| Some(pixel) != first),
        "{about} is not empty"
    );
    strips
}

#[test]
fn a_box_in_parts_looks_as_the_whole() {
    let Some(gpu) = gpu() else { return };
    for (place, splits) in PLACES {
        for paint in ["opaque", "translucent", "linear", "radial"] {
            let scenes = [false, true].map(|as_path| {
                record(place, |scene, random| {
                    let path = rounded(random);
                    let stops = [random.color(255), random.color(90), random.color(255)];
                    let (from, to) = (random.rect().origin(), random.rect().origin());
                    scene.set_paint(match paint {
                        "opaque" => PaintType::Solid(stops[0]),
                        "translucent" => stops[1].into(),
                        "linear" => Gradient::new_linear(from, to)
                            .with_stops(stops.as_slice())
                            .into(),
                        _ => Gradient::new_radial(from, 300.0)
                            .with_stops(stops.as_slice())
                            .into(),
                    });
                    scene.fill_path(&if as_path { whole(&path) } else { path });
                })
            });
            // Where a gradient is looked up differs in the last bits, as the parts are larger.
            let limit = match paint {
                "opaque" | "translucent" => (0, 0),
                _ => (100, 1),
            };
            let [parts, before] = compare(&gpu, &format!("{paint}, {place}"), scenes, limit);
            assert!(!splits || parts * 2 < before, "{parts} strips of {before}");
            assert!(splits || parts == before);
        }
    }
}

/// Half a pixel is also what sides on odd px have at 50 %.
#[test]
fn boxes_that_share_an_edge_at_half_pixels_look_as_the_whole() {
    let Some(gpu) = gpu() else { return };
    for (about, scale, alpha) in [("opaque", 1.0, 255), ("translucent", 0.5, 120)] {
        let scenes = [false, true].map(|as_path| {
            let mut random = Random(3);
            let mut scene = Scene::new(SIZE.0, SIZE.1);
            scene.set_paint(Color::from_rgb8(238, 240, 244));
            scene.fill_rect(&Rect::new(0.0, 0.0, 700.0, 500.0));
            scene.set_transform(Affine::scale(scale));
            for index in 0..24 {
                let at = (f64::from(index % 6) * 108.0, f64::from(index / 6) * 119.0);
                let rect = Rect::from_origin_size(at, (108.0, 119.0)) + Vec2::new(20.5, 7.5);
                let rect = rect.scale_from_origin(1.0 / scale);
                let path = with_radii(rect, [9.0; 4]);
                scene.set_paint(random.color(alpha));
                scene.fill_path(&if as_path { whole(&path) } else { path });
            }
            scene
        });
        let about = format!("{about}, side by side");
        let [parts, before] = compare(&gpu, &about, scenes, (0, 0));
        assert!(parts * 2 < before, "{parts} strips of {before}");
    }
}

#[test]
fn a_blur_over_a_rectangle_looks_as_over_its_path() {
    let Some(gpu) = gpu() else { return };
    for (place, bare) in PLACES {
        for invert in [false, true] {
            let scenes = [false, true].map(|as_path| {
                record(place, |scene, random| {
                    let source = random.rect();
                    let (radius, blur) = (random.between(0.0, 20.0), random.between(0.5, 30.0));
                    let reach = if invert { 0.0 } else { 3.0 * blur + 1.0 };
                    let area = source.inflate(reach, reach).to_path(0.1);
                    scene.set_paint(random.color(150));
                    let area = if as_path { whole(&area) } else { area };
                    let source = if invert {
                        source + Vec2::new(3.0, 5.0)
                    } else {
                        source
                    };
                    let (radius, blur) = (radius as f32, blur as f32);
                    scene.fill_blurred_rounded_rect_in(&area, &source, radius, blur, invert);
                })
            });
            let about = format!("blur, inverted: {invert}, {place}");
            let [now, before] = compare(&gpu, &about, scenes, (100, 1));
            assert_eq!(now == 0, bare, "{about}: {now} strips of {before}");
        }
    }
}
