//! `--compare DIR` (Task 52 phase 2): node level of detail against full detail, as images
//! and numbers. Per viewport (device px and DPR) and device scale the board is drawn with
//! LOD off and with the viewer's presets on the auto threshold N of
//! `web/src/engine/lodSetting.ts` (N = clamp(round(sqrt(CSS w × h × dpr² / C)), 8, 64)):
//! detail (×0.5), balanced (×1), fast (×2) and balanced with own-fill stand-ins. In the
//! ramp bands below the 0.5 gate it also draws balanced without the ramp (N itself).
//!
//! Writes into DIR: per case and variant a PNG (over the board background), per case a
//! contact sheet `sheet_<viewport>_<scale>.png` (columns: full, then each variant; rows:
//! the whole view scaled down, a 1:1 crop at the center, where it differs from full
//! detail), `summary.json` and `summary.md`. Encode timings come from the normal draw path
//! into `vello_cpu` (`board::encode`), interleaved per run.
use crate::board::{self, Lod};
use crate::sheet::{self, Column, Image};
use fagent_engine_wasm::{DrawStats, Model, View};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::Path;
use vello_cpu::RenderContext;

// Copies of `LOD_SCREEN_PIXELS`, `LOD_MIN_PX` and `LOD_MAX_PX` in
// `web/src/engine/lodSetting.ts`; `web/tests/lod-setting.test.ts` checks that they match.
/// C: device px per threshold px² (`LOD_SCREEN_PIXELS`).
const SCREEN_PIXELS: f64 = 5_000.0;
const MIN_PX: f64 = 8.0;
const MAX_PX: f64 = 64.0;
/// (name, device width, device height, DPR).
const VIEWPORTS: [(&str, u16, u16, f64); 3] = [
    ("1920x1080@1", 1920, 1080, 1.0),
    ("2880x1800@2", 2880, 1800, 2.0),
    ("5120x2880@2", 5120, 2880, 2.0),
];
/// Device scales after Fit: the two measured intermediate zooms, then one per ramp band.
const SCALES: [f64; 5] = [0.077, 0.146, 0.2, 0.3, 0.49];

struct Variant {
    name: &'static str,
    factor: f64,
    own_fill: bool,
    /// Undo the ramp: the band's threshold is N itself.
    no_ramp: bool,
}

const VARIANTS: [Variant; 5] = [
    Variant::new("detail", 0.5, false, false),
    Variant::new("balanced", 1.0, false, false),
    Variant::new("fast", 2.0, false, false),
    Variant::new("own_fill", 1.0, true, false),
    Variant::new("balanced_no_ramp", 1.0, false, true),
];

impl Variant {
    const fn new(name: &'static str, factor: f64, own_fill: bool, no_ramp: bool) -> Self {
        Self {
            name,
            factor,
            own_fill,
            no_ramp,
        }
    }
}

/// The viewer's auto N for a screen of `device` px (CSS w × h × dpr² = device w × h).
fn auto_px(w: u16, h: u16) -> f64 {
    (f64::from(w) * f64::from(h) / SCREEN_PIXELS)
        .sqrt()
        .round()
        .clamp(MIN_PX, MAX_PX)
}

/// A drawn view: encode p50 over the runs, the stats and the straight RGBA8 pixels.
struct Drawn {
    name: &'static str,
    view: View,
    encode: Vec<f64>,
    stats: DrawStats,
    rgba: Vec<u8>,
}

fn p50(samples: &[f64]) -> f64 {
    let mut s = samples.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// The views of one case: LOD off first, then each variant that applies at `base`.
fn views(base: View, n: f64) -> Vec<(&'static str, View)> {
    let mut out = vec![("full", base)];
    for v in &VARIANTS {
        let px = (n * v.factor).round();
        let mut view = Lod {
            px,
            own_fill: v.own_fill,
            elide_always: false,
        }
        .apply(base);
        if v.no_ramp {
            let (applied, _) = view.lod();
            if applied <= 0.0 || applied >= px {
                continue; // not in a ramp band
            }
            view.collapse_below_px = px * px / applied;
        }
        out.push((v.name, view));
    }
    out
}

/// Draws every view `runs` times, interleaved, then once more to render its pixels.
fn draw_all(model: &mut Model, views: &[(&'static str, View)], runs: usize) -> Vec<Drawn> {
    let view = views[0].1;
    let mut ctx = RenderContext::new(view.width as u16, view.height as u16);
    let mut res = vello_cpu::Resources::new();
    let mut drawn: Vec<Drawn> = views
        .iter()
        .map(|&(name, view)| Drawn {
            name,
            view,
            encode: Vec::new(),
            stats: board::encode(&mut ctx, model, &view).0,
            rgba: Vec::new(),
        })
        .collect();
    for _ in 0..runs {
        for d in &mut drawn {
            d.encode.push(board::encode(&mut ctx, model, &d.view).1);
        }
    }
    for d in &mut drawn {
        board::encode(&mut ctx, model, &d.view);
        d.rgba = board::render(&mut ctx, &mut res).1;
    }
    drawn
}

fn stats_json(d: &Drawn) -> Value {
    let (applied, band) = d.view.lod();
    json!({
        "lodPx": d.view.collapse_below_px, "appliedPx": applied, "bandScale": band,
        "encodeP50Ms": p50(&d.encode), "frames": d.stats.frames, "visited": d.stats.visited,
        "nodes": d.stats.nodes, "collapsed": d.stats.collapsed, "layers": d.stats.layers,
        "greeked": d.stats.greeked,
    })
}

/// One viewport × scale: images, contact sheet, JSON.
fn case(
    model: &mut Model,
    dir: &Path,
    vp: (&str, u16, u16, f64),
    scale: Option<f64>,
    runs: usize,
) -> Value {
    let (name, w, h, dpr) = vp;
    let (dw, dh) = (f64::from(w), f64::from(h));
    let base = match scale {
        None => board::fit_in(model, dw, dh),
        Some(s) => board::centered(model, s, dw, dh),
    };
    let label = scale.map_or("fit".to_owned(), |s| format!("{s}"));
    let n = auto_px(w, h);
    let drawn = draw_all(model, &views(base, n), runs);
    let (w, h) = (usize::from(w), usize::from(h));
    let full = &drawn[0];
    let images: Vec<Image> = drawn
        .iter()
        .map(|d| Image::over_board(&d.rgba, w, h))
        .collect();
    let maps: Vec<Image> = drawn
        .iter()
        .map(|d| sheet::diff_map(&full.rgba, &d.rgba, w, h))
        .collect();
    for (d, image) in drawn.iter().zip(&images) {
        image.write_png(&dir.join(format!("{name}_{label}_{}.png", d.name)));
    }
    let columns: Vec<Column> = images
        .iter()
        .zip(&maps)
        .enumerate()
        .map(|(i, (image, map))| Column {
            image,
            diff: (i > 0).then_some(map),
        })
        .collect();
    let sheet_name = format!("sheet_{name}_{label}.png");
    sheet::contact_sheet(&columns).write_png(&dir.join(&sheet_name));
    let variants: Vec<Value> = drawn[1..]
        .iter()
        .map(|d| {
            let diff = sheet::diff(&full.rgba, &d.rgba);
            let mut v = stats_json(d);
            v["name"] = json!(d.name);
            v["meanAbsDiff"] = json!(diff.mean_abs);
            v["changedPct"] = json!(diff.changed_pct);
            v["changedGt8Pct"] = json!(diff.changed_gt8_pct);
            v["maxDiff"] = json!(diff.max);
            v
        })
        .collect();
    let mut off = stats_json(full);
    off["name"] = json!("full");
    let columns: Vec<&str> = drawn.iter().map(|d| d.name).collect();
    println!("info compare {name} scale={label} n={n} sheet={sheet_name}");
    json!({
        "viewport": name, "device": [w, h], "dpr": dpr, "autoPx": n, "scale": base.scale,
        "scaleLabel": label, "sheet": sheet_name, "columns": columns, "full": off,
        "variants": variants,
    })
}

fn markdown(cases: &[Value], frames: usize, runs: usize) -> String {
    let mut md = String::new();
    let _ = writeln!(
        md,
        "# Task 52 phase 2: LOD presets vs full detail\n\n\
         paint_bench --compare, {frames}-frame fixture board, vello_cpu, encode p50 of {runs} \
         interleaved runs. N = clamp(round(sqrt(device px / {SCREEN_PIXELS})), {MIN_PX}, \
         {MAX_PX}); presets ×0.5 / ×1 / ×2; own_fill = balanced N with own-fill stand-ins; \
         balanced_no_ramp = N without the ramp (ramp bands only). Differences against full \
         detail over straight RGBA8: mean |Δ| per channel byte (0–255), pixels with any \
         change, pixels off by more than 8, largest channel |Δ|. Applied px = the band's \
         threshold after the ramp.\n\n\
         Contact sheets: columns full, then each variant in table order; rows: the whole view \
         scaled down, a 1:1 device-px crop at the center, where it differs (red, max-pooled).\n"
    );
    for case in cases {
        let _ = writeln!(
            md,
            "## {} at {} (device scale {:.4}, N = {})\n\nSheet: `{}`\n\n\
             | Variant | px (applied) | Encode p50 ms | Visited | Collapsed | Layers | \
             Mean abs | Changed % | >8 % | Max |\n| --- | ---: | ---: | ---: | ---: | ---: | \
             ---: | ---: | ---: | ---: |",
            case["viewport"].as_str().unwrap_or(""),
            case["scaleLabel"].as_str().unwrap_or(""),
            case["scale"].as_f64().unwrap_or(0.0),
            case["autoPx"],
            case["sheet"].as_str().unwrap_or(""),
        );
        let full = &case["full"];
        let _ = writeln!(
            md,
            "| full | off | {:.2} | {} | 0 | {} | – | – | – | – |",
            full["encodeP50Ms"].as_f64().unwrap_or(0.0),
            full["visited"],
            full["layers"]
        );
        for v in case["variants"].as_array().into_iter().flatten() {
            let _ = writeln!(
                md,
                "| {} | {} ({}) | {:.2} | {} | {} | {} | {:.3} | {:.2} | {:.2} | {} |",
                v["name"].as_str().unwrap_or(""),
                v["lodPx"],
                v["appliedPx"],
                v["encodeP50Ms"].as_f64().unwrap_or(0.0),
                v["visited"],
                v["collapsed"],
                v["layers"],
                v["meanAbsDiff"].as_f64().unwrap_or(0.0),
                v["changedPct"].as_f64().unwrap_or(0.0),
                v["changedGt8Pct"].as_f64().unwrap_or(0.0),
                v["maxDiff"],
            );
        }
        md.push('\n');
    }
    md
}

pub fn run(model: &mut Model, dir: &Path, frames: usize, runs: usize) {
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let mut cases = Vec::new();
    for vp in VIEWPORTS {
        cases.push(case(model, dir, vp, None, runs));
        for s in SCALES {
            cases.push(case(model, dir, vp, Some(s), runs));
        }
    }
    let summary = json!({"frames": frames, "runs": runs, "screenPixels": SCREEN_PIXELS,
        "clamp": [MIN_PX, MAX_PX], "cases": cases});
    let json_text = serde_json::to_string_pretty(&summary).expect("summary json");
    std::fs::write(dir.join("summary.json"), json_text).expect("summary.json");
    std::fs::write(dir.join("summary.md"), markdown(&cases, frames, runs)).expect("summary.md");
}
