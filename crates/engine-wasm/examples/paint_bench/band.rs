//! `--band` (Task 53 phase 0): where encode time goes across the zoom bands around the
//! 0.35–0.5 device-scale band. The board is centered at fixed device scales in the
//! 2880 × 1800 device (`--scales a,b,…` overrides [`DEFAULT_SCALES`]), with LOD off and,
//! with `--lod N`, also at N. Per scale and LOD three variants run interleaved per round
//! after one warm-up, as in `split.rs`:
//!
//! - `full`: `vello_cpu` as the viewer draws (glyph outlines included);
//! - `bars`: the same view with every text line greeked (`greek_below_px` = ∞), so text
//!   costs one bar per line;
//! - `walk`: the counting null painter (tree walk, culling, shaping-run and outline cache
//!   lookups; Vello does nothing).
//!
//! Derived: glyph ms = full − bars (glyph outlines' flattening and strips beyond what the
//! bars cost), its share of full, and µs per glyph. Lines per row:
//! `info band_s<scale>_lod<px> …` (what is drawn), `metric band_…_{full,bars,walk} p50_ms=…
//! p95_ms=… runs=…`, `info band_… glyph_ms=… glyph_share_pct=… us_per_glyph=…` and
//! `sha256 band_… <hex>` (the full variant's pixels); then one markdown table per LOD.
use crate::board::{self, DEVICE};
use crate::hex;
use crate::split::{once, quantiles, Null, Variant};
use fagent_engine_wasm::{draw, Model, View};
use sha2::{Digest, Sha256};
use vello_cpu::RenderContext;

/// Device scales from below the 0.25 band edge to above the 0.5 gate.
pub const DEFAULT_SCALES: [f64; 9] = [0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.49, 0.55, 0.70];

/// One scale at one LOD threshold, for the tables.
struct Row {
    scale: f64,
    lod_px: f64,
    frames: usize,
    glyphs: usize,
    paths: usize,
    full: (f64, f64),
    bars: f64,
    walk: f64,
    share: f64,
}

pub fn run(model: &mut Model, runs: usize, lod: board::Lod, scales: &[f64]) {
    let mut lods = vec![0.0];
    if lod.px > 0.0 {
        lods.push(lod.px);
    }
    let (w, h) = (f64::from(DEVICE.0), f64::from(DEVICE.1));
    let mut rows = Vec::new();
    for &scale in scales {
        for &px in &lods {
            let view = board::Lod { px, ..lod }.apply(board::centered(model, scale, w, h));
            rows.push(measure(model, &view, runs));
        }
    }
    for &px in &lods {
        table(px, rows.iter().filter(|r| r.lod_px == px));
    }
}

fn measure(model: &mut Model, view: &View, runs: usize) -> Row {
    let name = format!("band_s{:.2}_lod{}", view.scale, view.collapse_below_px);
    let bars = View {
        greek_below_px: f64::INFINITY,
        ..*view
    };
    let variants = [
        ("full", Variant::Full, *view),
        ("bars", Variant::Full, bars),
        ("walk", Variant::Walk, *view),
    ];
    // What each view draws (the null painter also warms `Prepared` and the glyph caches).
    let mut null = Null::default();
    let stats = draw(&mut null, model, view);
    let bar_lines = draw(&mut Null::default(), model, &bars).greeked;
    println!(
        "info {name} scale={:.4} lod_px={} frames={} visited={} nodes={} collapsed={} \
         glyphs={} greeked={} bar_lines={bar_lines} paths={} path_elements={} layers={}",
        view.scale,
        view.collapse_below_px,
        stats.frames,
        stats.visited,
        stats.nodes,
        stats.collapsed,
        stats.glyphs,
        stats.greeked,
        null.0.paths,
        null.0.path_elements,
        stats.layers
    );
    // One context per variant, so a variant never starts from another one's buffers.
    let mut ctxs: Vec<RenderContext> = variants
        .iter()
        .map(|_| RenderContext::new(DEVICE.0, DEVICE.1))
        .collect();
    for (ctx, (_, variant, v)) in ctxs.iter_mut().zip(&variants) {
        once(ctx, model, v, *variant);
    }
    // The warm-up left the full variant's draw recorded in its context.
    let (_, rgba) = board::render(&mut ctxs[0], &mut vello_cpu::Resources::new());
    let mut samples = vec![Vec::with_capacity(runs); variants.len()];
    for _ in 0..runs {
        for (k, (_, variant, v)) in variants.iter().enumerate() {
            samples[k].push(once(&mut ctxs[k], model, v, *variant));
        }
    }
    let mut p = [(0.0, 0.0); 3];
    for (k, (variant, _, _)) in variants.iter().enumerate() {
        p[k] = quantiles(&samples[k]);
        println!(
            "metric {name}_{variant} p50_ms={:.2} p95_ms={:.2} runs={runs}",
            p[k].0, p[k].1
        );
    }
    let [full, bars, walk] = p;
    let glyph_ms = full.0 - bars.0;
    let share = if full.0 > 0.0 {
        100.0 * glyph_ms / full.0
    } else {
        0.0
    };
    let per_glyph = if stats.glyphs > 0 {
        1e3 * glyph_ms / stats.glyphs as f64
    } else {
        0.0
    };
    println!(
        "info {name} glyph_ms={glyph_ms:.2} glyph_share_pct={share:.0} \
         us_per_glyph={per_glyph:.2}"
    );
    println!("sha256 {name} {}", hex(Sha256::new_with_prefix(&rgba)));
    Row {
        scale: view.scale,
        lod_px: view.collapse_below_px,
        frames: stats.frames,
        glyphs: stats.glyphs,
        paths: null.0.paths,
        full,
        bars: bars.0,
        walk: walk.0,
        share,
    }
}

fn table<'a>(lod_px: f64, rows: impl Iterator<Item = &'a Row>) {
    println!("\nLOD {}: encode only, ms\n", lod_label(lod_px));
    println!("| scale | frames | glyphs | paths | full p50 (p95) | bars p50 | walk p50 | share |");
    println!("| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |");
    for r in rows {
        println!(
            "| {:.2} | {} | {} | {} | {:.1} ({:.1}) | {:.1} | {:.1} | {:.0}% |",
            r.scale, r.frames, r.glyphs, r.paths, r.full.0, r.full.1, r.bars, r.walk, r.share
        );
    }
}

fn lod_label(px: f64) -> String {
    if px > 0.0 {
        format!("{px} px")
    } else {
        "off".to_owned()
    }
}
