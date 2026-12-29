//! Scenes recorded with threads have to equal those recorded without, strip by strip.

use super::{BATCH, WORTH_THREADS};
use crate::boxes::tests::rounded;
use crate::{PathRun, PathSize, Scene};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use vello_common::TextureId;
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_common::kurbo::{Affine, BezPath, Cap, Circle, PathEl, Point, Rect, Shape, Stroke, Vec2};
use vello_common::paint::{Image, ImageSource, PaintType, TextureRegion};
use vello_common::peniko::color::{AlphaColor, Srgb};
use vello_common::peniko::{
    BlendMode, Color, Extend, Fill, Gradient, ImageQuality, ImageSampler, Mix,
};

const WIDTH: u16 = 600;
const HEIGHT: u16 = 420;

/// The generator of `java.util.SplittableRandom`.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, end: usize) -> usize {
        usize::try_from(self.next() % end as u64).unwrap()
    }

    fn between(&mut self, start: f64, end: f64) -> f64 {
        start + (end - start) * (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn color(&mut self) -> AlphaColor<Srgb> {
        let [r, g, b, a, ..] = self.next().to_le_bytes();
        Color::from_rgba8(r, g, b, if a < 128 { 255 } else { a })
    }

    /// On the scene, over its edges, or beyond them.
    fn point(&mut self) -> Point {
        let (width, height) = (f64::from(WIDTH), f64::from(HEIGHT));
        Point::new(
            self.between(-0.4 * width, 1.4 * width),
            self.between(-0.4 * height, 1.4 * height),
        )
    }

    fn rect(&mut self) -> Rect {
        let size = [2.0, 40.0, 900.0][self.below(3)];
        let (at, width, height) = (
            self.point(),
            self.between(0.0, size),
            self.between(0.0, size),
        );
        let rect = Rect::from_origin_size(at, (width, height));
        if self.below(2) == 0 {
            rect.round()
        } else {
            rect
        }
    }

    fn path(&mut self) -> BezPath {
        let mut path = BezPath::new();
        let at = self.point();
        let size = [3.0, 30.0, 500.0][self.below(3)];
        for _ in 0..self.below(3) {
            let mut near =
                || at + (self.between(-size, size), self.between(-size, size)) as (f64, f64);
            path.move_to(near());
            for element in 0..8 {
                match element % 3 {
                    0 => path.line_to(near()),
                    1 => path.quad_to(near(), near()),
                    _ => path.curve_to(near(), near(), near()),
                }
            }
            path.close_path();
        }
        path
    }

    fn transform(&mut self) -> Affine {
        match self.below(4) {
            0 => Affine::IDENTITY,
            1 => Affine::translate(self.point().to_vec2() * 0.2),
            2 => Affine::scale(self.between(0.05, 3.0)),
            _ => Affine::rotate(self.between(0.0, 6.0)) * Affine::scale(self.between(0.3, 1.2)),
        }
    }

    fn paint(&mut self) -> PaintType {
        match self.below(6) {
            0 => {
                let stops = [self.color(), self.color(), self.color()];
                Gradient::new_linear(self.point(), self.point())
                    .with_stops(stops.as_slice())
                    .into()
            }
            1 => {
                let stops = [self.color(), self.color()];
                let radius = f32::from(u8::try_from(self.below(250)).unwrap()) + 1.0;
                Gradient::new_radial(self.point(), radius)
                    .with_stops(stops.as_slice())
                    .into()
            }
            2 => PaintType::Image(Image {
                image: ImageSource::external_texture(TextureId(7), TextureRegion::Full, true),
                sampler: ImageSampler {
                    x_extend: Extend::Pad,
                    y_extend: Extend::Pad,
                    quality: ImageQuality::Medium,
                    alpha: 0.7,
                },
            }),
            _ => self.color().into(),
        }
    }

    fn filter(&mut self) -> Filter {
        let deviation = [0.5, 4.0, 20.0][self.below(3)];
        Filter::from_primitive(match self.below(2) {
            0 => FilterPrimitive::gaussian_blur(deviation, EdgeMode::None),
            _ => FilterPrimitive::DropShadow {
                dx: 3.0,
                dy: 9.0,
                std_deviation: deviation,
                color: self.color(),
                edge_mode: EdgeMode::None,
            },
        })
    }
}

/// Paths next to each other.
#[derive(Debug)]
struct Line(Vec<BezPath>);

impl PathRun for Line {
    fn count(&self) -> usize {
        self.0.len()
    }

    fn size(&self) -> PathSize {
        self.0.iter().map(PathSize::of).sum()
    }

    fn path(&self, index: usize) -> (&BezPath, Vec2) {
        (&self.0[index], Vec2::new(index as f64 * 7.3, 0.1))
    }
}

/// Draws `commands` commands of every kind there is.
fn draw(scene: &mut Scene, seed: u64, commands: usize) {
    let mut random = Random(seed);
    let lines: Vec<Arc<dyn PathRun>> = [0, 1, 5, 40, 700]
        .map(|count| Arc::new(Line((0..count).map(|_| random.path()).collect())) as _)
        .to_vec();
    // What to undo: a layer or a clip. Clips stay within the layer they were pushed in.
    let mut open: Vec<bool> = Vec::new();
    for _ in 0..commands {
        if random.below(3) == 0 {
            scene.set_transform(random.transform());
        }
        if random.below(3) == 0 {
            scene.set_paint(random.paint());
        }
        match random.below(24) {
            0..=5 => scene.fill_path(&random.path()),
            6..=9 => {
                // The longest one rarely: it is a scene of its own.
                let line = &lines[if random.below(80) == 0 {
                    4
                } else {
                    random.below(4)
                }];
                let scale = Vec2::new(random.between(0.02, 1.5), -0.6);
                scene.fill_path_run(line, random.transform(), random.point().to_vec2(), scale);
            }
            10 => {
                scene.fill_path(&BezPath::new());
                let rect = random.rect();
                let radius = random.between(0.0, rect.width().min(rect.height()) / 2.0);
                scene.fill_path(&rounded(rect, [(radius, radius); 4], false));
            }
            11 => {
                let width = random.between(0.1, 12.0);
                let stroke = Stroke::new(width).with_caps(Cap::Round);
                scene.set_stroke(if random.below(2) == 0 {
                    stroke.with_dashes(1.0, [9.0, 5.0])
                } else {
                    stroke
                });
                scene.stroke_path(&random.path());
            }
            12..=13 => scene.fill_rect(&random.rect()),
            14 => {
                let rect = random.rect();
                scene.fill_blurred_rounded_rect(&rect, 6.0, 4.0);
                scene.fill_blurred_rounded_rect_in(&random.path(), &rect, 3.0, 9.0, true);
                let area = random.rect().to_path(0.1);
                scene.fill_blurred_rounded_rect_in(&area, &rect, 3.0, 9.0, false);
            }
            15 => match random.below(5) {
                0 => scene.set_fill_rule(Fill::EvenOdd),
                1 => scene.set_fill_rule(Fill::NonZero),
                2 => scene.set_aliasing_threshold(Some(100)),
                3 => scene.set_filter_effect(random.filter()),
                _ => {
                    scene.set_aliasing_threshold(None);
                    scene.reset_filter_effect();
                    scene.set_paint_transform(random.transform());
                }
            },
            16..=20 if open.len() < 6 => {
                let clip = match random.below(3) {
                    0 => random.path(),
                    1 => Circle::new(random.point(), 150.0).to_path(0.1),
                    _ => random.rect().to_path(0.1),
                };
                let layer = random.below(8) < 5;
                match random.below(8) {
                    0..=2 => scene.push_clip_layer(&clip),
                    3 => scene.push_opacity_layer(0.4),
                    4 => match random.below(3) {
                        0 => scene.push_blend_layer(BlendMode::from(Mix::Multiply)),
                        _ => scene.push_filter_layer(random.filter()),
                    },
                    5 => scene.push_layer(Some(&clip), None, Some(0.5), None, None),
                    _ if layer => {
                        let filter = Some(random.filter());
                        scene.push_layer(Some(&clip), None, None, None, filter);
                    }
                    _ if random.below(2) == 0 => {
                        scene.push_clip_path(&clip);
                        open.push(false);
                        continue;
                    }
                    _ => {
                        scene.push_clip_rect(&random.rect());
                        open.push(false);
                        continue;
                    }
                }
                open.push(true);
            }
            _ => close(scene, open.pop()),
        }
    }
    while !open.is_empty() {
        close(scene, open.pop());
    }
}

fn close(scene: &mut Scene, open: Option<bool>) {
    match open {
        Some(true) => scene.pop_layer(),
        Some(false) => scene.pop_clip(),
        None => {}
    }
}

fn threaded(threads: usize) -> Scene {
    let mut scene = Scene::new(WIDTH, HEIGHT);
    scene.set_strip_threads(threads, || {});
    scene
}

/// Compares what `draw` records without threads and into `scene`.
#[track_caller]
fn assert_same(scene: &mut Scene, mut draw: impl FnMut(&mut Scene)) -> usize {
    let mut serial = Scene::new(scene.width(), scene.height());
    draw(&mut serial);
    draw(scene);
    scene.flush();
    assert_eq!(serial.strip_batches(), (0, 0));
    let (commands, strips, alphas) = serial.recorded();
    let threaded = scene.recorded();
    assert!(strips == threaded.1, "strips differ");
    assert!(alphas == threaded.2, "alphas differ");
    if commands != threaded.0 {
        let mut lines = commands.lines().zip(threaded.0.lines());
        let differ = lines.position(|(serial, threaded)| serial != threaded);
        panic!("commands differ from line {differ:?} on");
    }
    strips.len()
}

#[test]
fn any_scene_is_recorded_as_without_threads() {
    let mut scenes = [threaded(1), threaded(3), threaded(6)];
    let mut strips = 0;
    // Most with few commands, which end in every state there is.
    for (seeds, commands) in [(200, 5), (60, 60), (15, 1200)] {
        for seed in 0..seeds {
            let scene = &mut scenes[usize::try_from(seed).unwrap() % 3];
            scene.reset();
            strips += assert_same(scene, |scene| draw(scene, seed, commands));
        }
    }
    assert!(strips > 100_000, "only {strips} strips");
}

#[test]
fn many_small_paths_are_recorded_as_without_threads() {
    let outline = Circle::new((0.0, 0.0), 5.0).to_path(0.001);
    let mut scene = threaded(3);
    for count in [0, 1, 2, 40_000] {
        scene.reset();
        assert_same(&mut scene, |scene| {
            for index in 0..count {
                let (x, y) = (f64::from(index % 700) * 0.93, f64::from(index / 90));
                scene.set_transform(Affine::translate((x, y)) * Affine::scale(0.3));
                scene.fill_path(&outline);
            }
        });
        let line: Arc<dyn PathRun> = Arc::new(Line(vec![outline.clone(); count as usize / 40]));
        scene.reset();
        assert_same(&mut scene, |scene| {
            for row in 0..40 {
                let origin = Vec2::new(-20.0, f64::from(row) * 9.7);
                scene.fill_path_run(&line, Affine::scale(0.13), origin, Vec2::new(0.9, -0.9));
            }
        });
    }
}

/// Whoever fills them, the paths of a run are not cut into parts as a single box is.
#[test]
fn boxes_in_a_run_are_recorded_as_without_threads() {
    let path = rounded(Rect::new(20.5, 10.0, 70.5, 200.0), [(8.0, 8.0); 4], false);
    let line: Arc<dyn PathRun> = Arc::new(Line(vec![path; 3]));
    let gradient = Gradient::new_linear((0.0, 0.0), (90.0, 90.0));
    let gradient = gradient.with_stops([Color::BLACK, Color::WHITE].as_slice());
    let mut scene = threaded(2);
    for paint in [Color::BLACK.into(), PaintType::from(gradient)] {
        scene.reset();
        assert_same(&mut scene, |scene| {
            scene.set_paint(paint.clone());
            scene.fill_path_run(&line, Affine::IDENTITY, Vec2::ZERO, Vec2::new(1.0, 1.0));
        });
    }
}

/// Intersecting a path in a corner of the clip's bounds with the clip leaves a lone sentinel, unless
/// there are no strips yet.
#[test]
fn a_path_outside_of_the_clip_leaves_what_it_leaves_without_threads() {
    let clip = Circle::new((100.0, 100.0), 50.0).to_path(0.1);
    let outside = Circle::new((56.0, 56.0), 3.0).to_path(0.1);
    for (before, paths) in [(false, 3), (true, 3), (false, 2 * BATCH), (true, 2 * BATCH)] {
        let mut scene = threaded(2);
        assert_same(&mut scene, |scene| {
            if before {
                scene.fill_path(&outside);
            }
            scene.push_clip_path(&clip);
            for _ in 0..paths {
                scene.fill_path(&outside);
            }
            scene.push_clip_layer(&outside);
            scene.fill_path(&clip);
            scene.pop_layer();
            scene.fill_path(&clip);
            scene.pop_clip();
        });
    }
}

#[test]
fn a_scene_can_be_flushed_between_its_commands() {
    let clip = Circle::new((100.0, 100.0), 90.0).to_path(0.1);
    let mut scene = threaded(2);
    assert_same(&mut scene, |scene| {
        scene.push_clip_layer(&clip);
        scene.push_clip_path(&clip);
        for round in 0..3 {
            for _ in 0..[1, 3000, 10][round] {
                scene.fill_path(&clip);
            }
            scene.flush();
        }
        scene.pop_clip();
        scene.pop_layer();
    });
}

#[test]
fn what_a_reset_scene_had_is_gone() {
    let mut scene = threaded(3);
    for commands in [10, 4000] {
        // Nothing was flushed, and layers and clips may be open.
        let clip = Circle::new((100.0, 100.0), 90.0).to_path(0.1);
        scene.push_clip_layer(&clip);
        scene.push_clip_path(&clip);
        draw(&mut scene, 1, commands);
        scene.reset_and_resize(WIDTH / 2, HEIGHT);
        assert_same(&mut scene, |scene| draw(scene, 2, commands));
        scene.reset_and_shrink();
        assert_same(&mut scene, |scene| draw(scene, 3, commands));
    }
}

fn dots(scene: &mut Scene, count: usize) {
    let dot = Circle::new((100.0, 100.0), 5.0).to_path(0.1);
    for _ in 0..count {
        scene.fill_path(&dot);
    }
}

#[test]
fn a_batch_that_panicked_on_a_thread_is_done_again() {
    let mut scene = threaded(3);
    scene.parallel.as_mut().unwrap().panic_on_threads();
    for _ in 0..3 {
        scene.reset();
        assert_same(&mut scene, |scene| dots(scene, 20_000));
    }
}

/// Neither hangs nor leaves something out silently.
#[test]
fn a_scene_that_panicked_has_to_be_reset() {
    for count in [10, 20_000] {
        let mut scene = threaded(2);
        let flush = |scene: &mut Scene| {
            let flushed = catch_unwind(AssertUnwindSafe(|| scene.flush()));
            flushed.map_err(|panic| *panic.downcast::<&str>().unwrap())
        };
        dots(&mut scene, count);
        scene.parallel.as_mut().unwrap().panic = true;
        assert_eq!(flush(&mut scene), Err("as the test asked for"));
        scene.parallel.as_mut().unwrap().panic = false;
        dots(&mut scene, count);
        let again = flush(&mut scene);
        assert!(again.is_err_and(|message| message.contains("has to be reset")));
        assert!(!scene.parallel.as_ref().unwrap().is_finished());
        scene.reset();
        assert_same(&mut scene, |scene| dots(scene, count));
    }
}

#[test]
#[should_panic(expected = "a clip is still open")]
fn threads_do_not_start_within_a_clip() {
    let mut scene = Scene::new(WIDTH, HEIGHT);
    scene.push_clip_path(&Circle::new((100.0, 100.0), 50.0).to_path(0.1));
    scene.set_strip_threads(2, || {});
}

#[test]
#[should_panic(expected = "a clip is still open")]
fn threads_do_not_end_within_a_clip() {
    let mut scene = threaded(2);
    scene.push_clip_rect(&Rect::new(0.0, 0.0, 50.0, 50.0));
    scene.set_strip_threads(0, || {});
}

/// As the board draws: every part that crosses the edge of a card is cut on its own.
#[test]
fn clips_that_change_all_the_time_do_not_end_batches() {
    let clips: Vec<_> = (0..3)
        .map(|index| Circle::new((90.0 + 40.0 * f64::from(index), 100.0), 70.0).to_path(0.1))
        .collect();
    let mut scene = threaded(3);
    let mut most = 0;
    for count in [3, 9000] {
        scene.reset();
        assert_same(&mut scene, |scene| {
            for index in 0..count {
                // The same one several times, then another one, alone or in the first.
                let clip = &clips[index / 5 % 3];
                let nested = index % 7 == 0;
                if nested {
                    scene.push_clip_path(&clips[0]);
                }
                scene.set_transform(Affine::translate((index as f64 * 0.01, 0.0)));
                scene.push_clip_path(clip);
                scene.fill_rect(&Rect::new(20.5, 30.0, 190.0, 99.0));
                scene.pop_clip();
                if nested {
                    scene.pop_clip();
                }
                most = most.max(scene.parallel.as_ref().map_or(0, |p| p.closed));
            }
        });
    }
    assert!((10..900).contains(&most), "{most} batches of 9000 parts");
}

/// Clips count as work, but only what is drawn closes a batch.
#[test]
fn a_run_may_follow_a_clip_that_fills_the_batch() {
    let clip: BezPath = (0..2 * BATCH)
        .map(|index| Point::new((index % 90) as f64, (index % 71) as f64))
        .enumerate()
        .map(|(index, at)| match index {
            0 => PathEl::MoveTo(at),
            _ => PathEl::LineTo(at),
        })
        .collect();
    let dot = Circle::new((30.0, 30.0), 9.0).to_path(0.1);
    let line: Arc<dyn PathRun> = Arc::new(Line(vec![dot; 300]));
    assert_same(&mut threaded(2), |scene| {
        scene.push_clip_path(&clip);
        scene.fill_path_run(&line, Affine::IDENTITY, Vec2::ZERO, Vec2::new(1.0, 1.0));
        scene.pop_clip();
    });
}

/// A clip that is popped in a filter layer was made for the viewport around it.
#[test]
fn a_clip_may_end_within_a_filter_layer() {
    let [outer, inner] =
        [(100.0, 80.0), (140.0, 60.0)].map(|(x, r)| Circle::new((x, 100.0), r).to_path(0.1));
    let all = Rect::new(0.5, 0.5, 300.0, 300.0);
    let blur = FilterPrimitive::gaussian_blur(6.0, EdgeMode::None);
    let mut scene = threaded(2);
    assert_same(&mut scene, |scene| {
        scene.push_clip_rect(&all);
        scene.push_clip_path(&outer);
        scene.push_filter_layer(Filter::from_primitive(blur.clone()));
        scene.fill_rect(&all);
        scene.pop_clip();
        scene.push_clip_path(&inner);
        scene.fill_path(&outer);
        scene.push_filter_layer(Filter::from_primitive(blur.clone()));
        scene.fill_path(&outer);
        scene.pop_layer();
        scene.fill_path(&all.to_path(0.1));
        scene.pop_layer();
        scene.fill_path(&all.to_path(0.1));
        scene.pop_clip();
        scene.pop_clip();
        scene.fill_path(&all.to_path(0.1));
    });
}

#[test]
#[should_panic(expected = "`Scene::flush`")]
fn rendering_an_unfinished_scene_panics() {
    let mut scene = threaded(1);
    dots(&mut scene, 1);
    scene.assert_flushed();
}

#[test]
fn threads_start_once_and_end_with_the_scene() {
    let (started, running) = (Arc::new(AtomicUsize::new(0)), Arc::new(()));
    let mut scene = Scene::new(WIDTH, HEIGHT);
    let (count, alive) = (started.clone(), running.clone());
    scene.set_strip_threads(3, move || {
        let _ = &alive;
        count.fetch_add(1, Ordering::Relaxed);
    });
    for _ in 0..20 {
        scene.reset();
        dots(&mut scene, 5000);
        scene.flush();
    }
    scene.reset_and_shrink();
    assert_eq!(scene.strip_threads(), 3);
    // In the middle of a scene.
    dots(&mut scene, 20_000);
    drop(scene);
    assert_eq!(started.load(Ordering::Relaxed), 3);
    assert_eq!(Arc::strong_count(&running), 1, "a thread is still there");
}

#[test]
fn small_scenes_wake_no_thread() {
    let mut scene = threaded(2);
    for (count, woken) in [
        (1, false),
        (WORTH_THREADS / 40, false),
        (WORTH_THREADS, true),
    ] {
        scene.reset();
        dots(&mut scene, count);
        assert_eq!(scene.parallel.as_ref().unwrap().sent, woken, "{count} dots");
        if woken {
            // The recording thread does nothing until they had a chance.
            std::thread::sleep(Duration::from_millis(200));
        }
        scene.flush();
        let (by_threads, all) = scene.strip_batches();
        assert_eq!(by_threads > 0, woken, "{count} dots");
        assert!(by_threads <= all && all > 0, "{by_threads} of {all}");
    }
}
