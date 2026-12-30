//! What the effects of Task 65 are made of. Each test is an assumption that its design rests on:
//! that the backends can do it, and that they do it alike.
use crate::support::{both, cpu, Picture, PARITY};
use fagent_paint_vello::vello_common::color::DynamicColor;
use fagent_paint_vello::vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use fagent_paint_vello::vello_common::kurbo::{Affine, BezPath, Point, Rect, RoundedRect, Shape};
use fagent_paint_vello::vello_common::paint::{self, PaintType};
use fagent_paint_vello::vello_common::peniko::{
    BlendMode, Color, ColorStop, Compose, Extend, Gradient, ImageQuality, ImageSampler, Mix,
};
use fagent_paint_vello::{Image, Painter};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

const SIZE: (u16, u16) = (240, 200);
const WHOLE: Rect = Rect::new(0.0, 0.0, 240.0, 200.0);
const INK: u32 = 0x1318_2aff;

pub fn rgba(hex: u32) -> Color {
    let [r, g, b, a] = hex.to_be_bytes();
    Color::from_rgba8(r, g, b, a)
}

fn stops(list: &[(f32, u32)]) -> Vec<ColorStop> {
    let stop = |&(offset, hex): &(f32, u32)| ColorStop {
        offset,
        color: DynamicColor::from_alpha_color(rgba(hex)),
    };
    list.iter().map(stop).collect()
}

fn linear(from: (f64, f64), to: (f64, f64), list: &[(f32, u32)]) -> PaintType {
    let line = Gradient::new_linear(Point::from(from), Point::from(to));
    line.with_stops(&stops(list)[..]).into()
}

pub fn blur(sigma: f64) -> Filter {
    let blur = FilterPrimitive::gaussian_blur(sigma as f32, EdgeMode::None);
    Filter::from_primitive(blur)
}

pub fn round(rect: Rect, radius: f64) -> BezPath {
    RoundedRect::from_rect(rect, radius).to_path(0.1)
}

pub fn fill<P: Painter>(p: &mut P, rect: Rect, paint: impl Into<PaintType>) {
    p.set_paint(paint.into());
    p.fill_rect(&rect);
}

/// Something busy: a gradient under bars of two colors.
pub fn ground<P: Painter>(p: &mut P) {
    let sky = [(0.0, 0xfff1_c4ff), (1.0, 0x3d6b_d9ff)];
    fill(p, WHOLE, linear((0.0, 0.0), (240.0, 200.0), &sky));
    for at in (0..12).map(|i| f64::from(i) * 20.0) {
        fill(p, Rect::new(at, 0.0, at + 9.0, 200.0), rgba(INK));
        let bar = Rect::new(0.0, at + 3.0, 240.0, at + 7.0);
        fill(p, bar, rgba(0xe040_2aff));
    }
}

struct Ground;

impl Picture for Ground {
    fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
        ground(p);
    }
}

/// `vello_gpu` has no mask layers.
#[test]
fn a_mask_is_a_layer_that_keeps_what_it_covers() {
    struct Masked;
    impl Picture for Masked {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            ground(p);
            p.push_opacity_layer(1.0);
            fill(p, Rect::new(20.0, 20.0, 220.0, 180.0), rgba(0x00a3_5cff));
            p.push_blend_layer(Compose::DestIn.into(), 1.0);
            let fade = [(0.0, 0x0000_00ff), (1.0, 0x0000_0000)];
            p.set_paint(linear((50.0, 0.0), (190.0, 0.0), &fade));
            p.fill_path(&round(Rect::new(50.0, 40.0, 190.0, 160.0), 30.0));
            p.pop_layer();
            p.pop_layer();
        }
    }
    let shown = both("mask", &Masked, SIZE, PARITY);
    let ground = cpu(&Ground, SIZE);
    // Beside a mask smaller than what it is for nothing is left, and what is under it stays.
    for (x, y) in [(25, 25), (30, 100), (210, 170), (200, 100)] {
        assert_eq!(shown.at(x, y), ground.at(x, y), "{x}, {y}");
    }
    let [r, g, b, _] = shown.at(56, 101);
    assert!(g > 140 && r < 40 && b < 120, "{r} {g} {b}");
}

#[test]
fn every_blend_mode_is_the_same() {
    struct Blended(BlendMode);
    impl Picture for Blended {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            ground(p);
            p.push_blend_layer(self.0, 0.9);
            let colors = [(0.0, 0xff2d_55ff), (0.5, 0x8080_80ff), (1.0, 0x00c7_be40)];
            let paint = linear((10.0, 10.0), (200.0, 10.0), &colors);
            fill(p, Rect::new(10.0, 10.0, 200.0, 120.0), paint);
            p.pop_layer();
            // In a group it blends with the group.
            p.push_opacity_layer(0.7);
            fill(p, Rect::new(60.0, 100.0, 230.0, 190.0), rgba(0xf6ef_e2ff));
            p.push_blend_layer(self.0, 1.0);
            let colors = [(0.0, 0x3d6b_d9ff), (1.0, 0xffcc_00ff)];
            let paint = linear((30.0, 0.0), (200.0, 0.0), &colors);
            fill(p, Rect::new(30.0, 130.0, 200.0, 199.0), paint);
            p.pop_layer();
            p.pop_layer();
        }
    }
    let mixes = [
        Mix::Normal,
        Mix::Multiply,
        Mix::Screen,
        Mix::Overlay,
        Mix::Darken,
        Mix::Lighten,
        Mix::ColorDodge,
        Mix::ColorBurn,
        Mix::HardLight,
        Mix::SoftLight,
        Mix::Difference,
        Mix::Exclusion,
        Mix::Hue,
        Mix::Saturation,
        Mix::Color,
        Mix::Luminosity,
    ];
    for mix in mixes {
        both(
            &format!("blend-{mix:?}"),
            &Blended(mix.into()),
            SIZE,
            PARITY,
        );
    }
    let lighter = BlendMode::from(Compose::PlusLighter);
    both("blend-PlusLighter", &Blended(lighter), SIZE, PARITY);
}

/// Frames clip, and a clip layer starts empty: what blends in one has nothing to blend with.
#[test]
fn what_blends_needs_a_clip_that_is_no_layer() {
    #[derive(Clone, Copy)]
    enum Clip {
        No,
        Path,
        Layer,
    }
    impl Picture for Clip {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            ground(p);
            let frame = round(Rect::new(20.0, 20.0, 220.0, 180.0), 30.0);
            match self {
                Clip::No => {}
                Clip::Path => p.push_clip_path(&frame),
                Clip::Layer => p.push_clip_layer(&frame),
            }
            p.push_blend_layer(Mix::Multiply.into(), 1.0);
            fill(p, Rect::new(0.0, 60.0, 240.0, 120.0), rgba(0xffcc_00ff));
            p.push_filter_layer(blur(3.0));
            fill(p, Rect::new(100.0, 90.0, 240.0, 150.0), rgba(0x34c7_59ff));
            p.pop_layer();
            p.pop_layer();
            match self {
                Clip::No => {}
                Clip::Path => p.pop_clip(),
                Clip::Layer => p.pop_layer(),
            }
        }
    }
    let free = both("clip-no", &Clip::No, SIZE, PARITY);
    let path = both("clip-path", &Clip::Path, SIZE, PARITY);
    let layer = both("clip-layer", &Clip::Layer, SIZE, PARITY);
    for (x, y) in [(120, 80), (30, 100), (150, 140), (200, 100)] {
        assert_eq!(path.at(x, y), free.at(x, y), "{x}, {y}");
        assert_ne!(layer.at(x, y), free.at(x, y), "{x}, {y}");
    }
    let ground = cpu(&Ground, SIZE);
    for (x, y) in [(5, 80), (235, 120)] {
        assert_eq!(path.at(x, y), ground.at(x, y), "{x}, {y}: cut");
    }
}

/// What a layer does to what its group has so far: goes over it, takes away, keeps, or trades places.
#[test]
fn layers_compose_with_what_is_in_their_group() {
    struct Composed(Compose);
    impl Picture for Composed {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            ground(p);
            p.push_opacity_layer(1.0);
            p.set_paint(Color::BLACK.into());
            p.fill_path(&round(Rect::new(30.0, 30.0, 150.0, 130.0), 50.0));
            p.push_blend_layer(self.0.into(), 1.0);
            p.fill_path(&round(Rect::new(90.0, 70.0, 210.0, 170.0), 12.0));
            p.pop_layer();
            p.push_blend_layer(Compose::SrcIn.into(), 1.0);
            let colors = [(0.0, 0xff2d_55ff), (1.0, 0xffcc_00ff)];
            fill(p, WHOLE, linear((30.0, 0.0), (210.0, 0.0), &colors));
            p.pop_layer();
            p.pop_layer();
        }
    }
    let ground = cpu(&Ground, SIZE);
    // In the first shape only, in both, in the second only.
    let places = [(60, 80), (120, 100), (180, 150)];
    for (how, inside) in [
        (Compose::SrcOver, [true, true, true]),
        (Compose::DestOut, [true, false, false]),
        (Compose::DestIn, [false, true, false]),
        (Compose::Xor, [true, false, true]),
    ] {
        let shown = both(&format!("compose-{how:?}"), &Composed(how), SIZE, PARITY);
        let painted = places.map(|(x, y)| shown.at(x, y) != ground.at(x, y));
        assert_eq!(painted, inside, "{how:?}");
    }
}

/// Needs the feature `gradient_sweep` of `vello_gpu`, which only this test turns on so far.
#[test]
fn a_conic_gradient_is_a_sweep_from_the_top() {
    struct Conic;
    impl Picture for Conic {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            let colors = [
                (0.0, 0xff00_00ff),
                (0.5, 0x00ff_00ff),
                (0.75, 0x0000_ffff),
                (1.0, 0xff00_00ff),
            ];
            let sweep = Gradient::new_sweep((0.0, 0.0), 0.0, std::f32::consts::TAU);
            p.set_paint(sweep.with_stops(&stops(&colors)[..]).into());
            // CSS starts at the top and goes clockwise.
            let center = Affine::translate((120.0, 100.0));
            p.set_paint_transform(center * Affine::rotate(-FRAC_PI_2));
            p.fill_path(&round(Rect::new(20.0, 20.0, 220.0, 180.0), 40.0));
            p.reset_paint_transform();
        }
    }
    let shown = both("conic", &Conic, SIZE, PARITY);
    let [right, below, left] = [(200, 100), (120, 170), (40, 100)].map(|(x, y)| shown.at(x, y));
    assert!(right[0].abs_diff(right[1]) < 6, "{right:?}: a quarter");
    assert!(below[1] > 245, "{below:?}: half");
    assert!(left[2] > 245, "{left:?}: three quarters");
}

/// Four linear gradients, each in a quarter. A pixel that two quarters share gets a part of each:
/// put over one another they would leave a seam, so they are added up.
#[test]
fn a_diamond_gradient_is_four_quarters_added_up() {
    struct Diamond;
    impl Picture for Diamond {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            let colors = [(0.0, 0xffff_ffff), (0.5, 0xff2d_55ff), (1.0, INK)];
            let (x, y, far) = (120.3, 100.6, 400.0);
            let shape = round(Rect::new(10.0, 10.0, 230.0, 190.0), 24.0);
            p.push_opacity_layer(1.0);
            for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                let quarter = Rect::from_points((x, y), (x + sx * far, y + sy * far));
                p.push_blend_layer(Compose::Plus.into(), 1.0);
                p.push_clip_path(&quarter.to_path(0.1));
                p.set_paint(linear((0.0, 0.0), (0.5, 0.5), &colors));
                let half = Affine::scale_non_uniform(100.0 * sx, 80.0 * sy);
                p.set_paint_transform(Affine::translate((x, y)) * half);
                p.fill_path(&shape);
                p.pop_clip();
                p.pop_layer();
            }
            p.pop_layer();
            p.reset_paint_transform();
        }
    }
    let shown = both("diamond", &Diamond, SIZE, PARITY);
    for x in 130..200 {
        let [above, seam, below] = [98, 100, 102].map(|y| shown.at(x, y));
        assert!(seam[3] >= 253, "{x}: {seam:?}");
        let near = |other: [u8; 4]| (0..3).all(|k| seam[k].abs_diff(other[k]) <= 16);
        assert!(
            near(above) && near(below),
            "{x}: {above:?} {seam:?} {below:?}"
        );
    }
}

#[test]
fn blurs_turn_with_what_they_blur() {
    struct Turned(f64);
    impl Picture for Turned {
        fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
            ground(p);
            p.set_transform(Affine::rotate_about(self.0, (120.0, 100.0)));
            p.push_filter_layer(blur(6.0));
            p.set_paint(rgba(0x7a2a_d0ff).into());
            p.fill_path(&round(Rect::new(60.0, 60.0, 180.0, 140.0), 12.0));
            p.pop_layer();
            // Computed, as shadows without a filter are.
            p.set_paint(rgba(0x0000_00aa).into());
            let bar = Rect::new(70.0, 150.0, 170.0, 170.0);
            let area = bar.inflate(20.0, 20.0).to_path(0.1);
            p.fill_blurred_rounded_rect_in(&area, &bar, 6.0, 5.0, false);
            p.set_transform(Affine::IDENTITY);
        }
    }
    for turns in [0.0, 30f64.to_radians(), FRAC_PI_4, FRAC_PI_2] {
        both(&format!("turned-{turns:.2}"), &Turned(turns), SIZE, PARITY);
    }
}

/// For patterns, tiled images and noise.
#[test]
fn a_picture_repeats_at_any_scale() {
    struct Tiled {
        scale: f64,
        angle: f64,
    }
    impl Picture for Tiled {
        fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>) {
            ground(p);
            p.push_blend_layer(Mix::Overlay.into(), 0.8);
            let tile = paint::Image {
                image: images[0].source.clone(),
                sampler: ImageSampler {
                    x_extend: Extend::Repeat,
                    y_extend: Extend::Repeat,
                    // With `Low` the backends choose other texels at scales below 1.
                    quality: ImageQuality::Medium,
                    alpha: 1.0,
                },
            };
            p.set_paint(tile.into());
            let turned = Affine::rotate(self.angle) * Affine::scale(self.scale);
            p.set_paint_transform(Affine::translate((30.0, 30.0)) * turned);
            p.fill_path(&round(Rect::new(30.0, 30.0, 210.0, 170.0), 20.0));
            p.reset_paint_transform();
            p.pop_layer();
        }
        fn images(&self) -> Vec<(u32, u32, Vec<u8>)> {
            let mut noise = 0x9e37_79b9_u32;
            let mut grain = || {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                [(noise >> 24) as u8; 4]
            };
            vec![(64, 64, (0..64 * 64).flat_map(|_| grain()).collect())]
        }
    }
    for (scale, angle) in [(1.0, 0.0), (0.5, 0.0), (1.7, 0.0), (1.3, 0.4)] {
        let name = format!("tile-{scale}-{angle}");
        both(&name, &Tiled { scale, angle }, SIZE, PARITY);
    }
}
