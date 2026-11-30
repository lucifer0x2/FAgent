//! `vello_gpu` painter with access to the renderer resources, so text can go
//! through Vello's glyph pipeline (`Scene::glyph_run`, optionally its experimental
//! glyph atlas) instead of one filled outline path per glyph.
use crate::painter::{GlyphRun, Painter};
use crate::text_lod::ppem_snap_factor;
use vello_common::filter_effects::Filter;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::Fill;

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
    /// Glyph pipeline modes only (Task 53 prototype B, viewer debug flag): snap each
    /// run's device ppem to this step in octaves ([`crate::snap_ppem`]) so a zoom gesture
    /// reuses atlas entries; 0 = off (exact ppem, today). Outlines ignore it.
    pub ppem_step: f32,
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
        radius: f32,
        std_dev: f32,
        invert: bool,
    ) {
        Painter::fill_blurred_rounded_rect_in(self.scene, path, rect, radius, std_dev, invert);
    }
    fn push_clip_layer(&mut self, path: &BezPath) {
        self.scene.push_clip_layer(path);
    }
    fn push_opacity_layer(&mut self, opacity: f32) {
        self.scene.push_opacity_layer(opacity);
    }
    fn push_filter_layer(&mut self, filter: Filter) {
        self.scene.push_filter_layer(filter);
    }
    fn pop_layer(&mut self) {
        self.scene.pop_layer();
    }
    fn has_glyph_pipeline(&self) -> bool {
        self.text != GpuText::Outlines
    }
    fn fill_glyphs(&mut self, run: &GlyphRun<'_>) -> bool {
        if !self.has_glyph_pipeline() {
            return false;
        }
        self.scene.set_transform(run.transform);
        let size = snapped_font_size(run.size, run.transform, self.ppem_step);
        let glyphs = run.glyphs.iter().map(|g| glifo::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        // Errors only report glyphs that rendered blank; the rest are drawn.
        let _ = self
            .scene
            .glyph_run(self.resources, run.font)
            .font_size(size)
            .hint(false)
            // The original size's instance: the snap scales the shape, not the design.
            .normalized_coords(run.coords)
            .atlas_cache(self.text == GpuText::Atlas)
            .fill_glyphs(glyphs);
        true
    }
}

/// The font size to hand glifo so the run's device ppem (glifo folds the transform's
/// uniform scale into it) lands on the `step` grid: `size · q / ppem`. The transform,
/// glyph positions and variation coordinates stay those of `size`, so positions are
/// exact and each glyph scales about its origin by at most ±`step / 2` octave. `size`
/// unchanged when `step` is 0 (off).
fn snapped_font_size(size: f32, transform: Affine, step: f32) -> f32 {
    if step > 0.0 {
        (f64::from(size) * ppem_snap_factor(f64::from(size), transform, f64::from(step))) as f32
    } else {
        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snapped_font_size_puts_the_device_ppem_on_the_grid() {
        let t = Affine::translate((12.0, 30.0)) * Affine::scale(0.45);
        // Off: the same bits.
        assert_eq!(snapped_font_size(14.0, t, 0.0).to_bits(), 14f32.to_bits());
        // The translation does not matter.
        assert_eq!(
            snapped_font_size(14.0, t, 0.25),
            snapped_font_size(14.0, Affine::scale(0.45), 0.25)
        );
        for step in [0.125f32, 0.25] {
            let q = crate::snap_ppem(14.0 * 0.45, f64::from(step));
            // Draws across one zoom step all hand glifo the same device ppem, `q`.
            let mut last: Option<f64> = None;
            for f in [-0.45, -0.2, 0.0, 0.2, 0.45] {
                let scale = q * (f * f64::from(step)).exp2() / 14.0;
                let size = snapped_font_size(14.0, Affine::scale(scale), step);
                let ppem = f64::from(size) * scale;
                assert!(
                    (ppem / q - 1.0).abs() < 1e-6,
                    "{step} {scale}: {ppem} vs {q}"
                );
                assert!((ppem / (14.0 * scale)).log2().abs() <= f64::from(step) / 2.0 + 1e-6);
                if let Some(prev) = last {
                    assert!((ppem / prev - 1.0).abs() < 1e-6, "{step} {scale}");
                }
                last = Some(ppem);
            }
        }
    }
}
