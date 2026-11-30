//! Native compute + paint benchmark (Task 37 item 1) on a synthetic board, through the
//! viewer worker's own path (`Model` → `compute` → `draw` → `vello_cpu`). Run:
//! `cargo run --release -p fagent-engine-wasm --example paint_bench -- [--runs R] [--frames N]
//! [--split] [--band [--scales S,…] [--text-variants V,…]] [--text-compare DIR]
//! [--scale [--fixture NAME]] [--lod PX] [--own-fill] [--elide-clips-always] [--compare DIR]`.
//!
//! - `--split` (Task 52 phase 0) builds the board and measures only the Fit draw's walk /
//!   strips / layers split (`split.rs`) instead of the load, compute, view and export
//!   sections.
//! - `--band` (Task 53 phase 0) builds the board and measures only encode at fixed device
//!   scales around the 0.35–0.5 zoom band (`band.rs`): full, text as bars and both walks,
//!   LOD off and, with `--lod PX`, at PX; `--scales a,b,…` replaces the default scales;
//!   `--text-variants a,b,…` (Task 53 phase 1) adds text level-of-detail prototypes as
//!   extra columns (bars, c6, c8, c6band, c8band, words, c8words, bandGlyphs, linePaths,
//!   snap125, snap25: outlines at the device ppem snapped to 1/8 or 1/4 octave, the
//!   native proxy of the GPU atlas snap's shape change; fBars, fWords: `whileMoving`,
//!   timed as a gesture frame).
//!   Not combinable with `--split` or `--scale`.
//! - `--text-compare DIR` (Task 53 phase 1) builds the board and writes images, contact
//!   sheets and `summary.md` of the text variants (`--text-variants`, default all) against
//!   full detail at rest and mid-gesture scales into DIR (`text_compare.rs`); keep DIR
//!   outside the repository.
//! - `--scale` (Task 52 phase 3) builds the large in-memory boards of `scale_fixture.rs`
//!   (200k and 1M nested nodes, 200k direct children as a list and as a square grid; one
//!   with `--fixture NAME`) and reports level-of-detail walk counts, encode times and
//!   `Prepared` costs (`scale.rs`); `--frames` and `--lod` do not apply.
//! - `--lod PX` sets the viewer's node level of detail (`set_lod`) on the board views (never
//!   on the export views); without it LOD is off, as in the viewer default.
//! - `--own-fill` draws stand-ins in their own fill only (comparison images).
//! - `--elide-clips-always` elides clips with LOD off too, on every view, export views
//!   included (the viewer elides clips at every scale, but only while LOD is on).
//! - `--compare DIR` (Task 52 phase 2) builds the board and writes LOD comparison images,
//!   contact sheets and `summary.json`/`summary.md` into DIR (`compare.rs`); keep DIR
//!   outside the repository.
//!
//! One line per result: `metric <name> p50_ms=… min_ms=… max_ms=… runs=…`,
//! `info <name> <key>=<value>…` and `sha256 <name> <hex>` (pixel oracle: straight RGBA8,
//! byte-identical output keeps the hash). Writes nothing to disk except with `--compare`
//! and `--text-compare`.
mod band;
mod board;
mod compare;
mod fixture;
mod scale;
mod scale_fixture;
mod sheet;
mod split;
mod text_compare;

use board::{ms, DEVICE, REVISION};
use sha2::{Digest, Sha256};
use std::time::Instant;
use vello_cpu::RenderContext;

const USAGE: &str =
    "usage: paint_bench [--runs R] [--frames N] [--split] [--band [--scales S,...] \
                     [--text-variants V,...]] [--text-compare DIR] [--scale [--fixture NAME]] \
                     [--lod PX] [--own-fill] [--elide-clips-always] [--compare DIR]";

struct Args {
    runs: usize,
    frames: usize,
    split: bool,
    band: bool,
    /// `--scales`: device scales for `--band`.
    scales: Vec<f64>,
    scale: bool,
    only: Option<String>,
    compare: Option<std::path::PathBuf>,
    lod: board::Lod,
    /// `--text-variants`: text policies measured as extra `--band` columns.
    text: Vec<(String, fagent_engine_wasm::TextPolicy)>,
    /// `--text-variants` as given (`--text-compare` also draws `bars`); None when omitted.
    text_names: Option<String>,
    text_compare: Option<std::path::PathBuf>,
}

fn args() -> Args {
    // 52 screens + 5 masters ≈ 7k scene nodes (printed as `info scene nodes=`).
    let mut args = Args {
        runs: 7,
        frames: 52,
        split: false,
        band: false,
        scales: band::DEFAULT_SCALES.to_vec(),
        scale: false,
        only: None,
        compare: None,
        lod: board::Lod::default(),
        text: Vec::new(),
        text_names: None,
        text_compare: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().expect(USAGE);
        match flag.as_str() {
            "--split" => args.split = true,
            "--band" => args.band = true,
            "--scales" => {
                args.scales = value()
                    .split(',')
                    .map(|s| s.trim().parse().expect(USAGE))
                    .collect();
                assert!(
                    args.scales.iter().all(|s: &f64| *s > 0.0 && s.is_finite()),
                    "{USAGE}"
                );
            }
            "--scale" => args.scale = true,
            "--fixture" => args.only = Some(value()),
            "--own-fill" => args.lod.own_fill = true,
            "--elide-clips-always" => args.lod.elide_always = true,
            "--compare" => args.compare = Some(value().into()),
            "--text-variants" => {
                let names = value();
                args.text = band::parse_variants(&names);
                args.text_names = Some(names);
            }
            "--text-compare" => args.text_compare = Some(value().into()),
            "--runs" => args.runs = value().parse().expect(USAGE),
            "--frames" => args.frames = value().parse().expect(USAGE),
            "--lod" => {
                args.lod.px = value().parse().expect(USAGE);
                assert!(args.lod.px >= 0.0, "{USAGE}");
            }
            _ => panic!("{USAGE}"),
        }
    }
    assert!(args.runs > 0 && args.frames > 0, "{USAGE}");
    assert!(
        !(args.band && (args.split || args.scale)),
        "--band cannot be combined with --split or --scale\n{USAGE}"
    );
    args
}

fn metric(name: &str, samples: &[f64]) {
    let mut s = samples.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    let p50 = if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    };
    println!(
        "metric {name} p50_ms={p50:.2} min_ms={:.2} max_ms={:.2} runs={n}",
        s[0],
        s[n - 1]
    );
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// (a) parse + accept the snapshot, resolve it (first `required_fonts`), `frame_keys`.
fn load(fx: &fixture::Fixture, runs: usize) {
    let (mut parse, mut resolve, mut keys) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..runs {
        let mut model = fagent_engine_wasm::Model::new();
        let t = Instant::now();
        model.load_snapshot(&fx.json).expect("snapshot");
        parse.push(ms(t));
        let first = &fx.frames[0];
        let t = Instant::now();
        model
            .required_fonts(REVISION, &first.id, first.width, first.height)
            .expect("required fonts");
        resolve.push(ms(t));
        let t = Instant::now();
        board::digests(&model, fx);
        keys.push(ms(t));
    }
    metric("load_snapshot", &parse);
    metric("resolve", &resolve);
    metric("frame_keys", &keys);
}

/// (b) every frame's `compute`, a fresh model per run (cold shape plan and measure caches).
fn compute(fx: &fixture::Fixture, runs: usize) {
    let mut total = Vec::new();
    let mut nodes = 0;
    for _ in 0..runs {
        let mut model = board::loaded(fx);
        let digests = board::digests(&model, fx);
        let t = Instant::now();
        nodes = board::compute_all(&mut model, fx, &digests);
        total.push(ms(t));
    }
    println!(
        "info scene frames={} nodes={nodes} authored_nodes={}",
        fx.frames.len(),
        fx.authored_nodes
    );
    metric("compute_all_frames", &total);
}

/// (c) `draw` into one reused context and (d) its flush + render, per board view.
fn views(model: &mut fagent_engine_wasm::Model, runs: usize, lod: board::Lod) {
    let mut ctx = RenderContext::new(DEVICE.0, DEVICE.1);
    let mut res = vello_cpu::Resources::new();
    let mut first = true;
    for (name, view) in [
        ("fit_all", lod.apply(board::fit_all(model))),
        ("dpr2_frame1", lod.apply(board::dpr2_frame1(model))),
    ] {
        let (mut encode, mut render) = (Vec::new(), Vec::new());
        let (stats, cold) = board::encode(&mut ctx, model, &view);
        let (_, rgba) = board::render(&mut ctx, &mut res);
        println!(
            "info {name} scale={:.4} lod_px={} frames={} culled_frames={} visited={} \
             nodes={} collapsed={} glyphs={} layers={} greeked={} analytic_shadows={} \
             first_draw_ms={cold:.2}",
            view.scale,
            view.collapse_below_px,
            stats.frames,
            stats.culled_frames,
            stats.visited,
            stats.nodes,
            stats.collapsed,
            stats.glyphs,
            stats.layers,
            stats.greeked,
            stats.analytic_shadows
        );
        println!("sha256 {name} {}", hex(Sha256::new_with_prefix(&rgba)));
        if first {
            prepared_memory(model);
            first = false;
        }
        for _ in 0..runs {
            encode.push(board::encode(&mut ctx, model, &view).1);
            render.push(board::render(&mut ctx, &mut res).0);
        }
        metric(&format!("draw_{name}"), &encode);
        metric(&format!("render_{name}"), &render);
    }
}

/// Σ `Prepared::heap_bytes` over the placed frames, after the first draw.
fn prepared_memory(model: &fagent_engine_wasm::Model) {
    let (bytes, nodes) = model.placed().fold((0, 0), |(b, n), f| {
        (b + f.prepared.heap_bytes(), n + f.scene.nodes.len())
    });
    println!(
        "info prepared_heap bytes={bytes} nodes={nodes} bytes_per_node={:.1}",
        bytes as f64 / nodes as f64
    );
}

/// (e) export-like: every frame alone at scale 1, exact options, a new context each.
fn export(model: &mut fagent_engine_wasm::Model, runs: usize, lod: board::Lod) {
    // Export stays exact: only the `--elide-clips-always` experiment reaches these views.
    let views: Vec<_> = board::export_views(model)
        .into_iter()
        .map(|(view, w, h)| {
            let elide_clips_always = lod.elide_always;
            (
                fagent_engine_wasm::View {
                    elide_clips_always,
                    ..view
                },
                w,
                h,
            )
        })
        .collect();
    let mut res = vello_cpu::Resources::new();
    let (mut encode, mut render, mut total) = (Vec::new(), Vec::new(), Vec::new());
    let mut oracle = Some(Sha256::new());
    for _ in 0..runs {
        let (mut e, mut r, mut hashing) = (0.0, 0.0, 0.0);
        let t = Instant::now();
        for (view, w, h) in &views {
            let mut ctx = RenderContext::new(*w, *h);
            e += board::encode(&mut ctx, model, view).1;
            let (elapsed, rgba) = board::render(&mut ctx, &mut res);
            r += elapsed;
            if let Some(hash) = oracle.as_mut() {
                let h = Instant::now();
                hash.update(&rgba);
                hashing += ms(h);
            }
        }
        // Context + pixmap allocation and RGBA8 conversion included, the oracle hash not.
        total.push(ms(t) - hashing);
        encode.push(e);
        render.push(r);
        if let Some(hash) = oracle.take() {
            println!("sha256 export_frames {}", hex(hash));
        }
    }
    println!("info export frames={}", views.len());
    metric("export_draw", &encode);
    metric("export_render", &render);
    metric("export_total", &total);
}

fn main() {
    let args = args();
    let started = Instant::now();
    if args.scale {
        scale::run(args.runs, args.only.as_deref());
        println!("info wall total_ms={:.0}", ms(started));
        return;
    }
    let fx = fixture::build(args.frames);
    println!(
        "info bench runs={} frames_arg={} snapshot_bytes={}",
        args.runs,
        args.frames,
        fx.json.len()
    );
    if let Some(dir) = &args.text_compare {
        let mut model = board::board(&fx);
        text_compare::run(&mut model, dir, args.text_names.as_deref());
    } else if let Some(dir) = &args.compare {
        let mut model = board::board(&fx);
        compare::run(&mut model, dir, args.frames, args.runs);
    } else if args.split {
        let mut model = board::board(&fx);
        split::run(&mut model, args.runs, args.lod);
    } else if args.band {
        let mut model = board::board(&fx);
        band::run(&mut model, args.runs, args.lod, &args.scales, &args.text);
    } else {
        load(&fx, args.runs);
        compute(&fx, args.runs);
        let mut model = board::board(&fx);
        views(&mut model, args.runs, args.lod);
        export(&mut model, args.runs, args.lod);
    }
    println!("info wall total_ms={:.0}", ms(started));
}
