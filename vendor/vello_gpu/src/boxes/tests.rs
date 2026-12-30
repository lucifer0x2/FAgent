//! What is recorded of a box has to cover its pixels as the strips of its whole path do.

extern crate std;

use super::{RoundedBox, as_rect};
use crate::Scene;
use crate::rect::split_rect;
use crate::scene::RecordedDraw;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use vello_common::geometry::RectU16;
use vello_common::kurbo::{Affine, BezPath, Point, Rect, Shape};
use vello_common::peniko::Color;
use vello_common::strip::visit_strip_fill_segments;
use vello_common::tile::Tile;

const WIDTH: u16 = 160;
const HEIGHT: u16 = 120;
/// The part of the radius that a corner's controls are from its ends.
const K: f64 = 0.552_284_8;

/// The box as `crates/paint-vello` draws it, with the radii of its corners clockwise from the
/// upper left. `whole` has one more point in its upper edge, which changes nothing but that it is
/// not taken for a box.
pub(crate) fn rounded(rect: Rect, radii: [(f64, f64); 4], whole: bool) -> BezPath {
    let [a, b, c, d] = radii;
    let Rect { x0, y0, x1, y1 } = rect;
    let k = 1.0 - K;
    let mut path = BezPath::new();
    path.move_to((x0 + a.0, y0));
    if whole {
        path.line_to(((x0 + a.0 + x1 - b.0) / 2.0, y0));
    }
    path.line_to((x1 - b.0, y0));
    path.curve_to((x1 - b.0 * k, y0), (x1, y0 + b.1 * k), (x1, y0 + b.1));
    path.line_to((x1, y1 - c.1));
    path.curve_to((x1, y1 - c.1 * k), (x1 - c.0 * k, y1), (x1 - c.0, y1));
    path.line_to((x0 + d.0, y1));
    path.curve_to((x0 + d.0 * k, y1), (x0, y1 - d.1 * k), (x0, y1 - d.1));
    path.line_to((x0, y0 + a.1));
    path.curve_to((x0, y0 + a.1 * k), (x0 + a.0 * k, y0), (x0 + a.0, y0));
    path.close_path();
    path
}

fn scene() -> Scene {
    let mut scene = Scene::new(WIDTH, HEIGHT);
    scene.set_paint(Color::BLACK);
    scene
}

/// The coverage of every pixel as the shaders find it. Panics if two draws cover the same one.
fn coverage(scene: &Scene) -> Vec<u8> {
    let storage = scene.strip_storage.borrow();
    let mut pixels = vec![0; usize::from(WIDTH) * usize::from(HEIGHT)];
    let mut cover = |x: u16, y: u16, alpha: u8| {
        if x >= WIDTH || y >= HEIGHT || alpha == 0 {
            return;
        }
        let pixel = &mut pixels[usize::from(y) * usize::from(WIDTH) + usize::from(x)];
        assert_eq!(*pixel, 0, "{x}, {y} is covered twice");
        *pixel = alpha;
    };
    let tiles = RectU16::new(
        0,
        0,
        WIDTH.div_ceil(Tile::WIDTH),
        HEIGHT.div_ceil(Tile::HEIGHT),
    );
    for draw in &scene.recorder.draws {
        match draw {
            RecordedDraw::Path(path) => visit_strip_fill_segments(
                &storage.strips[path.strips.clone()],
                tiles,
                &mut cover,
                |cover, part| {
                    let columns = storage.alphas[part.alpha_idx as usize..].chunks(4);
                    for (x, column) in (part.x0()..part.x1()).zip(columns) {
                        for (y, alpha) in (part.y()..).zip(column) {
                            cover(x, y, *alpha);
                        }
                    }
                },
                |cover, part| {
                    for y in part.y()..part.y() + Tile::HEIGHT {
                        (part.x0()..part.x1()).for_each(|x| cover(x, y, 255));
                    }
                },
            ),
            RecordedDraw::Rect(rect) => {
                let split = split_rect(&rect.rect);
                let parts = [
                    Some(split.main),
                    split.top,
                    split.bottom,
                    split.left,
                    split.right,
                ];
                for part in parts.into_iter().flatten() {
                    // `rect_coverage` of the shaders.
                    let [left, top, right, bottom] =
                        part.frac.to_le_bytes().map(|frac| f32::from(frac) / 255.0);
                    let along = |at: u16, size: u16, start: f32, end: f32| {
                        let at = f32::from(at);
                        ((at + 1.0).min(f32::from(size) - end) - at.max(start)).clamp(0.0, 1.0)
                    };
                    for y in 0..part.rect.height() {
                        for x in 0..part.rect.width() {
                            let alpha = along(x, part.rect.width(), left, right)
                                * along(y, part.rect.height(), top, bottom);
                            #[expect(clippy::cast_possible_truncation, reason = "at most 255")]
                            let alpha = (alpha * 255.0).round() as u8;
                            cover(part.rect.x0 + x, part.rect.y0 + y, alpha);
                        }
                    }
                }
            }
        }
    }
    pixels
}

fn rects(scene: &Scene) -> usize {
    let draws = scene.recorder.draws.iter();
    draws
        .filter(|draw| matches!(draw, RecordedDraw::Rect(_)))
        .count()
}

fn strips(scene: &Scene) -> usize {
    scene.strip_storage.borrow().strips.len()
}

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

    fn is(&mut self, part: f64) -> bool {
        self.between(0.0, 1.0) < part
    }

    /// Over the view and its edges, some on whole pixels.
    fn rect(&mut self) -> Rect {
        let most = if self.is(0.3) { 12.0 } else { 220.0 };
        let at = (self.between(-60.0, 150.0), self.between(-60.0, 110.0));
        let size = (self.between(0.1, most), self.between(0.1, most));
        let rect = Rect::from_origin_size(at, size);
        if self.is(0.3) { rect.expand() } else { rect }
    }

    /// One for all corners, one for each, or none.
    fn radii(&mut self, rect: Rect) -> [(f64, f64); 4] {
        let most = (rect.width().min(rect.height()) / 2.0).min(30.0);
        let radius = self.between(0.0, most);
        let round = self.is(0.8);
        let even = self.is(0.5);
        [(); 4].map(|()| match (round, even) {
            (false, _) => (0.0, 0.0),
            (true, true) => (radius, radius),
            (true, false) => (self.between(0.0, most), self.between(0.0, most)),
        })
    }
}

#[test]
fn a_box_covers_what_its_whole_path_does() {
    let mut random = Random(1);
    let (mut split, mut before, mut after) = (0, 0, 0);
    for index in 0..4000 {
        let rect = random.rect();
        let radii = random.radii(rect);
        let transform = if random.is(0.5) {
            let scale = (random.between(0.2, 2.0), random.between(0.2, 2.0));
            let shift = (random.between(-20.0, 20.0), random.between(-20.0, 20.0));
            Affine::translate(shift) * Affine::scale_non_uniform(scale.0, scale.1)
        } else {
            Affine::IDENTITY
        };
        let clip = random.is(0.4).then(|| random.rect());
        let [parts, whole] = [false, true].map(|whole| {
            let mut scene = scene();
            if let Some(clip) = clip {
                scene.push_clip_rect(&clip);
            }
            scene.set_transform(transform);
            scene.fill_path(&rounded(rect, radii, whole));
            scene
        });
        assert_eq!(rects(&whole), 0, "{index}: the other one is compared to it");
        let about = || format!("{index}: {rect:?}, {radii:?}, {transform:?}, {clip:?}");
        assert!(coverage(&parts) == coverage(&whole), "{}", about());
        if rects(&parts) > 0 {
            split += 1;
            before += strips(&whole);
            after += strips(&parts);
            assert!(strips(&parts) < strips(&whole), "{}", about());
            // Cuts have no strips of their own.
            let bytes = [&parts, &whole].map(Scene::coverage_bytes);
            assert!(bytes[0] <= bytes[1], "{}: {bytes:?}", about());
        }
    }
    assert!(split > 1000, "only {split} were split");
    assert!(after * 2 < before, "{before} strips and still {after}");
}

/// Parts of a pixel: every 16th, and all that are halfway between two 255ths, as near as an `f32`
/// above 128 comes to them, with its neighbors.
#[expect(clippy::cast_possible_truncation, reason = "it is what strips do")]
fn parts_of_a_pixel() -> impl Iterator<Item = f64> {
    let halfway = (0..255).flat_map(|step| {
        let at = 128.0 + (f64::from(step) + 0.5) / 255.0;
        let at = at as f32;
        [at.next_down(), at, at.next_up()].map(|at| f64::from(at) - 128.0)
    });
    (0..16).map(|part| f64::from(part) / 16.0).chain(halfway)
}

#[test]
fn sides_cover_what_those_of_strips_do() {
    for part in parts_of_a_pixel() {
        // One that is a single rectangle, and one that has its sides apart from the middle.
        for left in [116.0, 20.0] {
            let rect = Rect::new(left + part, 10.0, 128.0 + part, 90.0);
            let of = |whole| {
                let mut scene = scene();
                scene.fill_path(&rounded(rect, [(5.0, 5.0); 4], whole));
                scene
            };
            let (parts, whole) = (of(false), of(true));
            assert_eq!((rects(&parts), rects(&whole)), (1, 0), "{rect:?}");
            assert!(coverage(&parts) == coverage(&whole), "a box: {rect:?}");

            // Its corners are the only pixels with two edges.
            let area = rect.with_origin((rect.x0, rect.y0 + part));
            let bare = blurred(&area.to_path(0.1), Affine::IDENTITY, false);
            let whole = blurred(&with_a_point_more(area), Affine::IDENTITY, false);
            assert_eq!((rects(&bare), rects(&whole)), (1, 0), "{area:?}");
            let apart = apart(&bare, &whole);
            assert!(apart.len() <= 4, "a blur: {area:?}: {}", apart.len());
        }
    }
}

/// Neither a seam nor more of an overlap than their strips have.
#[test]
fn boxes_side_by_side_share_the_pixels_of_their_edge() {
    for (part, shared) in [(0.0, [0, 255]), (0.25, [64, 191]), (0.5, [128, 128])] {
        let edge = 80.0 + part;
        let [left, right] = [(10.0, edge), (edge, 150.0)].map(|(x0, x1)| {
            let mut scene = scene();
            let rect = Rect::new(x0, 10.0, x1, 110.0);
            scene.fill_path(&rounded(rect, [(5.0, 5.0); 4], false));
            assert_eq!(rects(&scene), 1, "{rect:?}");
            coverage(&scene)
        });
        for y in 20..100 {
            let row = |pixels: &[u8]| pixels[y * usize::from(WIDTH) + 78..][..5].to_vec();
            assert_eq!(row(&left), [255, 255, shared[0], 0, 0], "{part}, row {y}");
            assert_eq!(row(&right), [0, 0, shared[1], 255, 255], "{part}, row {y}");
        }
    }
}

/// Records `path` under `prepare` and returns how many rectangles there are.
fn rects_of(path: &BezPath, prepare: impl FnOnce(&mut Scene)) -> usize {
    let mut scene = scene();
    prepare(&mut scene);
    scene.fill_path(path);
    assert!(!scene.recorder.draws.is_empty(), "nothing is drawn");
    rects(&scene)
}

#[test]
fn what_a_rectangle_cannot_cover_the_same_keeps_its_strips() {
    let rect = Rect::new(20.3, 10.0, 100.0, 90.0);
    let path = rounded(rect, [(8.0, 8.0); 4], false);
    assert_eq!(rects_of(&path, |_| ()), 1, "one that is split");
    let turned = Affine::rotate_about(0.2, rect.center());
    assert_eq!(rects_of(&path, |s| s.set_transform(turned)), 0, "turned");
    let skewed = Affine::skew(0.1, 0.0);
    assert_eq!(rects_of(&path, |s| s.set_transform(skewed)), 0, "skewed");
    let mirrored = Affine::translate((150.0, 0.0)) * Affine::scale_non_uniform(-1.0, 1.0);
    assert_eq!(
        rects_of(&path, |s| s.set_transform(mirrored)),
        0,
        "mirrored"
    );
    let threshold = |s: &mut Scene| s.set_aliasing_threshold(Some(100));
    assert_eq!(rects_of(&path, threshold), 0, "not anti-aliased");
    let round = |s: &mut Scene| s.push_clip_path(&rounded(rect, [(20.0, 20.0); 4], false));
    assert_eq!(rects_of(&path, round), 0, "in a clip of another shape");
    // Both cut the pixels at 20: strips multiply 0.7 by 0.6, a rectangle would have 0.6.
    let same_pixels = |s: &mut Scene| s.push_clip_rect(&Rect::new(20.4, 0.0, 160.0, 120.0));
    assert_eq!(rects_of(&path, same_pixels), 0, "cut where its edge is");
    let next_to_it = |s: &mut Scene| s.push_clip_rect(&Rect::new(20.1, 0.0, 160.0, 120.0));
    assert_eq!(rects_of(&path, next_to_it), 0, "cut next to its edge");
    let elsewhere = |s: &mut Scene| s.push_clip_rect(&Rect::new(30.0, 0.0, 160.0, 120.0));
    assert_eq!(rects_of(&path, elsewhere), 1, "cut on whole pixels");
    let flat = rounded(Rect::new(20.0, 10.0, 100.0, 30.0), [(8.0, 8.0); 4], false);
    assert_eq!(rects_of(&flat, |_| ()), 0, "next to no straight part");
    let thin = rounded(Rect::new(20.2, 10.0, 20.8, 90.0), [(0.2, 0.2); 4], false);
    assert_eq!(rects_of(&thin, |_| ()), 0, "within a column of pixels");
}

#[test]
fn a_path_that_only_looks_like_a_box_is_none() {
    let rect = Rect::new(20.0, 10.0, 100.0, 90.0);
    let good = rounded(rect, [(8.0, 8.0); 4], false);
    assert!(RoundedBox::new(&good, Affine::IDENTITY).is_some());
    let with = |index: usize, change: fn(Point) -> Point| {
        use vello_common::kurbo::PathEl::{CurveTo, LineTo};
        let mut elements = good.elements().to_vec();
        elements[index] = match elements[index] {
            LineTo(p) => LineTo(change(p)),
            CurveTo(a, b, p) => CurveTo(a, change(b), p),
            other => other,
        };
        RoundedBox::new(&BezPath::from_vec(elements), Affine::IDENTITY)
    };
    assert!(with(3, |p| p + (5.0, 0.0)).is_none(), "a slanted side");
    let reaching = with(2, |p| p + (0.0, 40.0)).expect("it has straight sides");
    let y = reaching.middle.y0;
    assert!(y >= 52.0, "a corner reaches into the middle at {y}");
    assert!(
        with(4, |_| Point::new(f64::NAN, 0.0)).is_none(),
        "no number"
    );
    let mut open = good.elements().to_vec();
    if let vello_common::kurbo::PathEl::CurveTo(_, _, end) = &mut open[8] {
        end.y += 3.0;
    }
    let open = RoundedBox::new(&BezPath::from_vec(open), Affine::IDENTITY);
    assert!(open.is_none(), "it ends elsewhere");
    let round = rounded(rect, [(40.0, 40.0); 4], false);
    assert!(
        RoundedBox::new(&round, Affine::IDENTITY).is_none(),
        "all of it is round"
    );
    // Right is left of left.
    let crossed = rounded(Rect::new(50.0, 10.0, 40.0, 90.0), [(8.0, 8.0); 4], false);
    assert!(RoundedBox::new(&crossed, Affine::IDENTITY).is_none());
}

#[test]
fn a_rectangle_is_told_from_other_paths() {
    let rect = Rect::new(3.0, 4.0, 50.0, 60.0);
    let path = rect.to_path(0.1);
    assert_eq!(as_rect(&path, Affine::IDENTITY), Some(rect));
    assert_eq!(
        as_rect(&path.reverse_subpaths(), Affine::IDENTITY),
        Some(rect),
        "the other way"
    );
    let of = |points: [(f64, f64); 4]| {
        let mut path = BezPath::new();
        path.move_to(points[0]);
        points[1..].iter().for_each(|point| path.line_to(*point));
        path.close_path();
        as_rect(&path, Affine::IDENTITY)
    };
    assert_eq!(
        of([(3.0, 4.0), (3.0, 60.0), (50.0, 60.0), (50.0, 4.0)]),
        Some(rect)
    );
    // There and back again: every side is upright, and nothing is between them.
    assert_eq!(
        of([(3.0, 4.0), (50.0, 4.0), (50.0, 60.0), (50.0, 4.0)]),
        None
    );
    assert_eq!(
        of([(3.0, 4.0), (50.0, 5.0), (50.0, 60.0), (3.0, 60.0)]),
        None
    );
    let open = BezPath::from_vec(path.elements()[..4].to_vec());
    assert_eq!(as_rect(&open, Affine::IDENTITY), None);
    let empty = Rect::new(20.5, 10.0, 20.5, 90.0).to_path(0.1);
    assert_eq!(as_rect(&empty, Affine::IDENTITY), None);
}

/// A computed blur over `area`.
fn blurred(area: &BezPath, transform: Affine, invert: bool) -> Scene {
    let mut scene = scene();
    scene.set_transform(transform);
    let source = Rect::new(40.0, 30.0, 110.0, 80.0);
    scene.fill_blurred_rounded_rect_in(area, &source, 6.0, 5.0, invert);
    scene
}

/// `area` as a path like any other: it has one point more than a rectangle.
fn with_a_point_more(area: Rect) -> BezPath {
    let mut path = BezPath::new();
    path.move_to((area.x0, area.y0));
    path.line_to((area.center().x, area.y0));
    path.line_to((area.x1, area.y0));
    path.line_to((area.x1, area.y1));
    path.line_to((area.x0, area.y1));
    path.close_path();
    path
}

/// How far apart the pixels are that two scenes do not cover the same.
fn apart(one: &Scene, other: &Scene) -> Vec<u8> {
    let (one, other) = (coverage(one), coverage(other));
    let apart = one.iter().zip(&other).map(|(a, b)| a.abs_diff(*b));
    apart.filter(|apart| *apart > 0).collect()
}

#[test]
fn a_blur_over_a_rectangle_needs_no_strips() {
    let area = Rect::new(20.25, 11.5, 130.75, 99.0);
    let path = area.to_path(0.1);
    for invert in [false, true] {
        let scene = blurred(&path, Affine::IDENTITY, invert);
        assert_eq!(
            (rects(&scene), strips(&scene)),
            (1, 0),
            "inverted: {invert}"
        );
        let turned = Affine::rotate_about(0.3, area.center());
        let scene = blurred(&path, turned, invert);
        assert_eq!(rects(&scene), 0, "turned, inverted: {invert}");
        assert!(strips(&scene) > 0);
    }
}

/// By how little it is turned does not count: over its length, it is a slope in the pixels.
#[test]
fn a_blur_over_an_area_that_is_turned_a_little_keeps_its_strips() {
    for (angle, scale) in [(0.013_f64, 1.0), (0.13, 0.1), (1.3, 0.01)] {
        // 400 px wide on the screen.
        let area = Rect::new(-120.0 / scale, 20.0 / scale, 280.0 / scale, 90.0 / scale);
        let transform = Affine::rotate(angle.to_radians()) * Affine::scale(scale);
        let bare = blurred(&area.to_path(0.1), transform, true);
        let whole = blurred(&with_a_point_more(area), transform, true);
        let apart = apart(&bare, &whole);
        let most = apart.iter().max();
        assert!(apart.is_empty(), "{angle}\u{b0}: {}, {most:?}", apart.len());
    }
}

/// A path with such a point is not drawn, and strips have no larger numbers than an `f32`.
#[test]
fn what_is_infinitely_large_is_not_drawn_as_a_rectangle() {
    for far in [f64::INFINITY, 1e39] {
        let areas = [
            Rect::new(-far, 10.0, far, 90.0),
            Rect::new(20.0, 10.0, far, 90.0),
            Rect::new(20.0, -far, 100.0, 90.0),
            Rect::new(-far, -far, far, far),
        ];
        for area in areas {
            let bare = blurred(&area.to_path(0.1), Affine::IDENTITY, true);
            let whole = blurred(&with_a_point_more(area), Affine::IDENTITY, true);
            assert_eq!(rects(&bare), 0, "a blur: {area:?}");
            assert!(coverage(&bare) == coverage(&whole), "a blur: {area:?}");
            let [parts, whole] = [false, true].map(|whole| {
                let mut scene = scene();
                scene.fill_path(&rounded(area, [(5.0, 5.0); 4], whole));
                scene
            });
            assert_eq!(rects(&parts), 0, "a box: {area:?}");
            assert!(coverage(&parts) == coverage(&whole), "a box: {area:?}");
        }
    }
}

#[test]
fn a_blur_covers_what_the_path_of_its_area_does() {
    let mut random = Random(2);
    let (mut drawn, mut edges) = (0, 0);
    for index in 0..20_000 {
        let area = random.rect();
        let bare = blurred(&area.to_path(0.1), Affine::IDENTITY, false);
        let whole = blurred(&with_a_point_more(area), Affine::IDENTITY, false);
        assert_eq!(rects(&whole), 0, "{index}: the other one is compared to it");
        drawn += rects(&bare);
        let apart = apart(&bare, &whole);
        assert!(
            apart.iter().all(|apart| *apart == 1),
            "{index}: {area:?}: {apart:?}"
        );
        // Where two edges meet in a pixel, a rectangle rounds each of them, and strips their
        // product. A side within one column or row of pixels has two edges in all of them.
        let thin = area.width().min(area.height()) < 1.0;
        edges += usize::from(!thin && apart.len() > 4);
    }
    assert_eq!(edges, 0, "of {drawn} are off along a whole edge");
    assert!(drawn > 10_000, "only {drawn} are in view");
}
