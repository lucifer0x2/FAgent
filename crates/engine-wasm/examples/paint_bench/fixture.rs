//! Synthetic schema-4 snapshot: a Rust port of `web/tests/engine-load-fixture.mjs`
//! (masters nav/button/card/footer, landing-page screens with instance overrides, four
//! fonts, one stripes image, the shared `paper` color token) plus a `showcase` master
//! whose children exercise every paint path: linear and radial gradients, a dashed
//! stroke, per-side stroke colors, drop and inset shadows, group opacity, clipping and
//! text decoration. Synthetic content only; nothing is read from a user data root.
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub struct FontFile {
    pub id: &'static str,
    family: &'static str,
    weight: u16,
    style: &'static str,
    pub bytes: &'static [u8],
}

pub const FONTS: [FontFile; 4] = [
    FontFile {
        id: "font_lato",
        family: "Lato",
        weight: 400,
        style: "normal",
        bytes: include_bytes!("../../../../fixtures/fonts/Lato-Regular.ttf"),
    },
    FontFile {
        id: "font_lato_bold",
        family: "Lato",
        weight: 700,
        style: "normal",
        bytes: include_bytes!("../../../../fixtures/fonts/Lato-Bold.ttf"),
    },
    FontFile {
        id: "font_lato_italic",
        family: "Lato",
        weight: 400,
        style: "italic",
        bytes: include_bytes!("../../../../fixtures/fonts/Lato-Italic.ttf"),
    },
    FontFile {
        id: "font_noto",
        family: "Noto Sans",
        weight: 400,
        style: "normal",
        bytes: include_bytes!("../../../../renderer/fonts/NotoSans.ttf"),
    },
];

pub const IMAGE_ID: &str = "img_stripes";
pub const IMAGE_SIZE: (u32, u32) = (320, 120);

const COPY: [&str; 4] = [
    "Plan, review and ship design changes with live previews, shared tokens and precise layout.",
    "Every frame keeps its own revision, so agents and people can edit the same board safely.",
    "Components, themes and variable fonts resolve on the server before any pixel is drawn.",
    "Large boards stay responsive: unchanged frames are reused and only edited ones recompute.",
];

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Opaque RGBA8 stripes like `web/tests/fixture-png.mjs` (premultiplied = straight).
pub fn stripes() -> Vec<u8> {
    let (w, h) = IMAGE_SIZE;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let on = (x >> 1) % 2 == (y >> 3) % 2;
            rgba.extend_from_slice(if on {
                &[53, 95, 82, 255]
            } else {
                &[231, 238, 233, 255]
            });
        }
    }
    rgba
}

/// A root frame to compute: id and the viewport `compute` is asked for.
pub struct RootFrame {
    pub id: String,
    pub width: f64,
    pub height: f64,
}

pub struct Fixture {
    pub json: String,
    pub frames: Vec<RootFrame>,
    pub authored_nodes: usize,
}

struct Builder {
    nodes: Vec<Value>,
    sort: i64,
}

fn paper() -> Value {
    json!({"tokenId": "paper"})
}

impl Builder {
    fn node(&mut self, id: &str, kind: &str, parent: Option<&str>, props: Value) {
        self.sort += 1;
        self.nodes
            .push(json!({"id": id, "parentId": parent, "sortKey": self.sort,
            "kind": kind, "props": props}));
    }

    fn text(&mut self, id: &str, parent: &str, value: &str, font: &str, size: u32, extra: Value) {
        let mut props = json!({"name": id, "text": value, "width": "fill", "height": "hug",
            "fontId": font, "fontSize": size, "lineHeight": (f64::from(size) * 1.4).round(),
            "fill": "#1d2433"});
        merge(&mut props, extra);
        self.node(id, "text", Some(parent), props);
    }

    fn components(&mut self) {
        let c = Some("components");
        self.node("components", "page", None, json!({"name": "Components"}));
        self.node(
            "button",
            "frame",
            c,
            json!({"name": "Button", "component": {"name": "Button"},
            "x": 0, "y": 0, "width": 140, "height": 40, "radius": 8, "fill": "#1672e8",
            "layout": {"mode": "row", "align": "center", "padding": 10, "gap": 8}}),
        );
        self.text(
            "button-label",
            "button",
            "Get started",
            "font_lato_bold",
            14,
            json!({"fill": paper()}),
        );
        self.node(
            "card",
            "frame",
            c,
            json!({"name": "Card", "component": {"name": "Card"},
            "x": 200, "y": 0, "width": 312, "height": "hug", "radius": 12, "fill": paper(),
            "stroke": {"color": "#c9d3e0", "width": 1},
            "shadow": [{"x": 0, "y": 4, "blur": 12, "color": "#1d2433"}],
            "layout": {"mode": "column", "padding": 16, "gap": 10}}),
        );
        self.node(
            "card-media",
            "image",
            Some("card"),
            json!({"name": "Media", "width": "fill",
            "height": 150, "radius": 8, "assetId": IMAGE_ID, "fit": "cover"}),
        );
        self.text(
            "card-title",
            "card",
            "Card title",
            "font_lato_bold",
            18,
            json!({}),
        );
        self.text(
            "card-body",
            "card",
            COPY[0],
            "font_noto",
            14,
            json!({"fill": "#505b6b"}),
        );
        self.node(
            "card-meta",
            "frame",
            Some("card"),
            json!({"name": "Meta", "width": "fill",
            "height": 40, "layout": {"mode": "row", "align": "center", "gap": 8}}),
        );
        self.text(
            "card-tag",
            "card-meta",
            "Updated today",
            "font_lato_italic",
            12,
            json!({"fill": "#6b7686"}),
        );
        self.node(
            "card-cta",
            "instance",
            Some("card-meta"),
            json!({"componentId": "button"}),
        );
        self.node(
            "nav",
            "frame",
            c,
            json!({"name": "Nav", "component": {"name": "Nav"},
            "x": 0, "y": 600, "width": 1440, "height": 72, "fill": paper(),
            "layout": {"mode": "row", "align": "center", "padding": 24, "gap": 32}}),
        );
        self.text(
            "nav-logo",
            "nav",
            "Fagent Studio",
            "font_lato_bold",
            20,
            json!({"width": 220}),
        );
        for (i, label) in ["Product", "Pricing", "Docs", "Blog", "Company"]
            .iter()
            .enumerate()
        {
            self.text(
                &format!("nav-link-{i}"),
                "nav",
                label,
                "font_lato",
                15,
                json!({"width": 120}),
            );
        }
        self.node(
            "nav-cta",
            "instance",
            Some("nav"),
            json!({"componentId": "button"}),
        );
        self.node(
            "footer",
            "frame",
            c,
            json!({"name": "Footer", "component": {"name": "Footer"},
            "x": 0, "y": 800, "width": 1440, "height": "hug", "fill": "#0f172a",
            "layout": {"mode": "column", "padding": 48, "gap": 12}}),
        );
        self.text(
            "footer-title",
            "footer",
            "Fagent Studio",
            "font_lato_bold",
            22,
            json!({"fill": paper()}),
        );
        self.text(
            "footer-copy",
            "footer",
            COPY[1],
            "font_noto",
            14,
            json!({"fill": "#cbd5e1"}),
        );
        self.text(
            "footer-legal",
            "footer",
            "© Example Inc. All rights reserved.",
            "font_lato",
            12,
            json!({"fill": "#94a3b8"}),
        );
        self.showcase();
    }

    /// One master exercising every paint path the encoder has.
    fn showcase(&mut self) {
        let s = Some("showcase");
        let tile = |extra: Value| {
            let mut props = json!({"width": 120, "height": 80, "radius": 10});
            merge(&mut props, extra);
            props
        };
        self.node(
            "showcase",
            "frame",
            Some("components"),
            json!({"name": "Showcase",
            "component": {"name": "Showcase"}, "x": 0, "y": 1200, "width": 1440,
            "height": "hug", "fill": "#ffffff",
            "layout": {"mode": "row", "align": "center", "padding": 24, "gap": 16}}),
        );
        self.node(
            "sc-linear",
            "rectangle",
            s,
            tile(json!({"fill": {"type": "linear",
            "angle": 135, "stops": [[0, "#1672e8"], [0.5, "#7c3aed"], [1, "#f59e0b"]]}})),
        );
        self.node(
            "sc-radial",
            "rectangle",
            s,
            tile(json!({"fill": {"type": "radial",
            "center": [0.3, 0.4], "stops": [[0, "#ffffff"], [1, "#1672e8"]]}})),
        );
        self.node(
            "sc-dashed",
            "rectangle",
            s,
            tile(json!({"fill": paper(),
            "stroke": {"color": "#1d2433", "width": 2, "dash": [6, 3]}})),
        );
        self.node(
            "sc-sides",
            "rectangle",
            s,
            tile(json!({"fill": "#f6f8fb", "radius": 0,
            "stroke": {"color": ["#ef4444", "#22c55e", "#3b82f6", "#eab308"],
                "width": [1, 2, 3, 4]}})),
        );
        self.node(
            "sc-shadows",
            "rectangle",
            s,
            tile(json!({"fill": "#eef3f8", "shadow": [
            {"x": 0, "y": 6, "blur": 16, "spread": 2, "color": "#1d243340"},
            {"x": 2, "y": 2, "blur": 6, "color": "#1d243380", "inset": true}]})),
        );
        self.node(
            "sc-faded",
            "frame",
            s,
            tile(json!({"fill": "#1672e8", "opacity": 0.6,
            "width": 160, "layout": {"mode": "column", "padding": 8, "gap": 4}})),
        );
        self.text(
            "sc-faded-label",
            "sc-faded",
            "Group opacity",
            "font_lato_bold",
            14,
            json!({"fill": paper()}),
        );
        self.node(
            "sc-faded-bar",
            "rectangle",
            Some("sc-faded"),
            json!({"width": "fill",
            "height": 12, "radius": 6, "fill": "#ffffff"}),
        );
        self.node(
            "sc-clip",
            "frame",
            s,
            tile(json!({"fill": "#eef3f8", "clip": true})),
        );
        self.node(
            "sc-clip-inner",
            "rectangle",
            Some("sc-clip"),
            json!({"x": 60, "y": 40,
            "width": 120, "height": 80, "radius": 12, "fill": "#f59e0b"}),
        );
        self.text(
            "sc-underline",
            "showcase",
            "Underlined label",
            "font_lato",
            16,
            json!({"width": 160, "textDecoration": "underline", "fill": "#1672e8"}),
        );
        self.text(
            "sc-strike",
            "showcase",
            "Struck price",
            "font_lato_italic",
            16,
            json!({"width": 160, "textDecoration": "line-through"}),
        );
    }

    /// One landing-page-like root frame: nav, hero, a card grid, a showcase, an article
    /// and a footer.
    fn screen(&mut self, page: &str, index: usize, rows: usize) -> String {
        let id = format!("{page}-f{index}");
        let at = |s: &str| format!("{id}-{s}");
        self.node(
            &id,
            "frame",
            Some(page),
            json!({"name": format!("Screen {}", index + 1),
            "width": 1440, "height": "hug", "fill": "#f6f8fb",
            "layout": {"mode": "column", "gap": 0}}),
        );
        self.node(
            &at("nav"),
            "instance",
            Some(&id),
            json!({"componentId": "nav"}),
        );
        let hero = at("hero");
        self.node(
            &hero,
            "frame",
            Some(&id),
            json!({"name": "Hero", "width": "fill",
            "height": "hug", "fill": "#eef3f8",
            "layout": {"mode": "column", "padding": 64, "gap": 16}}),
        );
        let h1 = format!("Screen {}: ship design changes faster", index + 1);
        self.text(&at("h1"), &hero, &h1, "font_lato_bold", 48, json!({}));
        self.text(
            &at("sub"),
            &hero,
            COPY[index % COPY.len()],
            "font_lato",
            20,
            json!({"fill": "#505b6b"}),
        );
        let ctas = at("ctas");
        self.node(
            &ctas,
            "frame",
            Some(&hero),
            json!({"name": "Actions", "width": "fill",
            "height": 48, "layout": {"mode": "row", "gap": 12}}),
        );
        self.node(
            &at("cta-a"),
            "instance",
            Some(&ctas),
            json!({"componentId": "button"}),
        );
        self.node(
            &at("cta-b"),
            "instance",
            Some(&ctas),
            json!({"componentId": "button",
            "overrides": {"button-label": {"text": "Book a demo"}}}),
        );
        let grid = at("grid");
        self.node(
            &grid,
            "frame",
            Some(&id),
            json!({"name": "Grid", "width": "fill",
            "height": "hug", "layout": {"mode": "column", "padding": 48, "gap": 24}}),
        );
        for r in 0..rows {
            let row = format!("{id}-row{r}");
            self.node(
                &row,
                "frame",
                Some(&grid),
                json!({"name": format!("Row {r}"),
                "width": "fill", "height": "hug", "layout": {"mode": "row", "gap": 24}}),
            );
            for c in 0..4 {
                let title = format!("Feature {}.{} on screen {}", r + 1, c + 1, index + 1);
                self.node(
                    &format!("{row}-c{c}"),
                    "instance",
                    Some(&row),
                    json!({
                    "componentId": "card", "overrides": {
                        "card-title": {"text": title},
                        "card-body": {"text": COPY[(r + c + index) % COPY.len()]}}}),
                );
            }
        }
        self.node(
            &at("showcase"),
            "instance",
            Some(&id),
            json!({"componentId": "showcase",
            "overrides": {"sc-underline": {"text": format!("Screen {} link", index + 1)}}}),
        );
        let article = at("article");
        self.node(
            &article,
            "frame",
            Some(&id),
            json!({"name": "Article", "width": "fill",
            "height": "hug", "fill": paper(),
            "layout": {"mode": "column", "padding": 64, "gap": 12}}),
        );
        for p in 0..3 {
            let body = format!("{} {} {}", COPY[p], COPY[(p + 1) % 4], COPY[(p + 2) % 4]);
            self.text(
                &at(&format!("p{p}")),
                &article,
                &body,
                "font_noto",
                16,
                json!({}),
            );
        }
        self.text(
            &at("quote"),
            &article,
            COPY[3],
            "font_lato_italic",
            22,
            json!({"fill": "#1672e8"}),
        );
        self.node(
            &at("footer"),
            "instance",
            Some(&id),
            json!({"componentId": "footer"}),
        );
        id
    }
}

fn merge(props: &mut Value, extra: Value) {
    let target: &mut Map<String, Value> = props.as_object_mut().expect("props object");
    for (k, v) in extra.as_object().expect("extra object") {
        target.insert(k.clone(), v.clone());
    }
}

/// Frame counts per page summing to `frames`, uneven like a real project (`pageSizes`).
fn page_sizes(frames: usize, pages: usize) -> Vec<usize> {
    let pages = pages.clamp(1, frames.max(1));
    let weights: Vec<usize> = (0..pages).map(|i| 1 + (i * 7) % 5).collect();
    let total: usize = weights.iter().sum();
    let mut sizes: Vec<usize> = weights
        .iter()
        .map(|w| (w * frames / total).max(1))
        .collect();
    let mut i = 0;
    while sizes.iter().sum::<usize>() < frames {
        sizes[i % pages] += 1;
        i += 1;
    }
    while sizes.iter().sum::<usize>() > frames {
        let max = sizes.iter().enumerate().max_by_key(|(_, s)| **s).unwrap().0;
        sizes[max] -= 1;
    }
    sizes
}

pub fn build(frames: usize) -> Fixture {
    let mut b = Builder {
        nodes: Vec::new(),
        sort: 0,
    };
    b.components();
    let mut roots: Vec<RootFrame> = Vec::new();
    for (p, count) in page_sizes(frames, 10).into_iter().enumerate() {
        let page = format!("pg-{p}");
        b.node(
            &page,
            "page",
            None,
            json!({"name": format!("Page {}", p + 1)}),
        );
        for f in 0..count {
            let id = b.screen(&page, f, 2 + (f + p) % 3);
            roots.push(RootFrame {
                id,
                width: 1440.0,
                height: 900.0,
            });
        }
    }
    // Masters last: the All pages board shows them too.
    for (id, width, height) in [
        ("button", 140.0, 40.0),
        ("card", 312.0, 900.0),
        ("nav", 1440.0, 72.0),
        ("footer", 1440.0, 900.0),
        ("showcase", 1440.0, 900.0),
    ] {
        roots.push(RootFrame {
            id: id.into(),
            width,
            height,
        });
    }
    let fonts: Vec<Value> = FONTS
        .iter()
        .map(|f| {
            json!({"id": f.id, "family": f.family, "weight": f.weight, "style": f.style,
                "assetId": null, "bundledId": f.id, "contentHash": sha256_hex(f.bytes),
                "license": "OFL", "status": "ready"})
        })
        .collect();
    let image = stripes();
    let hash = sha256_hex(&image);
    let (w, h) = IMAGE_SIZE;
    let authored_nodes = b.nodes.len();
    let snapshot = json!({
        "schemaVersion": 4, "projectId": "paint-bench", "slug": "paint-bench",
        "name": "Paint bench fixture", "revision": 1, "nodes": b.nodes,
        "tokens": [{"id": "paper", "name": "Paper", "type": "color", "value": "#ffffff"}],
        "styles": [],
        "assets": [{"id": IMAGE_ID, "contentHash": hash, "mediaType": "image/png",
            "byteSize": image.len(), "relativeKey": format!("{hash}.png"),
            "width": w, "height": h, "status": "ready"}],
        "fonts": fonts,
        "retention": {"oldestCommitRevision": 0, "idempotencyPolicy": "bounded"}
    });
    Fixture {
        json: snapshot.to_string(),
        frames: roots,
        authored_nodes,
    }
}
