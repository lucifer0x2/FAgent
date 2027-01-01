//! `vello_gpu` painter with access to the renderer resources, so text can go
//! through Vello's glyph pipeline (`Scene::glyph_run`, optionally its experimental
//! glyph atlas) instead of one filled outline path per glyph.
use crate::encode::Encoder;
use crate::lines::Lines;
use crate::outlines::Outlines;
use crate::painter::{GlyphRun, Painter};
use std::sync::Arc;
use vello_common::blurred_rounded_rect::BlurredCorners;
use vello_common::filter_effects::Filter;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{BlendMode, Fill};

/// How text glyphs reach the GPU scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GpuText {
    /// Outline paths from the shared shaping run (same code as `vello_cpu`).
    #[default]
    Outlines,
    /// `glyph_run` with outline caching in `vello_gpu::Resources`, no atlas.
    GlyphRun,
    /// `glyph_run` with the glyph atlas: glyphs rasterized once, then drawn as images.
    Atlas,
}

pub struct GpuPainter<'a> {
    pub scene: &'a mut vello_gpu::Scene,
    pub resources: &'a mut vello_gpu::Resources,
    pub text: GpuText,
}

impl Painter for GpuPainter<'_> {
    fn set_transform(&mut self, transform: Affine) {
        self.scene.set_transform(transform);
    }
    fn set_paint(&mut self, paint: PaintType) {
        self.scene.set_paint(paint);
    }
    fn set_paint_transform(&mut self, transform: Affine) {
        self.scene.set_paint_transform(transform);
    }
    fn reset_paint_transform(&mut self) {
        self.scene.reset_paint_transform();
    }
    fn set_fill_rule(&mut self, rule: Fill) {
        self.scene.set_fill_rule(rule);
    }
    fn fill_path(&mut self, path: &BezPath) {
        self.scene.fill_path(path);
    }
    fn fill_rect(&mut self, rect: &Rect) {
        self.scene.fill_rect(rect);
    }
    fn fill_blurred_rounded_rect_in(
        &mut self,
        path: &BezPath,
        rect: &Rect,
        corners: BlurredCorners,
        std_dev: f32,
        invert: bool,
    ) {
        Painter::fill_blurred_rounded_rect_in(self.scene, path, rect, corners, std_dev, invert);
    }
    fn push_clip_layer(&mut self, path: &BezPath) {
        self.scene.push_clip_layer(path);
    }
    fn push_faint_clip_layer(&mut self, path: &BezPath, opacity: f32) {
        Painter::push_faint_clip_layer(self.scene, path, opacity);
    }
    fn push_clip_path(&mut self, path: &BezPath) {
        self.scene.push_clip_path(path);
    }
    fn pop_clip(&mut self) {
        self.scene.pop_clip();
    }
    fn push_opacity_layer(&mut self, opacity: f32) {
        self.scene.push_opacity_layer(opacity);
    }
    fn push_blend_layer(&mut self, blend: BlendMode, opacity: f32) {
        Painter::push_blend_layer(self.scene, blend, opacity);
    }
    fn push_blend_layer_in(&mut self, path: &BezPath, blend: BlendMode, opacity: f32) {
        Painter::push_blend_layer_in(self.scene, path, blend, opacity);
    }
    fn push_filter_layer(&mut self, filter: Filter) {
        self.scene.push_filter_layer(filter);
    }
    fn push_faint_filter_layer(&mut self, filter: Filter, opacity: f32) {
        Painter::push_faint_filter_layer(self.scene, filter, opacity);
    }
    fn pop_layer(&mut self) {
        self.scene.pop_layer();
    }
    fn encode(&mut self, encoder: &mut Encoder<'_>) {
        encoder.whole(self);
    }
    fn fill_glyphs(&mut self, run: &GlyphRun<'_>) -> bool {
        if self.text == GpuText::Outlines {
            return false;
        }
        self.scene.set_transform(run.transform);
        let glyphs = run.glyphs.iter().map(|g| glifo::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        // Errors only report glyphs that rendered blank; the rest are drawn.
        let _ = self
            .scene
            .glyph_run(self.resources, run.font)
            .font_size(run.size)
            .hint(false)
            .normalized_coords(run.coords)
            .atlas_cache(self.text == GpuText::Atlas)
            .fill_glyphs(glyphs);
        true
    }
    fn fill_lines(&mut self, lines: &Arc<Lines>, transform: Affine) {
        Painter::fill_lines(self.scene, lines, transform);
    }
    fn fill_outlines(
        &mut self,
        outlines: &Arc<Outlines>,
        camera: Affine,
        origin: (f64, f64),
        scale: f64,
    ) {
        Painter::fill_outlines(self.scene, outlines, camera, origin, scale);
    }
    fn fill_outlines_as_one(
        &mut self,
        outlines: &Arc<Outlines>,
        camera: Affine,
        origin: (f64, f64),
        scale: f64,
    ) {
        Painter::fill_outlines_as_one(self.scene, outlines, camera, origin, scale);
    }
}
