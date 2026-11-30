//! Text level of detail (Task 53 phase 1): word spans, the decision scale, band glyphs and
//! line paths against outlines, and the text path cache's bounds under stress.
use crate::tests::{node, scene};
use crate::{encode, EncodeOptions, Large, PaintScene, Resources, Small, TextLod};
use serde_json::json;
use vello_common::filter_effects::Filter;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{Fill, ImageAlphaType};
use vello_cpu::{Pixmap, RenderContext};

const NOTO: &[u8] = include_bytes!("../../../renderer/fonts/NotoSans.ttf");

fn resources() -> Resources {
    let manifest: fagent_layout::Font = serde_json::from_value(json!({
        "id": "noto", "family": "FAgent Noto Sans", "weight": 400, "style": "normal",
        "hash": "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d",
        "url": "/resources/noto.ttf"
    }))
    .unwrap();
    let mut r = Resources::new();
    r.add_font(&manifest, NOTO).unwrap();
    r
}

/// One text node per (line, font size) row.
fn text_scene(lines: &[&str], size: f32) -> PaintScene {
    let lh = size * 1.5;
    let nodes = lines
        .iter()
        .enumerate()
        .map(|(i, text)| {
            node(
                &format!("t{i}"),
                None,
                "text",
                [4.0, 4.0 + i as f32 * lh, 600.0, lh],
                json!({"fontId": "noto", "fontSize": size, "fill": "#102030",
                    "lines": [{"text": text, "x": 0, "y": size, "width": 9.0 * text.len() as f32}]}),
            )
        })
        .collect();
    scene(nodes, 620.0, 8.0 + lines.len() as f64 * f64::from(lh))
}

/// Counts what the encoder asks for.
#[derive(Default)]
struct Count {
    paths: usize,
    rects: usize,
}

impl crate::Painter for Count {
    fn set_transform(&mut self, _: Affine) {}
    fn set_paint(&mut self, _: PaintType) {}
    fn set_paint_transform(&mut self, _: Affine) {}
    fn reset_paint_transform(&mut self) {}
    fn set_fill_rule(&mut self, _: Fill) {}
    fn fill_path(&mut self, _: &BezPath) {
        self.paths += 1;
    }
    fn fill_rect(&mut self, _: &Rect) {
        self.rects += 1;
    }
    fn fill_blurred_rounded_rect_in(&mut self, _: &BezPath, _: &Rect, _: f32, _: f32, _: bool) {}
    fn push_clip_layer(&mut self, _: &BezPath) {}
    fn push_opacity_layer(&mut self, _: f32) {}
    fn push_filter_layer(&mut self, _: Filter) {}
    fn pop_layer(&mut self) {}
}

fn pixels(s: &PaintScene, r: &mut Resources, scale: f64, text: TextLod) -> Vec<u8> {
    let (w, h) = s.device_size(scale).unwrap();
    let mut ctx = RenderContext::new(w as u16, h as u16);
    let options = EncodeOptions {
        greek_below_px: 4.0,
        text,
        ..EncodeOptions::default()
    };
    encode(&mut ctx, s, r, Affine::scale(scale), options);
    ctx.flush();
    let mut pixmap = Pixmap::new(w as u16, h as u16);
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::Alpha)
}

#[test]
fn word_spans_follow_the_shaping_clusters() {
    let mut r = resources();
    let font = r.fonts.get_mut("noto").unwrap();
    let run = font.run("Hello big world", 16.0, 0.0).unwrap();
    let words = font.words("Hello big world", 16.0, 0.0).unwrap();
    assert_eq!(words.len(), 3, "{words:?}");
    let last = run.last().unwrap();
    for pair in words.windows(2) {
        assert!(pair[0][1] < pair[1][0], "gap between words: {words:?}");
    }
    assert!(words[0][0] >= 0.0 && words[0][0] < 1.0, "{words:?}");
    assert!(words[2][1] > last.x, "{words:?}");
    for [x0, x1] in words.iter() {
        assert!(x1 > x0, "{words:?}");
    }
    // Leading, repeated and trailing spaces add no words; a blank line has none.
    assert_eq!(font.words("  a   bc ", 16.0, 0.0).unwrap().len(), 2);
    assert_eq!(font.words("   ", 16.0, 0.0).unwrap().len(), 0);
    // Letter spacing widens the spans and keeps the count.
    let spaced = font.words("Hello big world", 16.0, 2.0).unwrap();
    assert_eq!(spaced.len(), 3);
    assert!(spaced[2][1] > words[2][1]);
}

#[test]
fn the_decision_scale_replaces_the_device_scale_for_greeking() {
    let s = text_scene(&["Eleven px"], 11.0);
    let mut r = resources();
    let draw = |r: &mut Resources, text: TextLod| {
        let mut c = Count::default();
        let options = EncodeOptions {
            greek_below_px: 4.0,
            text,
            ..EncodeOptions::default()
        };
        let stats = encode(&mut c, &s, r, Affine::scale(0.45), options);
        (stats.glyphs > 0, stats.greeked)
    };
    // 11 × 0.45 = 4.95 px: glyphs; at the band scale 0.354: 3.9 px, a bar.
    assert_eq!(draw(&mut r, TextLod::OFF), (true, 0));
    let band = TextLod {
        decision_scale: crate::band_scale(0.45),
        ..TextLod::OFF
    };
    assert_eq!(draw(&mut r, band), (false, 1));
}

#[test]
fn word_bars_draw_one_rect_per_word() {
    let s = text_scene(&["one two three", "four"], 6.0);
    let mut r = resources();
    let mut c = Count::default();
    let options = EncodeOptions {
        greek_below_px: 100.0,
        text: TextLod {
            small: Small::WordBars,
            ..TextLod::OFF
        },
        ..EncodeOptions::default()
    };
    let stats = encode(&mut c, &s, &mut r, Affine::IDENTITY, options);
    assert_eq!((stats.greeked, c.rects, c.paths), (2, 4, 0));
}

#[test]
fn band_glyphs_and_line_paths_draw_close_to_outlines() {
    let lines = ["The quick brown fox jumps", "over the lazy dog 0123456789"];
    let s = text_scene(&lines, 14.0);
    let mut r = resources();
    let scale = 0.45;
    let exact = pixels(&s, &mut r, scale, TextLod::OFF);
    let ink = |d: &[u8]| d.chunks(4).filter(|p| p[3] > 64).count();
    let band = TextLod {
        large: Large::BandGlyphs {
            band_scale: crate::band_scale(scale),
        },
        ..TextLod::OFF
    };
    let lines_lod = TextLod {
        large: Large::LinePaths,
        ..TextLod::OFF
    };
    for lod in [band, lines_lod] {
        let got = pixels(&s, &mut r, scale, lod);
        let (a, b) = (ink(&exact), ink(&got));
        assert!(a > 100 && a.abs_diff(b) * 20 < a, "{lod:?}: ink {a} vs {b}");
        let far = exact
            .chunks(4)
            .zip(got.chunks(4))
            .filter(|(p, q)| p[3].abs_diff(q[3]) > 96)
            .count();
        assert!(far * 50 < a, "{lod:?}: {far} pixels far off of {a}");
        // A second draw is served from the cache and draws the same pixels.
        let misses = r.text_cache_stats().misses;
        assert_eq!(pixels(&s, &mut r, scale, lod), got);
        assert_eq!(r.text_cache_stats().misses, misses, "{lod:?}");
    }
    let stats = r.text_cache_stats();
    assert!(
        stats.hits > 0 && stats.entries > 0 && stats.bytes > 0,
        "{stats:?}"
    );
}

#[test]
fn the_text_cache_stays_within_its_caps_under_stress() {
    let words: Vec<String> = (0..60)
        .map(|i| format!("line {i} with words {}", i * 7919))
        .collect();
    let lines: Vec<&str> = words.iter().map(String::as_str).collect();
    let (max_entries, max_bytes) = (200, 96 << 10);
    let mut r = resources();
    r.set_text_cache_limits(max_entries, max_bytes);
    let mut peak = (0, 0);
    for size in [9.0, 12.0, 15.0] {
        let s = text_scene(&lines, size);
        for scale in [0.2, 0.26, 0.3, 0.37, 0.45] {
            for lod in [
                TextLod {
                    large: Large::BandGlyphs {
                        band_scale: crate::band_scale(scale),
                    },
                    ..TextLod::OFF
                },
                TextLod {
                    large: Large::LinePaths,
                    ..TextLod::OFF
                },
            ] {
                let mut c = Count::default();
                let options = EncodeOptions {
                    text: lod,
                    ..EncodeOptions::default()
                };
                encode(&mut c, &s, &mut r, Affine::scale(scale), options);
                let st = r.text_cache_stats();
                assert!(st.entries <= max_entries, "{st:?}");
                assert!(st.bytes <= max_bytes, "{st:?}");
                peak = (peak.0.max(st.entries), peak.1.max(st.bytes));
            }
        }
    }
    let st = r.text_cache_stats();
    assert!(st.evictions > 0, "{st:?}");
    assert!(st.misses > st.entries as u64, "{st:?}");
    assert!(
        peak.0 > max_entries / 2 || peak.1 > max_bytes / 2,
        "{peak:?}"
    );
    // A cache smaller than one entry caches nothing and still draws.
    r.set_text_cache_limits(10, 8);
    let s = text_scene(&lines[..2], 12.0);
    let mut c = Count::default();
    let options = EncodeOptions {
        text: TextLod {
            large: Large::LinePaths,
            ..TextLod::OFF
        },
        ..EncodeOptions::default()
    };
    encode(&mut c, &s, &mut r, Affine::IDENTITY, options);
    assert_eq!(c.paths, 2);
    let st = r.text_cache_stats();
    assert_eq!((st.entries, st.bytes, st.misses), (0, 0, 2), "{st:?}");
}

#[test]
fn bands_are_half_octaves_below_the_scale() {
    for (scale, band) in [(0.5, -2), (0.49, -3), (0.354, -3), (0.353, -4), (1.0, 0)] {
        assert_eq!(crate::band_index(scale), band, "{scale}");
        assert!(crate::band_scale(scale) <= scale);
        assert!(crate::band_scale(scale) * std::f64::consts::SQRT_2 > scale);
    }
}
