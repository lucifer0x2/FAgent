//! `--text-compare DIR` (Task 53 phase 1): the text level-of-detail prototypes against
//! today's drawing, as images and numbers. The board is centered in the 2880 × 1800 device
//! at rest scales ([`REST`]) and at mid-gesture scales just below and above the band edges
//! 0.25, 0.354 and 0.5 ([`GESTURE`], drawn with `moving` set); per scale it draws full (no
//! policy) and each variant of `--text-variants` (all of them by default; see
//! `band::policy`; `bars` is the view with every line greeked, `greek_below_px` = ∞).
//!
//! Writes into DIR: `full_<scale>.png`, `<variant>_<scale>.png` when it differs from full,
//! per scale a contact sheet `sheet_<scale>.png` (columns: full, then each variant; rows:
//! the whole view scaled down, a 1:1 crop at the center, where it differs from full) and
//! `summary.md`: per scale and variant the fraction of pixels that differ, the share off by
//! more than 8 and the largest channel difference, with glyph and greeked-line counts.
//! Band variants (`c6band`, `c8band`) decide at the band's scale, so a node's
//! representation changes only across an edge (the `text_lod` engine test checks that per
//! node); the counts here also change with what culling leaves in view at each scale.
use crate::band;
use crate::board::{self, DEVICE};
use crate::sheet::{self, Column, Image};
use fagent_engine_wasm::{DrawStats, Model, TextPolicy, View};
use std::fmt::Write as _;
use std::path::Path;
use vello_cpu::RenderContext;

/// Scales at rest.
const REST: [f64; 3] = [0.30, 0.40, 0.49];
/// Mid-gesture scales just below and above each band edge where text can change.
const GESTURE: [f64; 6] = [0.249, 0.251, 0.353, 0.355, 0.499, 0.501];

struct Drawn {
    name: String,
    stats: DrawStats,
    rgba: Vec<u8>,
}

fn render(ctx: &mut RenderContext, model: &mut Model, name: &str, view: &View) -> Drawn {
    let (stats, _) = board::encode(ctx, model, view);
    let rgba = board::render(ctx, &mut vello_cpu::Resources::new()).1;
    Drawn {
        name: name.to_owned(),
        stats,
        rgba,
    }
}

/// What a `--text-variants` list draws besides full: whether the `bars` column is drawn,
/// and the policy variants in order. None (omitted) is every variant.
fn select(names: Option<&str>) -> (bool, Vec<(String, TextPolicy)>) {
    let names = names.map_or_else(band::variant_names, str::to_owned);
    let bars = names.split(',').any(|n| n.trim() == "bars");
    (bars, band::parse_variants(&names))
}

/// `names`: the `--text-variants` list, None (omitted) for every variant.
pub fn run(model: &mut Model, dir: &Path, names: Option<&str>) {
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let (bars, variants) = select(names);
    let (w, h) = (f64::from(DEVICE.0), f64::from(DEVICE.1));
    let mut ctx = RenderContext::new(DEVICE.0, DEVICE.1);
    let mut md = String::new();
    let _ = writeln!(
        md,
        "# Task 53 phase 1: text level of detail vs today's outlines\n\n\
         paint_bench --text-compare, vello_cpu, {}×{} device, board centered. Rest scales \
         are drawn at rest, gesture scales with `moving` set (only `whileMoving` policies \
         care). Policy variants apply below device scale 0.5 only; `bars` greeks every \
         line at every scale. Changed = pixels with any \
         channel different; >8 = off by more than 8; max = largest channel |Δ| (0–255). \
         Band variants decide at the band's scale (edges 0.25, 0.354, 0.5), so a node's \
         representation changes only across an edge; glyph/greeked counts also change \
         with what is in view at each scale (culling).\n\n\
         | scale | kind | band | variant | glyphs | greeked | changed % | >8 % | max | image |\n\
         | --- | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |",
        DEVICE.0, DEVICE.1
    );
    let cases = REST
        .iter()
        .map(|&s| (s, false))
        .chain(GESTURE.iter().map(|&s| (s, true)));
    for (scale, moving) in cases {
        let base = View {
            moving,
            ..board::centered(model, scale, w, h)
        };
        let label = format!("{scale:.3}");
        let mut drawn = vec![render(&mut ctx, model, "full", &base)];
        if bars {
            let v = View {
                greek_below_px: f64::INFINITY,
                ..base
            };
            drawn.push(render(&mut ctx, model, "bars", &v));
        }
        for (name, policy) in &variants {
            let v = View {
                text: *policy,
                ..base
            };
            drawn.push(render(&mut ctx, model, name, &v));
        }
        let (wu, hu) = (usize::from(DEVICE.0), usize::from(DEVICE.1));
        let images: Vec<Image> = drawn
            .iter()
            .map(|d| Image::over_board(&d.rgba, wu, hu))
            .collect();
        let maps: Vec<Image> = drawn
            .iter()
            .map(|d| sheet::diff_map(&drawn[0].rgba, &d.rgba, wu, hu))
            .collect();
        let kind = if moving { "gesture" } else { "rest" };
        let band = (2.0 * scale.log2()).floor();
        for (i, (d, image)) in drawn.iter().zip(&images).enumerate() {
            let diff = sheet::diff(&drawn[0].rgba, &d.rgba);
            let file = if i == 0 || diff.max > 0 {
                let file = format!("{}_{label}.png", d.name);
                image.write_png(&dir.join(&file));
                file
            } else {
                "= full".to_owned()
            };
            let _ = writeln!(
                md,
                "| {label} | {kind} | {band} | {} | {} | {} | {:.3} | {:.3} | {} | {file} |",
                d.name,
                d.stats.glyphs,
                d.stats.greeked,
                diff.changed_pct,
                diff.changed_gt8_pct,
                diff.max
            );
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
        let sheet_name = format!("sheet_{label}.png");
        sheet::contact_sheet(&columns).write_png(&dir.join(&sheet_name));
        let names: Vec<&str> = drawn.iter().map(|d| d.name.as_str()).collect();
        println!(
            "info text_compare scale={label} kind={kind} sheet={sheet_name} columns={}",
            names.join(",")
        );
    }
    let cache = model.paint.text_cache_stats();
    let _ = writeln!(
        md,
        "\nText path cache after the run: {} entries, {} bytes, {} hits, {} misses, {} \
         evictions.",
        cache.entries, cache.bytes, cache.hits, cache.misses, cache.evictions
    );
    std::fs::write(dir.join("summary.md"), md).expect("summary.md");
}

#[cfg(test)]
mod tests {
    use super::select;
    use crate::band;

    fn names(list: Option<&str>) -> (bool, Vec<String>) {
        let (bars, variants) = select(list);
        (bars, variants.into_iter().map(|(n, _)| n).collect())
    }

    #[test]
    fn omitted_list_draws_bars_and_every_policy_variant() {
        let (bars, got) = names(None);
        assert!(bars);
        let want: Vec<String> = band::TEXT_VARIANTS
            .iter()
            .filter(|(_, json)| !json.is_empty())
            .map(|(n, _)| (*n).to_owned())
            .collect();
        assert_eq!(got, want);
        assert!(got.iter().any(|n| n == "fWords"));
    }

    #[test]
    fn bars_alone_draws_only_the_bars_column() {
        assert_eq!(names(Some("bars")), (true, vec![]));
    }

    #[test]
    fn bars_with_a_policy_draws_both() {
        assert_eq!(names(Some("bars,c6")), (true, vec!["c6".to_owned()]));
        assert_eq!(names(Some(" c6 , bars ")), (true, vec!["c6".to_owned()]));
    }

    #[test]
    fn a_policy_alone_draws_no_bars_column() {
        let (bars, variants) = select(Some("c6"));
        assert!(!bars);
        assert_eq!(variants.len(), 1);
        assert_eq!(variants[0].0, "c6");
        assert_eq!(variants[0].1, band::policy("c6").unwrap());
        assert_eq!(variants[0].1.below_px, 6.0);
    }

    #[test]
    fn while_moving_variants_parse_as_the_browser_sends_them() {
        let (bars, variants) = select(Some("fWords,fBars,fWords"));
        assert!(!bars);
        let got: Vec<&str> = variants.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(got, ["fWords", "fBars"], "duplicates are drawn once");
        assert!(variants
            .iter()
            .all(|(_, p)| p.while_moving && p.below_px == 1e9));
    }

    #[test]
    #[should_panic(expected = "unknown text variant")]
    fn an_unknown_name_panics() {
        select(Some("c6,nope"));
    }
}
