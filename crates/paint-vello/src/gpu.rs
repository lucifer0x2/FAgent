//! `vello_gpu` painter with access to the renderer resources, so text can go
//! through Vello's glyph pipeline (`Scene::glyph_run`, optionally its experimental
//! glyph atlas) instead of one filled outline path per glyph.
use crate::painter::{GlyphRun, Painter};
use crate::text_lod::snap_ppem;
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
        let glyphs = run.glyphs.iter().map(|g| glifo::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        let builder = self
            .scene
            .glyph_run(self.resources, run.font)
            .hint(false)
            // The original size's instance: the snap scales the shape, not the design.
            .normalized_coords(run.coords)
            .atlas_cache(self.text == GpuText::Atlas);
        let builder = match snapped_size(run.size, run.transform, self.ppem_step) {
            Some((size, glyph_transform)) => {
                builder.font_size(size).glyph_transform(glyph_transform)
            }
            None => builder.font_size(run.size),
        };
        // Errors only report glyphs that rendered blank; the rest are drawn.
        let _ = builder.fill_glyphs(glyphs);
        true
    }
}

/// The run's device ppem (`size × sqrt(|det|)` of `transform`) snapped to `step` octaves
/// ([`crate::snap_ppem`]), as glifo's font size and per-glyph transform: the font size is
/// the snapped ppem `q` and the glyph transform removes the run transform's scale, so the
/// size glifo keys its atlas on (`font_size × transform scale`, f32) is exactly `q`'s f32
/// bits for every scale whose ppem snaps to `q`. Glyph positions stay those of `transform`
/// (glifo positions glyphs with the run transform only), so each glyph scales about its
/// origin by at most ±`step / 2` octave. A ppem already on the grid goes the same way (glifo
/// would round `size × scale` differently). None (draw at `size`) when `step` is 0 (off)
/// or anything is degenerate.
fn snapped_size(size: f32, transform: Affine, step: f32) -> Option<(f32, Affine)> {
    if step.is_nan() || step <= 0.0 {
        return None;
    }
    let scale = transform.determinant().abs().sqrt();
    let ppem = f64::from(size) * scale;
    let q = snap_ppem(ppem, f64::from(step));
    let size = q as f32;
    (scale > 0.0 && scale.is_finite() && size > 0.0 && size.is_finite())
        .then(|| (size, Affine::scale(scale.recip())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// glifo's atlas size for a run (`prepare_glyph_run`, no hinting): with a positive
    /// uniform scale and no skew in `transform × glyph_transform` it is `font_size × d`
    /// in f32, else `font_size`.
    fn glifo_size(font_size: f32, transform: Affine, glyph_transform: Affine) -> f32 {
        let [a, b, c, d, _, _] = (transform * glyph_transform).as_coeffs();
        if (a - d).abs() <= 1.0 / 4096.0 && a > 0.0 && d > 0.0 && b == 0.0 && c == 0.0 {
            font_size * d as f32
        } else {
            font_size
        }
    }

    fn drawn_size(size: f32, transform: Affine, step: f32) -> f32 {
        match snapped_size(size, transform, step) {
            Some((s, g)) => glifo_size(s, transform, g),
            None => glifo_size(size, transform, Affine::IDENTITY),
        }
    }

    #[test]
    fn every_scale_in_a_snap_bucket_hands_glifo_the_same_size_bits() {
        let t = Affine::translate((12.0, 30.0)) * Affine::scale(0.45);
        // Off or degenerate: drawn as before, at the run's size.
        assert_eq!(snapped_size(14.0, t, 0.0), None);
        assert_eq!(snapped_size(14.0, Affine::scale(0.0), 0.25), None);
        // A ppem already on the grid takes the same path.
        assert_eq!(
            snapped_size(8.0, Affine::scale(1.0), 0.25),
            Some((8.0, Affine::IDENTITY))
        );
        // The translation does not matter.
        assert_eq!(
            snapped_size(14.0, t, 0.25),
            snapped_size(14.0, Affine::scale(0.45), 0.25)
        );
        // The review's example: 0.55 and 0.58 both snap 14 px to 8 ppem.
        let q = drawn_size(14.0, Affine::scale(0.55), 0.25);
        assert_eq!(q.to_bits(), 8f32.to_bits());
        assert_eq!(
            drawn_size(14.0, Affine::scale(0.58), 0.25).to_bits(),
            q.to_bits()
        );
        for step in [0.125f32, 0.25] {
            for size in [9.0f32, 11.0, 13.0, 14.0, 16.0, 17.5, 24.0] {
                for bucket in [-24, -17, -9, -4, 0, 3] {
                    // The bucket's ppem `q` and 400 scales across it, edges excluded.
                    let q = (f64::from(bucket) * f64::from(step)).exp2();
                    let mut bits = None;
                    for i in 1..400 {
                        let f = (f64::from(i) / 400.0 - 0.5) * 0.999;
                        let scale = q * (f * f64::from(step)).exp2() / f64::from(size);
                        let t = Affine::translate((3.25, -7.5)) * Affine::scale(scale);
                        let drawn = drawn_size(size, t, step);
                        assert_eq!(
                            *bits.get_or_insert(drawn.to_bits()),
                            drawn.to_bits(),
                            "{step} {size} {bucket} {scale}: {drawn}"
                        );
                        assert_eq!(drawn, q as f32, "{step} {size} {scale}");
                        // Shapes scale by at most half a step; positions keep `t`.
                        let k = f64::from(drawn) / (f64::from(size) * scale);
                        assert!(k.log2().abs() <= f64::from(step) / 2.0 + 1e-6);
                    }
                }
            }
        }
        // A non-uniform transform: glifo keeps `font_size` (`q`) and the glyph transform
        // makes the device ppem `q`.
        let t = Affine::scale_non_uniform(0.5, 0.32);
        let (s, g) = snapped_size(10.0, t, 0.25).unwrap();
        let ppem = f64::from(s) * (t * g).determinant().abs().sqrt();
        assert!(
            (ppem / snap_ppem(10.0 * 0.4, 0.25) - 1.0).abs() < 1e-6,
            "{ppem}"
        );
    }
}
