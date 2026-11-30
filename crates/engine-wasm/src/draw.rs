//! Board drawing for any Vello backend: per placed frame the viewer backdrop (white
//! box with the same soft drop shadow the Canvas2D board draws), then the scene through
//! the shared encoder with culling and zoom-dependent level of detail (Task 29 P0).
use crate::model::Model;
use crate::text_policy::{TextLarge, TextPolicy, TextSmall};
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect, Shape, Vec2};
use fagent_paint_vello::vello_common::peniko::Color;
use fagent_paint_vello::{
    band_scale, encode_prepared, EncodeOptions, Large, Painter, Shadows, Small, StandIn, TextLod,
};
use serde::Serialize;

/// Node collapse is off at and above this device scale, so 100%-ish zooms stay exact.
pub const LOD_GATE_SCALE: f64 = 0.5;
/// Bands below the gate over which the collapse threshold ramps up to its full value.
pub const LOD_RAMP_BANDS: i32 = 4;

/// Camera and level-of-detail policy for one frame of output, in device px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Device px per scene px (zoom × devicePixelRatio).
    pub scale: f64,
    pub tx: f64,
    pub ty: f64,
    pub width: f64,
    pub height: f64,
    /// Text whose font size is below this many device px is drawn as bars.
    pub greek_below_px: f64,
    /// Below this device scale shadows use Vello's analytic blurred rect instead of
    /// the filter layer (P0: indistinguishable when small, ~2–14 ms cheaper per board).
    pub analytic_shadows_below: f64,
    /// The viewer's white frame box with its drop shadow; off for exact scene captures
    /// (parity), which compare against a transparent Canvas2D reference.
    pub backdrop: bool,
    /// Node level of detail (`set_lod`): subtrees below this many device px are drawn
    /// as stand-ins at device scales under [`LOD_GATE_SCALE`], and clips that cannot cut
    /// are skipped at every scale; 0 = off (the default; export and parity keep it 0).
    pub collapse_below_px: f64,
    /// Stand-in color; the own-fill variant only for comparison images (bench).
    pub stand_in: StandIn,
    /// Experiment only (bench): skip clips that cannot cut with LOD off too, export
    /// views included. Not byte-identical, so the viewer ties elision to LOD being on.
    pub elide_clips_always: bool,
    /// Text level of detail (`set_text_lod`, debug flag only): applies below
    /// [`LOD_GATE_SCALE`] and, with `while_moving`, only while `moving`; default = off.
    pub text: TextPolicy,
    /// The camera is in a gesture (`set_camera_moving`).
    pub moving: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.0,
            tx: 0.0,
            ty: 0.0,
            width: 1.0,
            height: 1.0,
            greek_below_px: 4.0,
            analytic_shadows_below: 0.5,
            backdrop: true,
            collapse_below_px: 0.0,
            stand_in: StandIn::Coverage,
            elide_clips_always: false,
            text: TextPolicy::default(),
            moving: false,
        }
    }
}

impl View {
    pub fn camera(&self) -> Affine {
        Affine::translate((self.tx, self.ty)) * Affine::scale(self.scale)
    }

    fn device(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Node level of detail is on: `set_lod(n)` with a finite n > 0 (the viewer's
    /// presets other than "off"). Export and parity call `set_lod(0)`.
    pub fn lod_on(&self) -> bool {
        self.collapse_below_px > 0.0 && self.collapse_below_px.is_finite()
    }

    /// The collapse threshold and decision scale for this draw, `(0, 0)` when off.
    ///
    /// Policy (Task 52): the device scale is quantized down to a power of √2 (its
    /// band), and the decision uses the band's scale, so a subtree changes level only
    /// when the band changes. Nothing collapses at [`LOD_GATE_SCALE`] and above; in the
    /// [`LOD_RAMP_BANDS`] bands just below it the threshold halves per band towards the
    /// gate (for 32 px: 32 → 16 → 8 → 4), so nothing pops when the gate is crossed.
    pub fn lod(&self) -> (f64, f64) {
        if !self.lod_on() || !(self.scale > 0.0 && self.scale < LOD_GATE_SCALE) {
            return (0.0, 0.0);
        }
        let band = (2.0 * self.scale.log2()).floor();
        let gate = (2.0 * LOD_GATE_SCALE.log2()).round();
        // At least 1: the first band below the gate.
        let below = (gate - band).max(1.0);
        let ramp = (f64::from(LOD_RAMP_BANDS) - below).max(0.0);
        (
            self.collapse_below_px * 0.5f64.powf(ramp),
            2f64.powf(band / 2.0),
        )
    }

    /// The text policy applies to this draw: it is not the default, the device scale is
    /// under [`LOD_GATE_SCALE`], and the camera moves if the policy asks for that.
    pub fn text_applies(&self) -> bool {
        !self.text.is_off()
            && self.scale > 0.0
            && self.scale < LOD_GATE_SCALE
            && (!self.text.while_moving || self.moving)
    }

    /// GPU glyph atlas ppem snap step in octaves for this draw (0 = exact ppem).
    pub fn atlas_ppem_step(&self) -> f64 {
        if self.text_applies() {
            self.text.atlas_ppem_step
        } else {
            0.0
        }
    }

    /// The greeking threshold and encoder text options for this draw: the view's own
    /// threshold and [`TextLod::OFF`] unless [`View::text_applies`].
    ///
    /// While the policy applies the threshold is `max(belowPx, greek_below_px)`: a policy
    /// only greeks more than the view does (a `?greekBelowPx=` row keeps its own threshold
    /// as the floor), so below the gate text never shows more detail than the default path
    /// shows at the gate, and a band decision with any `belowPx` changes only towards
    /// detail across it. Status echoes the requested `belowPx`. Known prototype limit:
    /// word bars still turn into line bars at the gate (the default path draws line bars).
    pub fn text_lod(&self) -> (f64, TextLod) {
        if !self.text_applies() {
            return (self.greek_below_px, TextLod::OFF);
        }
        let band = band_scale(self.scale);
        let lod = TextLod {
            small: match self.text.small {
                TextSmall::Bars => Small::Bars,
                TextSmall::Words => Small::WordBars,
            },
            large: match self.text.large {
                TextLarge::Outlines => Large::Outlines,
                TextLarge::BandGlyphs => Large::BandGlyphs { band_scale: band },
                TextLarge::LinePaths => Large::LinePaths,
                // Without a step it is plain outlines.
                TextLarge::SnappedOutlines if self.text.atlas_ppem_step > 0.0 => {
                    Large::SnappedOutlines {
                        ppem_step: self.text.atlas_ppem_step,
                    }
                }
                TextLarge::SnappedOutlines => Large::Outlines,
            },
            decision_scale: if self.text.band { band } else { 0.0 },
        };
        (self.text.below_px.max(self.greek_below_px), lod)
    }

    pub fn shadows(&self) -> Shadows {
        if self.scale < self.analytic_shadows_below {
            Shadows::Analytic
        } else {
            Shadows::Filter
        }
    }

    /// The encoder options for this view. Collapse follows [`View::lod`] (gated at
    /// [`LOD_GATE_SCALE`]); clip elision follows LOD being on, at every scale (user
    /// decision, 2026-11-30: not byte-identical, so never with LOD off).
    pub fn options(&self) -> EncodeOptions {
        let (collapse_below_px, lod_scale) = self.lod();
        let (greek_below_px, text) = self.text_lod();
        EncodeOptions {
            shadows: self.shadows(),
            viewport: Some(self.device()),
            greek_below_px,
            collapse_below_px,
            lod_scale,
            stand_in: self.stand_in,
            elide_clips: self.lod_on() || self.elide_clips_always,
            text,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DrawStats {
    pub frames: usize,
    pub culled_frames: usize,
    /// Nodes the encoder tested (hidden, culled, collapsed and drawn ones).
    pub visited: usize,
    pub nodes: usize,
    pub glyphs: usize,
    pub layers: usize,
    pub culled: usize,
    pub greeked: usize,
    /// Subtrees drawn as their level-of-detail stand-in.
    pub collapsed: usize,
    pub analytic_shadows: bool,
}

const BACKDROP_SHADOW: Color = Color::from_rgba8(29, 36, 51, 31); // #1d2433 at 0.12
const BACKDROP_BLUR_SIGMA: f64 = 10.0; // Konva shadowBlur 20
const BACKDROP_OFFSET_Y: f64 = 5.0;

/// Records every placed frame of `model` into `p`.
pub fn draw<P: Painter>(p: &mut P, model: &mut Model, view: &View) -> DrawStats {
    let camera = view.camera();
    let device = view.device();
    let options = view.options();
    // Under LOD a backdrop shadow blurred by less than half a device px is not drawn.
    let backdrop_shadow = !view.lod_on() || BACKDROP_BLUR_SIGMA * view.scale >= 0.5;
    let mut stats = DrawStats {
        analytic_shadows: options.shadows == Shadows::Analytic,
        ..DrawStats::default()
    };
    let (frames, paint) = model.frames_and_paint();
    for frame in frames {
        let place = &frame.placement;
        let at = camera * Affine::translate((place.x, place.y));
        let backdrop = Rect::new(0.0, 0.0, place.width, place.height);
        let reach = 3.0 * BACKDROP_BLUR_SIGMA + 1.0;
        let mut extent = backdrop
            .inflate(reach, reach)
            .union(backdrop + Vec2::new(0.0, BACKDROP_OFFSET_Y));
        if let Some(scene) = frame.prepared.extent() {
            extent = extent.union(scene);
        }
        let shown = at.transform_rect_bbox(extent);
        if shown.x1 <= device.x0
            || shown.x0 >= device.x1
            || shown.y1 <= device.y0
            || shown.y0 >= device.y1
        {
            stats.culled_frames += 1;
            continue;
        }
        stats.frames += 1;
        if view.backdrop {
            p.set_transform(at);
            if backdrop_shadow {
                let source = backdrop + Vec2::new(0.0, BACKDROP_OFFSET_Y);
                p.set_paint(BACKDROP_SHADOW.into());
                p.fill_blurred_rounded_rect_in(
                    &source.inflate(reach, reach).to_path(0.1),
                    &source,
                    0.0,
                    BACKDROP_BLUR_SIGMA as f32,
                    false,
                );
            }
            p.set_paint(Color::WHITE.into());
            p.fill_rect(&backdrop);
        }
        let s = encode_prepared(p, &frame.scene, &frame.prepared, paint, at, options);
        stats.visited += s.visited;
        stats.collapsed += s.collapsed;
        stats.nodes += s.nodes;
        stats.glyphs += s.glyphs;
        stats.layers += s.layers;
        stats.culled += s.culled;
        stats.greeked += s.greeked;
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lod(px: f64, scale: f64) -> (f64, f64) {
        View {
            scale,
            collapse_below_px: px,
            ..View::default()
        }
        .lod()
    }

    #[test]
    fn lod_is_off_by_default_at_the_gate_and_for_bad_values() {
        assert_eq!(View::default().lod(), (0.0, 0.0));
        assert_eq!(lod(32.0, 0.5), (0.0, 0.0));
        assert_eq!(lod(32.0, 2.0), (0.0, 0.0));
        assert_eq!(lod(f64::NAN, 0.1), (0.0, 0.0));
        assert_eq!(lod(f64::INFINITY, 0.1), (0.0, 0.0));
        assert_eq!(lod(-4.0, 0.1), (0.0, 0.0));
        assert_eq!(lod(32.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn clips_are_elided_at_every_scale_with_lod_on_and_never_with_lod_off() {
        for i in 0..300 {
            let scale = 0.005 * (4.0f64 / 0.005).powf(f64::from(i) / 299.0);
            for px in [0.0, -4.0, f64::NAN, f64::INFINITY] {
                let off = View {
                    scale,
                    collapse_below_px: px,
                    ..View::default()
                }
                .options();
                assert!(!off.elide_clips, "{scale} {px}");
                assert_eq!(off.collapse_below_px, 0.0, "{scale} {px}");
            }
            let on = View {
                scale,
                collapse_below_px: 32.0,
                ..View::default()
            }
            .options();
            assert!(on.elide_clips, "{scale}");
            // Collapse keeps its gate.
            assert_eq!(
                on.collapse_below_px > 0.0,
                scale < LOD_GATE_SCALE,
                "{scale}"
            );
        }
    }

    #[test]
    fn the_atlas_ppem_step_reaches_the_painter_only_while_the_policy_applies() {
        let policy = |json: &str| TextPolicy::parse(json).unwrap();
        let step = |text: TextPolicy, scale: f64, moving: bool| {
            View {
                scale,
                text,
                moving,
                ..View::default()
            }
            .atlas_ppem_step()
        };
        let b = policy(r#"{"atlasPpemStep":0.125}"#);
        let f = policy(r#"{"atlasPpemStep":0.25,"whileMoving":true}"#);
        assert_eq!(View::default().atlas_ppem_step(), 0.0);
        assert_eq!(step(TextPolicy::default(), 0.3, true), 0.0);
        assert_eq!(step(b, 0.3, false), 0.125);
        assert_eq!(step(b, 0.5, false), 0.0);
        assert_eq!(step(b, 2.0, true), 0.0);
        assert_eq!(step(f, 0.3, false), 0.0);
        assert_eq!(step(f, 0.3, true), 0.25);
        // The native proxy draws snapped outlines with the same step; none without one.
        let snap = policy(r#"{"large":"snappedOutlines","atlasPpemStep":0.25}"#);
        let v = View {
            scale: 0.3,
            text: snap,
            ..View::default()
        };
        assert_eq!(
            v.options().text.large,
            Large::SnappedOutlines { ppem_step: 0.25 }
        );
        let v = View {
            text: policy(r#"{"large":"snappedOutlines"}"#),
            ..v
        };
        assert_eq!(v.options().text.large, Large::Outlines);
    }

    #[test]
    fn decisions_use_the_band_scale_and_ramp_down_towards_the_gate() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        // Bands just below the gate: 0.354, 0.25, 0.177, then the full threshold.
        let (px, band) = lod(32.0, 0.49);
        assert_eq!(px, 4.0);
        assert!((band - 0.5 * half).abs() < 1e-12, "{band}");
        assert_eq!(lod(32.0, 0.3).0, 8.0);
        assert_eq!(lod(32.0, 0.2).0, 16.0);
        assert_eq!(lod(32.0, 0.15).0, 32.0);
        assert_eq!(lod(32.0, 0.013).0, 32.0);
        // Within one band the decision scale does not change.
        assert_eq!(lod(32.0, 0.0130).1, lod(32.0, 0.0138).1);
        assert!(lod(32.0, 0.013).1 <= 0.013);
        // The scene-px threshold (px / band) only shrinks while zooming in.
        let mut last = f64::INFINITY;
        for i in 0..300 {
            let scale = 0.005 * (0.5f64 / 0.005).powf(f64::from(i) / 300.0);
            let (px, band) = lod(32.0, scale);
            let scene = if px > 0.0 { px / band } else { 0.0 };
            assert!(scene <= last, "{scale}: {scene} > {last}");
            last = scene;
        }
    }
}
