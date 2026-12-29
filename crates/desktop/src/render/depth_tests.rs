//! A depth texture without memory is empty after each pass, and changes no pixel all the same.
use super::{
    tests::{difference, gpu, rendered, Depth},
    Gpu,
};
use fagent_paint_vello::vello_common::{
    filter_effects::{EdgeMode, Filter, FilterPrimitive},
    kurbo::{Point, Rect, Shape},
    peniko::{color::palette::css, Color},
};
use vello_gpu::Scene;

const SIZE: (u16, u16) = (400, 300);

/// The generator of `java.util.SplittableRandom`.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % end
    }

    /// A rectangle or an ellipse, opaque or not.
    fn shape(&mut self, scene: &mut Scene) {
        let [r, g, b] = [(); 3].map(|()| self.below(256) as u8);
        let alpha = [255, 255, 120][self.below(3) as usize];
        scene.set_paint(Color::from_rgba8(r, g, b, alpha));
        let at = Point::new(self.below(360) as f64, self.below(260) as f64 + 0.5);
        let size = (self.below(200) as f64 + 1.0, self.below(150) as f64 + 1.0);
        let rect = Rect::from_origin_size(at, size);
        if self.below(3) == 0 {
            scene.fill_path(&rect.to_ellipse().to_path(0.1));
        } else {
            scene.fill_rect(&rect);
        }
    }
}

/// `scene` with a depth texture that keeps its contents and one that does not, which both have to
/// show what it does without. Returns whether the renderer had to keep the depth between passes.
fn compare(gpu: &Gpu, scene: &Scene, about: &str) -> bool {
    let (expected, _) = rendered(gpu, scene, Depth::None);
    let (stored, own) = rendered(gpu, scene, Depth::Stored);
    assert_eq!(own, 0, "{about}: one that keeps its contents will do");
    assert_eq!(difference(&stored, &expected), (0, 0), "{about}, stored");
    if !transient(gpu) {
        return false;
    }
    let (without_memory, own) = rendered(gpu, scene, Depth::Transient);
    let apart = difference(&without_memory, &expected);
    assert_eq!(apart, (0, 0), "{about}, transient");
    let bytes = u64::from(SIZE.0) * u64::from(SIZE.1) * 4;
    assert!([0, bytes].contains(&own), "{about}: {own} bytes");
    own > 0
}

/// Whether the GPU has textures without memory. Every Mac with Apple's own chip does.
fn transient(gpu: &Gpu) -> bool {
    let info = gpu.adapter.get_info();
    let has = info.transient_saves_memory == Some(true);
    assert!(has || !info.name.starts_with("Apple"), "{}", info.name);
    has
}

/// Layers in layers, `depth` of them.
fn nested(scene: &mut Scene, depth: usize, draw: &mut dyn FnMut(&mut Scene)) {
    if depth == 0 {
        return draw(scene);
    }
    scene.push_opacity_layer(0.8);
    draw(scene);
    nested(scene, depth - 1, draw);
    scene.pop_layer();
}

#[test]
fn what_a_later_pass_draws_stays_under_what_hides_it() {
    let Some(gpu) = gpu() else { return };
    let whole = Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into());
    // The root gets a layer in the round of passes in which that is ready. Four levels take two
    // rounds, and what is drawn before them belongs to the first.
    for (depth, several) in [(0, false), (1, false), (4, true)] {
        let mut scene = Scene::new(SIZE.0, SIZE.1);
        scene.set_paint(css::WHITE);
        scene.fill_rect(&whole);
        scene.set_paint(css::GREEN.with_alpha(0.4));
        scene.fill_rect(&Rect::new(0.0, 150.0, 400.0, 180.0));
        for at in [0.0, 100.0] {
            nested(&mut scene, depth, &mut |scene| {
                scene.set_paint(css::RED);
                scene.fill_rect(&Rect::new(20.0 + at, 20.0, 180.0 + at, 120.5));
            });
            // It is opaque, and so drawn before all of the layers.
            scene.set_paint(css::BLUE);
            scene.fill_rect(&Rect::new(60.0 + at, 40.0, 120.0 + at, 200.0));
        }
        let about = format!("{depth} layers");
        let passes = compare(&gpu, &scene, &about);
        assert_eq!(passes, several && transient(&gpu), "{about}");
        let (pixels, _) = rendered(&gpu, &scene, Depth::Stored);
        let at = |x: usize, y: usize| &pixels[(y * usize::from(SIZE.0) + x) * 4..][..4];
        assert_eq!(at(170, 100), [0, 0, 255, 255], "{about}: blue over red");
        assert_eq!(at(200, 100)[2], at(210, 100)[2], "{about}");
        assert!(at(130, 100)[0] > at(130, 100)[2], "{about}: red over white");
    }
}

#[test]
fn only_what_is_opaque_or_only_what_is_not_needs_one_pass() {
    let Some(gpu) = gpu() else { return };
    for paints in [
        &[][..],
        &[css::GREEN],
        &[css::GREEN.with_alpha(0.4)],
        &[css::GREEN, css::RED.with_alpha(0.4)],
    ] {
        let mut scene = Scene::new(SIZE.0, SIZE.1);
        for paint in paints {
            scene.set_paint(*paint);
            scene.fill_rect(&Rect::new(20.0, 20.0, 180.0, 120.0));
        }
        assert!(!compare(&gpu, &scene, &format!("{paints:?}")));
    }
}

/// Several passes over the target, of which none hides anything from the others.
#[test]
fn without_anything_opaque_on_the_target_no_depth_is_kept() {
    let Some(gpu) = gpu() else { return };
    for opaque in [false, true] {
        let mut scene = Scene::new(SIZE.0, SIZE.1);
        if opaque {
            scene.set_paint(css::WHITE);
            scene.fill_rect(&Rect::new(10.0, 10.0, 350.0, 250.0));
        }
        // The first pass has this, and the second what comes after the layers are ready.
        scene.set_paint(css::GREEN.with_alpha(0.4));
        scene.fill_rect(&Rect::new(0.0, 150.0, 400.0, 180.0));
        for at in [0.0, 100.0] {
            nested(&mut scene, 4, &mut |scene| {
                scene.set_paint(css::RED);
                scene.fill_rect(&Rect::new(20.0 + at, 20.0, 180.0 + at, 120.5));
            });
            scene.set_paint(css::BLUE.with_alpha(0.5));
            scene.fill_rect(&Rect::new(60.0 + at, 40.0, 120.0 + at, 200.0));
        }
        let own = compare(&gpu, &scene, &format!("opaque: {opaque}"));
        assert_eq!(own, opaque && transient(&gpu), "opaque: {opaque}");
    }
}

#[test]
fn any_scene_looks_the_same_with_and_without_depth() {
    let Some(gpu) = gpu() else { return };
    let mut several = 0;
    for seed in 0..60 {
        let mut random = Random(seed);
        let mut scene = Scene::new(SIZE.0, SIZE.1);
        let mut open = 0;
        for _ in 0..30 {
            match random.below(6) {
                0 if open < 5 => {
                    open += 1;
                    match random.below(3) {
                        0 => scene.push_opacity_layer(0.7),
                        1 => scene.push_clip_layer(
                            &Rect::new(50.0, 40.0, 350.0, 260.0)
                                .to_ellipse()
                                .to_path(0.1),
                        ),
                        _ => {
                            let blur = FilterPrimitive::gaussian_blur(3.0, EdgeMode::None);
                            scene.push_filter_layer(Filter::from_primitive(blur));
                        }
                    }
                }
                1 if open > 0 => {
                    open -= 1;
                    scene.pop_layer();
                }
                _ => random.shape(&mut scene),
            }
        }
        (0..open).for_each(|_| scene.pop_layer());
        several += usize::from(compare(&gpu, &scene, &format!("seed {seed}")));
    }
    println!("{several} of 60 scenes keep the depth from pass to pass");
    assert!(!transient(&gpu) || (10..60).contains(&several), "{several}");
}
