//! `--band` (Task 53 phases 0–1): where encode time goes across the zoom bands around the
//! 0.35–0.5 device-scale band. The board is centered at fixed device scales in the
//! 2880 × 1800 device (`--scales a,b,…` overrides [`DEFAULT_SCALES`]), with LOD off and,
//! with `--lod N`, also at N. Per scale and LOD these variants run interleaved per round
//! after one warm-up, as in `split.rs`:
//!
//! - `full`: `vello_cpu` as the viewer draws (glyph outlines included);
//! - `bars`: the same view with every text line greeked (`greek_below_px` = ∞), so text
//!   costs one bar per line;
//! - `walk`: the counting null painter on the full view (tree walk, culling, shaping-run
//!   and outline cache lookups, glyph transforms; Vello does nothing);
//! - `walk_bars`: the null painter on the bars view;
//! - with `--text-variants a,b,…`, each text level-of-detail prototype ([`policy`]) as
//!   the viewer would draw it while the policy applies: a `whileMoving` one (`fBars`,
//!   `fWords`) with `moving` set (a gesture frame; at rest it draws as full).
//!
//! Derived: glyph ms = full − bars is the whole cost of drawing glyphs instead of bars
//! (`text::paint`: the encoder's per-glyph work plus Vello's flattening, strips and
//! binning); text CPU ms = walk − walk_bars is the encoder's share of it, and Vello glyph
//! ms = glyph ms − text CPU ms the rest. Also its share of full and µs per glyph. Lines
//! per row: `info band_s<scale>_lod<px> …` (what is drawn), `metric band_…_<variant>
//! p50_ms=… p95_ms=… runs=…`, `info band_… glyph_ms=… text_cpu_ms=… vello_glyph_ms=…
//! glyph_share_pct=… us_per_glyph=…`, per text variant `info band_…_<variant> saved_ms=…
//! saved_pct=… glyphs=… greeked=… paths=… ws_entries=… ws_bytes=… ws_fits=… cache_…`,
//! and `sha256 band_… <hex>` (the full variant's pixels); then one markdown table per LOD
//! (and one for the text variants).
//!
//! Each variant draws with its own text path cache (default caps), fresh per row, so the
//! `cache_*` counters cover that variant's warm-up and timed draws of that row only;
//! `ws_*` is one draw's working set (an unbounded cache) and `ws_fits` whether it fits the
//! default caps (if not, the timed draws thrash: see `cache_evictions`).
use crate::board::{self, DEVICE};
use crate::hex;
use crate::split::{once, quantiles, Null, Variant};
use fagent_engine_wasm::{draw, Model, TextPolicy, View};
use fagent_paint_vello::{TextCache, TEXT_CACHE_MAX_BYTES, TEXT_CACHE_MAX_ENTRIES};
use sha2::{Digest, Sha256};
use vello_cpu::RenderContext;

/// Device scales from below the 0.25 band edge to above the 0.5 gate.
pub const DEFAULT_SCALES: [f64; 9] = [0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.49, 0.55, 0.70];

/// `--text-variants`: each name with its `set_text_lod` JSON (the browser's `textLod=`),
/// parsed by [`TextPolicy::parse`]; `bars` (the bars view, greeking at ∞, the browser's
/// `greekBelowPx=inf`) has none and is always measured. A name means one policy natively
/// and in the browser: every name also in `TEXT_MODES` of `web/tests/engine-bands.mjs`
/// carries the same `textLod` JSON there (`web/tests/engine-bands.test.mjs` reads this
/// table and checks it, so keep entries as `("name", r#"json"#)` or `("name", "")`).
///
/// | name | policy | browser |
/// | --- | --- | --- |
/// | c6, c8 | greek below 6 / 8 px at the exact scale | native only |
/// | c6band, c8band | greek below 6 / 8 px at the band scale (C) | same name |
/// | words | word bars below 4 px (D) | same name |
/// | c8words | word bars below 8 px at the band scale (C + D) | same name |
/// | bandGlyphs, linePaths | A1, A2 | same name |
/// | snap125, snap25 | B's shape: outlines, ppem snapped to 1/8, 1/4 octave | atlasSnap(25) |
/// | fBars, fWords | F: every line as bars / word bars, only while moving | same name |
///
/// The browser's `atlasSnap`/`atlasSnap25` set the same `atlasPpemStep` on the GPU atlas.
pub const TEXT_VARIANTS: [(&str, &str); 13] = [
    ("bars", ""),
    ("c6", r#"{"belowPx":6}"#),
    ("c8", r#"{"belowPx":8}"#),
    ("c6band", r#"{"belowPx":6,"band":true}"#),
    ("c8band", r#"{"belowPx":8,"band":true}"#),
    ("words", r#"{"small":"words"}"#),
    ("c8words", r#"{"small":"words","belowPx":8,"band":true}"#),
    ("bandGlyphs", r#"{"large":"bandGlyphs"}"#),
    ("linePaths", r#"{"large":"linePaths"}"#),
    (
        "snap125",
        r#"{"large":"snappedOutlines","atlasPpemStep":0.125}"#,
    ),
    (
        "snap25",
        r#"{"large":"snappedOutlines","atlasPpemStep":0.25}"#,
    ),
    ("fBars", r#"{"whileMoving":true,"belowPx":1e9}"#),
    (
        "fWords",
        r#"{"whileMoving":true,"small":"words","belowPx":1e9}"#,
    ),
];

/// Every `--text-variants` name, comma-separated.
pub fn variant_names() -> String {
    let names: Vec<&str> = TEXT_VARIANTS.iter().map(|(n, _)| *n).collect();
    names.join(",")
}

/// The text policy of a `--text-variants` name (`bars` has none: it is the bars view).
pub fn policy(name: &str) -> Option<TextPolicy> {
    let (_, json) = TEXT_VARIANTS.iter().find(|(n, _)| *n == name)?;
    (!json.is_empty())
        .then(|| TextPolicy::parse(json).unwrap_or_else(|e| panic!("variant {name}: {e}")))
}

/// Parses `--text-variants` (unknown names panic with the list); `bars` is dropped.
pub fn parse_variants(list: &str) -> Vec<(String, TextPolicy)> {
    let mut out: Vec<(String, TextPolicy)> = Vec::new();
    for name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        assert!(
            TEXT_VARIANTS.iter().any(|(n, _)| *n == name),
            "unknown text variant {name}; one of {}",
            variant_names()
        );
        if let Some(p) = policy(name) {
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.to_owned(), p));
            }
        }
    }
    out
}

/// A row name: `band_s<scale, 3 decimals>_lod<px>`.
pub fn row_name(view: &View) -> String {
    format!("band_s{:.3}_lod{}", view.scale, view.collapse_below_px)
}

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
    walk_bars: f64,
    share: f64,
    /// Per text variant: p50 and p95.
    text: Vec<(f64, f64)>,
}

pub fn run(
    model: &mut Model,
    runs: usize,
    lod: board::Lod,
    scales: &[f64],
    text: &[(String, TextPolicy)],
) {
    let mut lods = vec![0.0];
    if lod.px > 0.0 {
        lods.push(lod.px);
    }
    let (w, h) = (f64::from(DEVICE.0), f64::from(DEVICE.1));
    let mut rows = Vec::new();
    for &scale in scales {
        for &px in &lods {
            let view = board::Lod { px, ..lod }.apply(board::centered(model, scale, w, h));
            rows.push(measure(model, &view, runs, text));
        }
    }
    for &px in &lods {
        table(px, rows.iter().filter(|r| r.lod_px == px));
        if !text.is_empty() {
            text_table(px, text, rows.iter().filter(|r| r.lod_px == px));
        }
    }
}

fn measure(model: &mut Model, view: &View, runs: usize, text: &[(String, TextPolicy)]) -> Row {
    let name = row_name(view);
    let bars = View {
        greek_below_px: f64::INFINITY,
        ..*view
    };
    let mut variants = vec![
        ("full".to_owned(), Variant::Full, *view),
        ("bars".to_owned(), Variant::Full, bars),
        ("walk".to_owned(), Variant::Walk, *view),
        ("walk_bars".to_owned(), Variant::Walk, bars),
    ];
    for (n, policy) in text {
        // A `whileMoving` policy applies only in a gesture: time a gesture frame.
        let v = View {
            text: *policy,
            moving: policy.while_moving,
            ..*view
        };
        variants.push((n.clone(), Variant::Full, v));
    }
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
    // And one text path cache per variant (default caps), swapped in for its draws only:
    // a variant never evicts another one's paths, and its counters are its own, per row.
    let mut caches: Vec<TextCache> = variants.iter().map(|_| TextCache::default()).collect();
    for (k, (_, variant, v)) in variants.iter().enumerate() {
        once_with(&mut caches[k], &mut ctxs[k], model, v, *variant);
    }
    // The warm-up left the full variant's draw recorded in its context.
    let (_, rgba) = board::render(&mut ctxs[0], &mut vello_cpu::Resources::new());
    let mut samples = vec![Vec::with_capacity(runs); variants.len()];
    for _ in 0..runs {
        for (k, (_, variant, v)) in variants.iter().enumerate() {
            samples[k].push(once_with(&mut caches[k], &mut ctxs[k], model, v, *variant));
        }
    }
    let mut p = vec![(0.0, 0.0); variants.len()];
    for (k, (variant, _, _)) in variants.iter().enumerate() {
        p[k] = quantiles(&samples[k]);
        println!(
            "metric {name}_{variant} p50_ms={:.2} p95_ms={:.2} runs={runs}",
            p[k].0, p[k].1
        );
    }
    let (full, bars_ms, walk, walk_bars) = (p[0], p[1].0, p[2].0, p[3].0);
    let glyph_ms = full.0 - bars_ms;
    let text_cpu_ms = walk - walk_bars;
    let pct = |v: f64| {
        if full.0 > 0.0 {
            100.0 * v / full.0
        } else {
            0.0
        }
    };
    let per_glyph = if stats.glyphs > 0 {
        1e3 * glyph_ms / stats.glyphs as f64
    } else {
        0.0
    };
    println!(
        "info {name} glyph_ms={glyph_ms:.2} text_cpu_ms={text_cpu_ms:.2} \
         vello_glyph_ms={:.2} glyph_share_pct={:.0} us_per_glyph={per_glyph:.2}",
        glyph_ms - text_cpu_ms,
        pct(glyph_ms)
    );
    for (k, (variant, _, v)) in variants.iter().enumerate().skip(4) {
        // One draw into an unbounded cache: the paths one frame of this view needs.
        let mut ws = TextCache::with_limits(usize::MAX, usize::MAX);
        let mut null = Null::default();
        model.paint.swap_text_cache(&mut ws);
        let s = draw(&mut null, model, v);
        model.paint.swap_text_cache(&mut ws);
        let (ws, cache) = (ws.stats(), caches[k].stats());
        let fits = ws.bytes <= TEXT_CACHE_MAX_BYTES && ws.entries <= TEXT_CACHE_MAX_ENTRIES;
        let saved = full.0 - p[k].0;
        println!(
            "info {name}_{variant} saved_ms={saved:.2} saved_pct={:.0} glyphs={} greeked={} \
             paths={} rects={} ws_entries={} ws_bytes={} ws_fits={fits} cache_entries={} \
             cache_bytes={} cache_hits={} cache_misses={} cache_evictions={}",
            pct(saved),
            s.glyphs,
            s.greeked,
            null.0.paths,
            null.0.rects,
            ws.entries,
            ws.bytes,
            cache.entries,
            cache.bytes,
            cache.hits,
            cache.misses,
            cache.evictions
        );
    }
    println!("sha256 {name} {}", hex(Sha256::new_with_prefix(&rgba)));
    Row {
        scale: view.scale,
        lod_px: view.collapse_below_px,
        frames: stats.frames,
        glyphs: stats.glyphs,
        paths: null.0.paths,
        full,
        bars: bars_ms,
        walk,
        walk_bars,
        share: pct(glyph_ms),
        text: p[4..].to_vec(),
    }
}

/// [`once`] with `cache` as the model's text path cache for that draw.
fn once_with(
    cache: &mut TextCache,
    ctx: &mut RenderContext,
    model: &mut Model,
    view: &View,
    variant: Variant,
) -> f64 {
    model.paint.swap_text_cache(cache);
    let ms = once(ctx, model, view, variant);
    model.paint.swap_text_cache(cache);
    ms
}

fn table<'a>(lod_px: f64, rows: impl Iterator<Item = &'a Row>) {
    println!("\nLOD {}: encode only, ms\n", lod_label(lod_px));
    println!(
        "| scale | frames | glyphs | paths | full p50 (p95) | bars p50 | walk p50 | \
         walk bars p50 | text cpu | vello glyph | share |"
    );
    println!("| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    for r in rows {
        let (glyph, cpu) = (r.full.0 - r.bars, r.walk - r.walk_bars);
        println!(
            "| {:.3} | {} | {} | {} | {:.1} ({:.1}) | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | \
             {:.0}% |",
            r.scale,
            r.frames,
            r.glyphs,
            r.paths,
            r.full.0,
            r.full.1,
            r.bars,
            r.walk,
            r.walk_bars,
            cpu,
            glyph - cpu,
            r.share
        );
    }
}

/// Text variants: p50 (p95) and the p50 saved against full.
fn text_table<'a>(lod_px: f64, text: &[(String, TextPolicy)], rows: impl Iterator<Item = &'a Row>) {
    println!(
        "\nLOD {}: text variants, encode p50 (p95) ms, saved vs full\n",
        lod_label(lod_px)
    );
    let names: Vec<&str> = text.iter().map(|(n, _)| n.as_str()).collect();
    println!("| scale | full | bars | {} |", names.join(" | "));
    println!("| --- | ---: | ---: |{}", " ---: |".repeat(names.len()));
    for r in rows {
        let cells: Vec<String> = r
            .text
            .iter()
            .map(|(p50, p95)| {
                let saved = if r.full.0 > 0.0 {
                    100.0 * (r.full.0 - p50) / r.full.0
                } else {
                    0.0
                };
                format!("{p50:.1} ({p95:.1}) {saved:+.0}%")
            })
            .collect();
        println!(
            "| {:.3} | {:.1} ({:.1}) | {:.1} | {} |",
            r.scale,
            r.full.0,
            r.full.1,
            r.bars,
            cells.join(" | ")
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
