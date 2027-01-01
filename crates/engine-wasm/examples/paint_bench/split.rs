//! `--split` (Task 52 phase 0): where a Fit draw's encode time goes. The same `draw` runs
//! through four painters, interleaved per run so drift hits every variant alike:
//!
//! - `walk`: a counting null painter (the encoder's tree walk, culling, cache lookups,
//!   per-draw geometry and glyph outlines; Vello does nothing);
//! - `no_layers`: `vello_cpu` with every clip, opacity and filter layer dropped;
//! - `no_clip`: `vello_cpu` with clip layers dropped (opacity and filter layers kept);
//! - `full`: `vello_cpu` as the viewer draws (flatten + strips + coarse per path, layers).
//!
//! Derived: strips = no_clip − walk (path flattening and strip generation of everything but
//! clip layers, plus opacity/filter layers), clip layers = full − no_clip (clip paths' own
//! strips and the layer bookkeeping). `flush`/`render` (fine rasterization) is not part of
//! encode and is reported by the normal bench. A dropped clip changes nothing else the
//! encoder does, so walk costs stay equal across variants.
use crate::board::{self, ms, DEVICE};
use fagent_engine_wasm::{draw, DrawStats, Model, View};
use fagent_paint_vello::vello_common::blurred_rounded_rect::BlurredCorners;
use fagent_paint_vello::vello_common::filter_effects::Filter;
use fagent_paint_vello::vello_common::kurbo::{Affine, BezPath, Rect};
use fagent_paint_vello::vello_common::paint::PaintType;
use fagent_paint_vello::vello_common::peniko::{BlendMode, Fill};
use fagent_paint_vello::Painter;
use sha2::{Digest, Sha256};
use std::time::Instant;
use vello_cpu::RenderContext;

/// What the encoder asked for in one draw (the null painter's counters).
#[derive(Default)]
struct Counts {
    paths: usize,
    path_elements: usize,
    rects: usize,
    blurred: usize,
    clip_layers: usize,
    opacity_layers: usize,
    blend_layers: usize,
    filter_layers: usize,
}

/// Records nothing; counts calls and path elements (so path building is not optimized out).
#[derive(Default)]
struct Null(Counts);

impl Painter for Null {
    fn set_transform(&mut self, _: Affine) {}
    fn set_paint(&mut self, _: PaintType) {}
    fn set_paint_transform(&mut self, _: Affine) {}
    fn reset_paint_transform(&mut self) {}
    fn set_fill_rule(&mut self, _: Fill) {}
    fn fill_path(&mut self, path: &BezPath) {
        self.0.paths += 1;
        self.0.path_elements += path.elements().len();
    }
    fn fill_rect(&mut self, _: &Rect) {
        self.0.rects += 1;
    }
    fn fill_blurred_rounded_rect_in(
        &mut self,
        path: &BezPath,
        _: &Rect,
        _: BlurredCorners,
        _: f32,
        _: bool,
    ) {
        self.0.blurred += 1;
        self.0.path_elements += path.elements().len();
    }
    fn push_clip_layer(&mut self, path: &BezPath) {
        self.0.clip_layers += 1;
        self.0.path_elements += path.elements().len();
    }
    fn push_opacity_layer(&mut self, _: f32) {
        self.0.opacity_layers += 1;
    }
    fn push_blend_layer(&mut self, _: BlendMode, _: f32) {
        self.0.blend_layers += 1;
    }
    fn push_filter_layer(&mut self, _: Filter) {
        self.0.filter_layers += 1;
    }
    fn push_faint_filter_layer(&mut self, _: Filter, _: f32) {
        self.0.filter_layers += 1;
    }
    fn pop_layer(&mut self) {}
}

/// `vello_cpu` with clip layers (and with `all`, every layer) dropped, pops matched.
struct Dropping<'a> {
    ctx: &'a mut RenderContext,
    all: bool,
    /// Per open layer: was it forwarded to `ctx`.
    open: Vec<bool>,
}

impl Painter for Dropping<'_> {
    fn set_transform(&mut self, t: Affine) {
        Painter::set_transform(&mut *self.ctx, t);
    }
    fn set_paint(&mut self, paint: PaintType) {
        Painter::set_paint(&mut *self.ctx, paint);
    }
    fn set_paint_transform(&mut self, t: Affine) {
        Painter::set_paint_transform(&mut *self.ctx, t);
    }
    fn reset_paint_transform(&mut self) {
        Painter::reset_paint_transform(&mut *self.ctx);
    }
    fn set_fill_rule(&mut self, rule: Fill) {
        Painter::set_fill_rule(&mut *self.ctx, rule);
    }
    fn fill_path(&mut self, path: &BezPath) {
        Painter::fill_path(&mut *self.ctx, path);
    }
    fn fill_rect(&mut self, rect: &Rect) {
        Painter::fill_rect(&mut *self.ctx, rect);
    }
    fn fill_blurred_rounded_rect_in(
        &mut self,
        p: &BezPath,
        r: &Rect,
        rad: BlurredCorners,
        s: f32,
        i: bool,
    ) {
        Painter::fill_blurred_rounded_rect_in(&mut *self.ctx, p, r, rad, s, i);
    }
    fn push_clip_layer(&mut self, _: &BezPath) {
        self.open.push(false);
    }
    fn push_opacity_layer(&mut self, opacity: f32) {
        self.open.push(!self.all);
        if !self.all {
            Painter::push_opacity_layer(&mut *self.ctx, opacity);
        }
    }
    fn push_blend_layer(&mut self, blend: BlendMode, opacity: f32) {
        self.open.push(!self.all);
        if !self.all {
            Painter::push_blend_layer(&mut *self.ctx, blend, opacity);
        }
    }
    fn push_filter_layer(&mut self, filter: Filter) {
        self.open.push(!self.all);
        if !self.all {
            Painter::push_filter_layer(&mut *self.ctx, filter);
        }
    }
    fn push_faint_filter_layer(&mut self, filter: Filter, opacity: f32) {
        self.open.push(!self.all);
        if !self.all {
            Painter::push_faint_filter_layer(&mut *self.ctx, filter, opacity);
        }
    }
    fn pop_layer(&mut self) {
        if self.open.pop().expect("balanced layers") {
            Painter::pop_layer(&mut *self.ctx);
        }
    }
}

#[derive(Clone, Copy)]
enum Variant {
    Walk,
    NoLayers,
    NoClip,
    Full,
}

const VARIANTS: [(Variant, &str); 4] = [
    (Variant::Walk, "walk"),
    (Variant::NoLayers, "no_layers"),
    (Variant::NoClip, "no_clip"),
    (Variant::Full, "full"),
];

/// One draw through `variant`; returns the encode ms.
fn once(ctx: &mut RenderContext, model: &mut Model, view: &View, variant: Variant) -> f64 {
    ctx.reset();
    let t = Instant::now();
    match variant {
        Variant::Walk => {
            let mut null = Null::default();
            draw(&mut null, model, view);
            std::hint::black_box(&null.0);
        }
        Variant::NoLayers | Variant::NoClip => {
            let all = matches!(variant, Variant::NoLayers);
            let mut p = Dropping {
                ctx,
                all,
                open: Vec::new(),
            };
            draw(&mut p, model, view);
            assert!(p.open.is_empty(), "unbalanced layers");
        }
        Variant::Full => {
            draw(ctx, model, view);
        }
    }
    ms(t)
}

/// p50 and p95 (nearest rank) of `samples`.
pub fn quantiles(samples: &[f64]) -> (f64, f64) {
    let mut s = samples.to_vec();
    s.sort_by(f64::total_cmp);
    let rank = |q: f64| s[((q * s.len() as f64).ceil() as usize).clamp(1, s.len()) - 1];
    (rank(0.5), rank(0.95))
}

fn stats_line(name: &str, view: &View, stats: &DrawStats, counts: &Counts) {
    println!(
        "info split_{name} scale={:.4} lod_px={} frames={} visited={} nodes={} collapsed={} \
         layers={} greeked={} glyphs={} paths={} path_elements={} rects={} blurred={} \
         clip_layers={} opacity_layers={} filter_layers={}",
        view.scale,
        view.collapse_below_px,
        stats.frames,
        stats.visited,
        stats.nodes,
        stats.collapsed,
        stats.layers,
        stats.greeked,
        stats.glyphs,
        counts.paths,
        counts.path_elements,
        counts.rects,
        counts.blurred,
        counts.clip_layers,
        counts.opacity_layers,
        counts.filter_layers
    );
}

/// The split at Fit (all frames in view), `runs` interleaved rounds after one warm-up.
pub fn run(model: &mut Model, runs: usize, lod: board::Lod) {
    let view = lod.apply(board::fit_all(model));
    // One context per variant, so a variant never starts from another one's buffers.
    let mut ctxs: Vec<RenderContext> = VARIANTS
        .iter()
        .map(|_| RenderContext::new(DEVICE.0, DEVICE.1))
        .collect();
    // Warm-up: builds `Prepared`'s lazy paths and the glyph caches, prints what is drawn.
    let mut null = Null::default();
    let stats = draw(&mut null, model, &view);
    stats_line("fit_all", &view, &stats, &null.0);
    for (k, (variant, _)) in VARIANTS.iter().enumerate() {
        once(&mut ctxs[k], model, &view, *variant);
    }
    // The full variant renders the same pixels as the normal bench's `fit_all`.
    let full = ctxs.last_mut().expect("full variant");
    once(full, model, &view, Variant::Full);
    let mut res = vello_cpu::Resources::new();
    let (_, rgba) = board::render(full, &mut res);
    let hash: String = Sha256::new_with_prefix(&rgba)
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    println!("sha256 fit_all {hash}");
    let mut samples = vec![Vec::with_capacity(runs); VARIANTS.len()];
    for _ in 0..runs {
        for (k, (variant, _)) in VARIANTS.iter().enumerate() {
            samples[k].push(once(&mut ctxs[k], model, &view, *variant));
        }
    }
    let mut p50 = [0.0; 4];
    for (k, (_, name)) in VARIANTS.iter().enumerate() {
        let (median, p95) = quantiles(&samples[k]);
        p50[k] = median;
        println!(
            "metric split_{name} p50_ms={median:.2} p95_ms={p95:.2} runs={}",
            samples[k].len()
        );
    }
    let [walk, no_layers, no_clip, full] = p50;
    let share = |v: f64| 100.0 * v / full;
    println!(
        "info split_fit_all walk_ms={walk:.2} strips_ms={:.2} clip_layers_ms={:.2} \
         other_layers_ms={:.2} full_ms={full:.2} walk_pct={:.0} strips_pct={:.0} \
         clip_layers_pct={:.0}",
        no_clip - walk,
        full - no_clip,
        no_clip - no_layers,
        share(walk),
        share(no_clip - walk),
        share(full - no_clip)
    );
}
