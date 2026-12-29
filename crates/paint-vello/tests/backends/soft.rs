//! A blurred picture has nothing finer than its blur, so it can be made small, once, on the CPU
//! and drawn as an image at every zoom. Task 65 blurs layers and backdrops this way: a filter layer
//! for each would be made again in every frame, and at a far zoom be larger than a texture can be.
use crate::means::{blur, fill, ground, rgba, round};
use crate::support::{both, cpu, Picture, PARITY};
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect};
use fagent_paint_vello::vello_common::paint;
use fagent_paint_vello::vello_common::peniko::{Extend, ImageQuality, ImageSampler};
use fagent_paint_vello::{Image, Painter};

/// Pixels of the small picture for one standard deviation.
const FINENESS: f64 = 3.0;
/// Drawing it as an image blurs it by this much more, in pixels² of variance.
const SPREAD: f64 = 0.25;
const PANEL: Rect = Rect::new(40.0, 30.0, 200.0, 150.0);

#[derive(Clone, Copy)]
struct Soft {
    sigma: f64,
    /// Device pixels per px.
    zoom: f64,
    /// What is behind the panel, or a layer that is itself blurred.
    backdrop: bool,
    /// Through a small picture, or through the filter at this zoom.
    small: bool,
}

impl Soft {
    fn area(&self) -> Rect {
        PANEL.inflate(3.0 * self.sigma + 1.0, 3.0 * self.sigma + 1.0)
    }

    fn sharp<P: Painter>(&self, p: &mut P) {
        if self.backdrop {
            return ground(p);
        }
        p.set_paint(rgba(0x7a2a_d0ff).into());
        p.fill_path(&round(PANEL, 12.0));
        fill(p, Rect::new(80.0, 60.0, 90.0, 140.0), rgba(0xffcc_00ff));
    }
}

/// The small picture of a [`Soft`].
struct Small(Soft);

impl Small {
    fn scale(&self) -> f64 {
        FINENESS / self.0.sigma
    }
}

impl Picture for Small {
    fn draw<P: Painter>(&self, p: &mut P, _: Vec<Image>) {
        let area = self.0.area();
        let origin = Affine::translate((-area.x0, -area.y0));
        p.set_transform(Affine::scale(self.scale()) * origin);
        let sharper = (1.0 - SPREAD / (FINENESS * FINENESS)).sqrt();
        p.push_filter_layer(blur(self.0.sigma * sharper));
        self.0.sharp(p);
        p.pop_layer();
    }
}

impl Picture for Soft {
    fn images(&self) -> Vec<(u32, u32, Vec<u8>)> {
        if !self.small {
            return Vec::new();
        }
        let (small, area) = (Small(*self), self.area());
        let side = |length: f64| (length * small.scale()).ceil() as u16;
        let made = cpu(&small, (side(area.width()), side(area.height())));
        vec![(made.width, made.height, made.rgba)]
    }

    fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>) {
        p.set_transform(Affine::scale(self.zoom));
        if self.backdrop {
            p.push_clip_layer(&round(PANEL, 16.0));
        }
        if let Some(image) = images.first() {
            let small = paint::Image {
                image: image.source.clone(),
                sampler: ImageSampler {
                    x_extend: Extend::Pad,
                    y_extend: Extend::Pad,
                    quality: ImageQuality::Medium,
                    alpha: 1.0,
                },
            };
            let area = self.area();
            let grown = Affine::scale(1.0 / Small(*self).scale());
            p.set_paint_transform(Affine::translate((area.x0, area.y0)) * grown);
            fill(p, area, small);
            p.reset_paint_transform();
        } else {
            p.push_filter_layer(blur(self.sigma));
            self.sharp(p);
            p.pop_layer();
        }
        if self.backdrop {
            p.pop_layer();
        }
    }
}

#[test]
fn a_small_picture_looks_like_the_filter_at_every_zoom() {
    for (backdrop, sigma) in [
        (false, 2.0),
        (false, 8.0),
        (false, 20.0),
        (true, 2.0),
        (true, 20.0),
    ] {
        for zoom in [0.5, 1.0, 2.0, 4.0] {
            if sigma * zoom < 2.0 {
                // Finer than a pixel or two there is no blur to see.
                continue;
            }
            let soft = Soft {
                sigma,
                zoom,
                backdrop,
                small: true,
            };
            let size = ((240.0 * zoom) as u16, (200.0 * zoom) as u16);
            let name = format!("soft-{backdrop}-{sigma}-{zoom}");
            let small = both(&name, &soft, size, PARITY);
            let filter = cpu(
                &Soft {
                    small: false,
                    ..soft
                },
                size,
            );
            let apart = filter.apart(&small);
            assert!(apart.most <= 8, "{name}: {apart:?}");
        }
    }
}
