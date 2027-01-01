//! The drawing surface the encoder writes to. Both Vello backends expose the same
//! sparse-strips recording API, so one encoder serves `vello_cpu` and `vello_gpu`.
use crate::encode::Encoder;
use crate::lines::Lines;
use crate::outlines::Outlines;
use std::sync::Arc;
use vello_common::blurred_rounded_rect::BlurredCorners;
use vello_common::filter_effects::Filter;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{BlendMode, Fill, FontData};

/// One shaped line for a backend glyph pipeline: `transform` maps the line origin
/// (CSS px, y down) to device px; glyph positions are CSS px from that origin.
pub struct GlyphRun<'a> {
    pub font: &'a FontData,
    pub size: f32,
    /// Normalized variation coordinates (F2Dot14 bits) of the sized instance.
    pub coords: &'a [i16],
    pub transform: Affine,
    pub glyphs: &'a [Glyph],
}

/// One shaped glyph, in CSS px relative to the line origin (y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

pub trait Painter {
    fn set_transform(&mut self, transform: Affine);
    fn set_paint(&mut self, paint: PaintType);
    /// Paint space relative to the current transform (gradients, images).
    fn set_paint_transform(&mut self, transform: Affine);
    fn reset_paint_transform(&mut self);
    fn set_fill_rule(&mut self, rule: Fill);
    fn fill_path(&mut self, path: &BezPath);
    fn fill_rect(&mut self, rect: &Rect);
    /// A solid paint with the coverage of a blurred rounded rect, limited to `path`;
    /// `invert` paints `1 - coverage` (inset shadows).
    fn fill_blurred_rounded_rect_in(
        &mut self,
        path: &BezPath,
        rect: &Rect,
        corners: BlurredCorners,
        std_dev: f32,
        invert: bool,
    );
    fn push_clip_layer(&mut self, path: &BezPath);
    /// [`Painter::push_clip_layer`] whose contents are put there at `opacity`. A mode that takes something
    /// away, as in [`Painter::push_blend_layer`], costs as much as the layer around it is large: this ends
    /// it.
    fn push_faint_clip_layer(&mut self, path: &BezPath, _opacity: f32) {
        self.push_clip_layer(path);
    }
    /// Cuts everything drawn until the matching `pop_clip` by `path`, each part on its own:
    /// no layer, so parts that overlap blend at the edge. Not around layers.
    fn push_clip_path(&mut self, path: &BezPath) {
        self.push_clip_layer(path);
    }
    fn pop_clip(&mut self) {
        self.pop_layer();
    }
    fn push_opacity_layer(&mut self, opacity: f32);
    /// Contents until the matching `pop_layer` are one picture, at `opacity`, that `blend` puts on
    /// what the layer around it has so far. A mode that takes something away from what is there,
    /// such as `Compose::DestIn`, needs a layer around it that ends where it does.
    fn push_blend_layer(&mut self, blend: BlendMode, opacity: f32);
    /// [`Painter::push_blend_layer`] with everything in it inside of `path`. It costs as much as that is large,
    /// and without an end as much as the whole picture.
    fn push_blend_layer_in(&mut self, _path: &BezPath, blend: BlendMode, opacity: f32) {
        self.push_blend_layer(blend, opacity);
    }
    /// Contents until the matching `pop_layer` go through `filter` (shadows: Gaussian blur).
    fn push_filter_layer(&mut self, filter: Filter);
    /// [`Painter::push_filter_layer`] whose result is put there at `opacity`.
    fn push_faint_filter_layer(&mut self, filter: Filter, opacity: f32);
    fn pop_layer(&mut self);
    /// Has `encoder` draw all of its nodes. A backend says so itself, though in the same words, so
    /// that its encoder is compiled here and once, not in every crate that draws with it.
    #[doc(hidden)]
    fn encode(&mut self, encoder: &mut Encoder<'_>)
    where
        Self: Sized,
    {
        encoder.whole(self);
    }
    /// Draws `run` with the current paint through the backend's glyph pipeline.
    /// `false` means unsupported: the caller fills glyph outlines itself.
    fn fill_glyphs(&mut self, _run: &GlyphRun<'_>) -> bool {
        false
    }
    /// Fills `lines`, placed by `transform`. Which transform is set afterwards is up to the painter.
    fn fill_lines(&mut self, lines: &Arc<Lines>, transform: Affine) {
        self.set_transform(transform);
        self.fill_path(lines.path());
    }
    /// Fills the outlines of a line whose origin is at `(x, y)` before `camera`, with `scale` CSS
    /// px per font unit. Which transform is set afterwards is up to the painter.
    fn fill_outlines(
        &mut self,
        outlines: &Arc<Outlines>,
        camera: Affine,
        (x, y): (f64, f64),
        scale: f64,
    ) {
        for outline in outlines.iter() {
            // Font units are y-up.
            self.set_transform(
                camera
                    * Affine::translate((x + f64::from(outline.x), y + f64::from(outline.y)))
                    * Affine::scale_non_uniform(scale, -scale),
            );
            self.fill_path(&outline.path);
        }
    }
    /// [`Painter::fill_outlines`] with a paint that is not one color, set beforehand: it runs over all
    /// of them, and its transform is applied before `camera`.
    fn fill_outlines_as_one(
        &mut self,
        outlines: &Arc<Outlines>,
        camera: Affine,
        origin: (f64, f64),
        scale: f64,
    ) {
        self.set_transform(camera);
        self.fill_path(&outlines.joined(origin, scale));
    }
}

macro_rules! vello_painter {
    ($ty:ty $(, $more:item)* $(,)?) => {
        impl Painter for $ty {
            fn set_transform(&mut self, transform: Affine) {
                <$ty>::set_transform(self, transform);
            }
            fn set_paint(&mut self, paint: PaintType) {
                <$ty>::set_paint(self, paint);
            }
            fn set_paint_transform(&mut self, transform: Affine) {
                <$ty>::set_paint_transform(self, transform);
            }
            fn reset_paint_transform(&mut self) {
                <$ty>::reset_paint_transform(self);
            }
            fn set_fill_rule(&mut self, rule: Fill) {
                <$ty>::set_fill_rule(self, rule);
            }
            fn fill_path(&mut self, path: &BezPath) {
                <$ty>::fill_path(self, path);
            }
            fn fill_rect(&mut self, rect: &Rect) {
                <$ty>::fill_rect(self, rect);
            }
            fn fill_blurred_rounded_rect_in(
                &mut self,
                path: &BezPath,
                rect: &Rect,
                corners: BlurredCorners,
                std_dev: f32,
                invert: bool,
            ) {
                <$ty>::fill_blurred_rounded_rect_in(self, path, rect, corners, std_dev, invert);
            }
            fn push_clip_layer(&mut self, path: &BezPath) {
                <$ty>::push_clip_layer(self, path);
            }
            fn push_faint_clip_layer(&mut self, path: &BezPath, opacity: f32) {
                <$ty>::push_layer(self, Some(path), None, Some(opacity), None, None);
            }
            fn push_clip_path(&mut self, path: &BezPath) {
                <$ty>::push_clip_path(self, path);
            }
            fn pop_clip(&mut self) {
                <$ty>::pop_clip(self);
            }
            fn push_opacity_layer(&mut self, opacity: f32) {
                <$ty>::push_opacity_layer(self, opacity);
            }
            fn push_blend_layer(&mut self, blend: BlendMode, opacity: f32) {
                <$ty>::push_layer(self, None, Some(blend), Some(opacity), None, None);
            }
            fn push_blend_layer_in(&mut self, path: &BezPath, blend: BlendMode, opacity: f32) {
                <$ty>::push_layer(self, Some(path), Some(blend), Some(opacity), None, None);
            }
            fn push_filter_layer(&mut self, filter: Filter) {
                <$ty>::push_filter_layer(self, filter);
            }
            fn push_faint_filter_layer(&mut self, filter: Filter, opacity: f32) {
                <$ty>::push_layer(self, None, None, Some(opacity), None, Some(filter));
            }
            fn pop_layer(&mut self) {
                <$ty>::pop_layer(self);
            }
            fn encode(&mut self, encoder: &mut Encoder<'_>) {
                encoder.whole(self);
            }
            $($more)*
        }
    };
}

#[cfg(feature = "cpu")]
vello_painter!(vello_cpu::RenderContext);
#[cfg(feature = "gpu")]
vello_painter!(
    vello_gpu::Scene,
    fn fill_outlines(
        &mut self,
        outlines: &Arc<Outlines>,
        camera: Affine,
        origin: (f64, f64),
        scale: f64,
    ) {
        let run: Arc<dyn vello_gpu::PathRun> = outlines.clone();
        self.fill_path_run(&run, camera, origin.into(), (scale, -scale).into());
    },
    fn fill_lines(&mut self, lines: &Arc<Lines>, transform: Affine) {
        let run: Arc<dyn vello_gpu::PathRun> = lines.clone();
        self.fill_path_run(&run, transform, (0.0, 0.0).into(), (1.0, 1.0).into());
    },
    fn fill_outlines_as_one(
        &mut self,
        outlines: &Arc<Outlines>,
        camera: Affine,
        origin: (f64, f64),
        scale: f64,
    ) {
        // It encodes the paint once for a run.
        Painter::fill_outlines(self, outlines, camera, origin, scale);
    }
);
