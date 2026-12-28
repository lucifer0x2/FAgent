//! `Prepared` paint caches: the non-allocating color parser matches the old one, cached
//! colors and paths equal what the encoder would build, and drawing through one
//! `Prepared` many times is byte-identical to a fresh encode at every scale.
use crate::color;
use crate::geometry;
use crate::image::{MISSING_FONT_INK, MISSING_IMAGE_INK, PLACEHOLDER_BACKGROUND};
use crate::tests::{node, scene};
use crate::{
    encode, encode_prepared, pixmap_source, EncodeOptions, PaintScene, Prepared, Resources, Shadows,
};
use serde_json::json;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::{Color, ImageAlphaType};
use vello_cpu::{Pixmap, RenderContext};

/// Gradients (linear and radial), dashed and per-side strokes, inset and drop shadows,
/// group opacity, a clip, text with decoration, images and both placeholders.
fn mixed() -> PaintScene {
    let sides = json!({"color": ["#ff0000", "#00FF00", "#0000ff80", "#000"],
        "width": [1, 2, 3, 0], "align": "inside"});
    let dashed = json!({"color": ["#333", "#333", "#333", "#333"],
        "width": [2, 2, 2, 2], "align": "center", "dash": [6, 3]});
    let uniform = json!({"color": ["#abcd", "#abcd", "#abcd", "#abcd"],
        "width": [1.5, 1.5, 1.5, 1.5], "align": "outside"});
    let linear = json!({"type": "linear", "angle": 45,
        "stops": [[0, "#abc"], [0.5, "#11223380"], [1, "#FFF"]]});
    let radial = json!({"type": "radial", "center": [0.3, 0.4],
        "stops": [[0, "#ff00ff"], [1, "#00ffff40"]]});
    let broken = json!({"type": "linear", "angle": 0, "stops": [[0, "#000"], [1, "#12345"]]});
    let shadows = json!([
        {"x": 2, "y": 3, "blur": 6, "spread": 2, "color": "#0008", "inset": false},
        {"x": -1, "y": 1, "blur": 4, "spread": 0, "color": "#ffffffcc", "inset": true},
        {"x": 0, "y": 0, "blur": 0, "spread": 1, "color": "#123", "inset": false}
    ]);
    let lines = json!([{"text": "Hello", "x": 0, "y": 14, "width": 36},
        {"text": "wörld", "x": 2, "y": 30, "width": 38}]);
    let decoration = json!({"line": "underline", "offset": 2, "thickness": 1});
    scene(
        vec![
            node(
                "f",
                None,
                "frame",
                [0.0, 0.0, 120.0, 120.0],
                json!({"fill": "#F0F0F0", "clip": true, "radius": 6, "stroke": sides}),
            ),
            node(
                "g1",
                Some("f"),
                "rectangle",
                [5.0, 5.0, 50.0, 30.0],
                json!({"fill": linear, "radius": [8, 2, 0, 4], "shadow": shadows}),
            ),
            node(
                "g2",
                Some("f"),
                "frame",
                [60.0, 5.0, 50.0, 40.0],
                json!({"fill": radial, "opacity": 0.6, "stroke": uniform}),
            ),
            node(
                "g2c",
                Some("g2"),
                "rectangle",
                [70.0, 10.0, 20.0, 20.0],
                json!({"fill": "#f00", "opacity": 0.5, "shadow": shadows}),
            ),
            node(
                "d",
                Some("f"),
                "rectangle",
                [10.5, 50.25, 60.0, 30.0],
                json!({"fill": "#ffffff80", "radius": 5, "stroke": dashed,
                    "shadow": [{"x": 1, "y": 2, "blur": 3, "spread": 0, "color": "#00000040"}]}),
            ),
            node(
                "t",
                Some("f"),
                "text",
                [10.0, 82.0, 100.0, 36.0],
                json!({"fontId": "noto", "fill": "#1a1a1a", "lines": lines,
                    "decoration": decoration, "opacity": 0.8}),
            ),
            node(
                "m",
                Some("f"),
                "text",
                [75.0, 50.0, 40.0, 10.0],
                json!({"fontId": "nope", "fill": "#000", "lines": lines}),
            ),
            node(
                "i",
                Some("f"),
                "image",
                [80.0, 62.0, 30.0, 20.0],
                json!({"assetId": "img", "fit": "cover", "radius": 3,
                    "crop": {"x": 0.25, "y": 0, "width": 0.5, "height": 1}}),
            ),
            node(
                "im",
                Some("f"),
                "image",
                [80.0, 85.0, 30.0, 12.0],
                json!({"assetId": "gone", "opacity": 0.7}),
            ),
            node(
                "bad",
                Some("f"),
                "rectangle",
                [2.0, 100.0, 10.0, 10.0],
                json!({"fill": broken, "stroke": {"color": ["red", "red", "red", "red"],
                    "width": [1, 1, 1, 1], "align": "inside"}}),
            ),
            node(
                "odd",
                Some("f"),
                "rectangle",
                [14.0, 100.0, 10.0, 10.0],
                json!({"fill": "#12345", "shadow": [{"blur": 2, "color": "transparent"}]}),
            ),
            node(
                "h",
                Some("f"),
                "rectangle",
                [0.0, 0.0, 120.0, 120.0],
                json!({"fill": "#000", "hidden": true}),
            ),
        ],
        120.0,
        120.0,
    )
}

fn resources() -> Resources {
    let manifest: fagent_layout::Font = serde_json::from_value(json!({
        "id": "noto", "family": "FAgent Noto Sans", "weight": 400, "style": "normal",
        "hash": "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d", "url": "/resources/noto.ttf"
    }))
    .unwrap();
    let mut r = Resources::new();
    r.add_font(
        &manifest,
        include_bytes!("../../../renderer/fonts/NotoSans.ttf"),
    )
    .unwrap();
    let rgba = (0..16u8)
        .flat_map(|i| [i * 16, 255 - i * 16, 128, 255])
        .collect();
    r.add_image("img", pixmap_source(rgba, 4, 4).unwrap());
    r
}

/// The option sets every comparison runs: both shadow techniques, greeking and culling.
fn options() -> [EncodeOptions; 3] {
    [
        EncodeOptions::default(),
        EncodeOptions {
            shadows: Shadows::Analytic,
            greek_below_px: 12.0,
            ..Default::default()
        },
        EncodeOptions {
            viewport: Some(Rect::new(0.0, 0.0, 60.0, 60.0)),
            ..Default::default()
        },
    ]
}

/// Premultiplied-free RGBA8 of `s` at `scale`, drawn by `draw` into a fresh context.
fn raster(s: &PaintScene, scale: f64, draw: impl FnOnce(&mut RenderContext, Affine)) -> Vec<u8> {
    let (w, h) = s.device_size(scale).unwrap();
    let (w, h) = (w as u16, h as u16);
    let mut ctx = RenderContext::new(w, h);
    draw(&mut ctx, Affine::scale(scale));
    ctx.flush();
    let mut pixmap = Pixmap::new(w, h);
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::Alpha)
}

fn fresh(s: &PaintScene, scale: f64, options: EncodeOptions) -> Vec<u8> {
    let mut r = resources();
    raster(s, scale, |ctx, camera| {
        encode(ctx, s, &mut r, camera, options);
    })
}

/// The parser before Task 37 (allocated a `String` per call): the reference.
fn old_parse(s: &str) -> Option<Color> {
    if s == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    let h = s.strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let h: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h.to_owned(),
        _ => return None,
    };
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let a = if h.len() == 8 { byte(6)? } else { 255 };
    Some(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, a))
}

fn bits(c: Option<Color>) -> Option<[u32; 4]> {
    c.map(|c| c.components.map(f32::to_bits))
}

#[test]
fn parse_matches_the_allocating_parser() {
    let alphabet: Vec<char> = "0123456789abcdefABCDEFgGxz #é€".chars().collect();
    let mut seed = 0x2545_f491_u32;
    let mut cases = vec![
        String::new(),
        "#".into(),
        "transparent".into(),
        "Transparent".into(),
        "#transparent".into(),
        " #fff".into(),
        "#fff ".into(),
        "#ééé".into(),
        "#éé".into(),
        "#€".into(),
        "#+12".into(),
        "#-1-2-3".into(),
    ];
    for len in 0..=9 {
        for _ in 0..400 {
            let mut s = String::from("#");
            for _ in 0..len {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                s.push(alphabet[(seed >> 8) as usize % alphabet.len()]);
            }
            cases.push(s.clone());
            cases.push(s[1..].to_owned());
        }
        // Every byte value at every position of an otherwise valid color.
        for at in 0..len {
            for b in 0..=127u8 {
                let mut s: Vec<u8> = b"#a1B2c3D4e"[..=len].to_vec();
                s[at + 1] = b;
                cases.push(String::from_utf8(s).unwrap());
            }
        }
    }
    for s in &cases {
        assert_eq!(bits(color::parse(s)), bits(old_parse(s)), "{s:?}");
    }
    assert!(cases.iter().filter(|s| color::parse(s).is_some()).count() > 500);
}

#[test]
fn placeholder_colors_match_their_hex() {
    assert_eq!(
        bits(Some(PLACEHOLDER_BACKGROUND)),
        bits(old_parse("#ffe4e6"))
    );
    assert_eq!(bits(Some(MISSING_IMAGE_INK)), bits(old_parse("#9f1239")));
    assert_eq!(bits(Some(MISSING_FONT_INK)), bits(old_parse("#be123c")));
}

#[test]
fn cached_colors_equal_parsing_each_string() {
    let s = mixed();
    let prepared = Prepared::new(&s);
    let parsed = |v: &[Option<Color>]| v.iter().map(|c| bits(*c)).collect::<Vec<_>>();
    let mut gradients = 0;
    for (i, n) in s.nodes.iter().enumerate() {
        let lookup = prepared.cached(i, n);
        let c = lookup.get();
        assert_eq!(bits(c.fill), bits(old_parse(n.fill.as_solid())), "{}", n.id);
        let strokes: Vec<_> = n.stroke.iter().flat_map(|s| s.color.iter()).collect();
        let want: Vec<_> = strokes.iter().map(|c| bits(old_parse(c))).collect();
        assert_eq!(parsed(c.strokes), want, "{} strokes", n.id);
        let want: Vec<_> = n.shadow.iter().map(|s| bits(old_parse(&s.color))).collect();
        assert_eq!(parsed(c.shadows), want, "{} shadows", n.id);
        let stops = match &n.fill {
            fagent_layout::Paint::Gradient(
                fagent_layout::Gradient::Linear { stops, .. }
                | fagent_layout::Gradient::Radial { stops, .. },
            ) => {
                gradients += 1;
                stops.clone()
            }
            fagent_layout::Paint::Solid(_) => Vec::new(),
        };
        let want: Vec<_> = stops.iter().map(|(_, c)| bits(old_parse(c))).collect();
        assert_eq!(parsed(c.stops), want, "{} stops", n.id);
    }
    assert_eq!(gradients, 3);
}

#[test]
fn one_prepared_draws_like_a_fresh_encode_at_every_scale() {
    let s = mixed();
    let prepared = Prepared::new(&s);
    let mut r = resources();
    for options in options() {
        for scale in [1.0, 0.5, 2.0] {
            let want = fresh(&s, scale, options);
            for round in 0..2 {
                let got = raster(&s, scale, |ctx, camera| {
                    encode_prepared(ctx, &s, &prepared, &mut r, camera, options);
                });
                assert!(got == want, "{options:?} scale {scale} round {round}");
            }
        }
    }
}

#[test]
fn cached_paths_equal_node_paths() {
    let s = mixed();
    let prepared = Prepared::new(&s);
    for (i, n) in s.nodes.iter().enumerate() {
        let path = prepared.cached(i, n).get().path().clone();
        assert_eq!(
            path.elements(),
            geometry::node_path(n).elements(),
            "{}",
            n.id
        );
        // Built once: a second lookup returns the same buffer.
        let again = prepared.cached(i, n).get().path() as *const _;
        assert!(std::ptr::eq(prepared.cached(i, n).get().path(), again));
    }
}

/// The count safety net on an unsupported edited node list: a node that gained a stroke
/// and a shadow (and changed fill) and one that lost its shadows have run counts that
/// disagree with the cache, so they are parsed afresh instead of slicing it; the draw
/// does not panic and, as no other node changed, equals a fresh encode. Same-count
/// edits are not detected (see `Prepared`), so they are not tested here.
#[test]
fn count_mismatches_are_parsed_afresh() {
    let a = mixed();
    let prepared = Prepared::new(&a);
    let mut b = a.clone();
    let edited = json!({"fill": "#0af", "stroke": {"color": ["#f0f", "#0f0", "#00f", "#ff0"],
        "width": [2, 1, 2, 1], "align": "center"},
        "shadow": [{"x": 3, "y": 3, "blur": 2, "spread": 0, "color": "#00000080"}]});
    let g2c = b.nodes.iter().position(|n| n.id == "g2c").unwrap();
    let edited = node(
        "g2c",
        Some("g2"),
        "rectangle",
        [70.0, 10.0, 20.0, 20.0],
        edited,
    );
    b.nodes[g2c] = serde_json::from_value(edited).unwrap();
    let g1 = b.nodes.iter().position(|n| n.id == "g1").unwrap();
    b.nodes[g1].shadow.clear();
    assert!(b.nodes[g2c].stroke.is_some() && a.nodes[g2c].stroke.is_none());
    let mut r = resources();
    for options in options() {
        for scale in [1.0, 2.0] {
            let want = fresh(&b, scale, options);
            let got = raster(&b, scale, |ctx, camera| {
                encode_prepared(ctx, &b, &prepared, &mut r, camera, options);
            });
            assert!(got == want, "{options:?} scale {scale}");
        }
    }
    let lookup = prepared.cached(g2c, &b.nodes[g2c]);
    assert!(matches!(lookup, crate::prepared::Lookup::Miss { .. }));
    let c = lookup.get();
    assert_eq!((c.strokes.len(), c.shadows.len()), (4, 1));
    assert_eq!(bits(c.fill), bits(old_parse("#0af")));
}

/// A node that gained an extra stroke has a longer color run (4 per stroke): parsed
/// afresh, drawn like a fresh encode.
#[test]
fn an_added_extra_stroke_is_parsed_afresh() {
    let a = mixed();
    let prepared = Prepared::new(&a);
    let mut b = a.clone();
    let i = b.nodes.iter().position(|n| n.stroke.is_some()).unwrap();
    let mut extra = b.nodes[i].stroke.clone().unwrap();
    extra.color = ["#ff0000"; 4].map(String::from);
    extra.align = "outside".into();
    b.nodes[i].extra_strokes.push(extra);
    let lookup = prepared.cached(i, &b.nodes[i]);
    assert!(matches!(lookup, crate::prepared::Lookup::Miss { .. }));
    assert_eq!(lookup.get().strokes.len(), 8);
    let mut r = resources();
    let options = EncodeOptions::default();
    let got = raster(&b, 1.0, |ctx, camera| {
        encode_prepared(ctx, &b, &prepared, &mut r, camera, options);
    });
    assert!(got == fresh(&b, 1.0, options));
    assert!(got != fresh(&a, 1.0, options), "the extra stroke paints");
}

/// Every fill finds its own colors in the run, however many the ones before it have.
#[test]
fn each_fill_has_its_own_colors() {
    let mut b = mixed();
    let i = b.nodes.iter().position(|n| !n.shadow.is_empty()).unwrap();
    let before = Prepared::new(&b);
    let fade = json!({"type": "linear", "stops": [[0, "#010203"], [0.5, "bad"], [1, "#040506"]]});
    let fade: fagent_layout::Paint = serde_json::from_value(fade).unwrap();
    b.nodes[i].fill = "#0a0b0c".into();
    b.nodes[i].extra_fills = vec![fade, "#070809".into()];
    let gained = before.cached(i, &b.nodes[i]);
    assert!(matches!(gained, crate::prepared::Lookup::Miss { .. }));
    let prepared = Prepared::new(&b);
    let known = prepared.cached(i, &b.nodes[i]);
    assert!(matches!(known, crate::prepared::Lookup::Hit(_)));
    for lookup in [gained, known] {
        let fills = lookup.get().fills().map(|fill| {
            let stops: Vec<_> = fill.stops.iter().map(|c| bits(*c)).collect();
            (bits(fill.solid), stops)
        });
        let [a, b, c, d] = ["#0a0b0c", "#010203", "#040506", "#070809"].map(|c| bits(old_parse(c)));
        let want = [(a, vec![]), (None, vec![b, None, c]), (d, vec![])];
        assert_eq!(fills.collect::<Vec<_>>(), want);
    }
}

const _: () = {
    const fn send_sync<T: Send + Sync>() {}
    send_sync::<Prepared>();
};

#[test]
fn heap_bytes_grow_once_with_the_built_paths() {
    let s = mixed();
    let prepared = Prepared::new(&s);
    let mut r = resources();
    let before = prepared.heap_bytes();
    let draw = |r: &mut Resources| {
        raster(&s, 1.0, |ctx, camera| {
            encode_prepared(ctx, &s, &prepared, r, camera, EncodeOptions::default());
        })
    };
    draw(&mut r);
    let first = prepared.heap_bytes();
    draw(&mut r);
    assert!(first > before, "{before} -> {first}");
    assert_eq!(prepared.heap_bytes(), first);
}
