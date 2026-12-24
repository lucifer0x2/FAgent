//! `--scale` fixtures (Task 52 phase 3, AC 5 and 7): large boards generated in memory as
//! computed scene-3 frames and inserted per frame through `Model::insert_scene`, so no
//! compute runs. Synthetic content only; nothing is read from or written to a data root.
//!
//! - `nested`: landing-page frames (1440 px wide, 9 sections of 8 cards, 442 nodes each:
//!   clipping frames, rounded cards with strokes and shadows, greeked text, buttons) in a
//!   grid; 200k and 1M nodes differ only in the frame count.
//! - `flat`: one frame whose 200k direct children are 40 × 24 boxes in a wrap grid of
//!   `columns`: 16 columns is a long list (consecutive children are compact blocks), 448
//!   a square grid (a run of consecutive children is a one-row strip).
use crate::fixture::{self, FONTS};
use fagent_engine_wasm::{Model, Placement};
use serde_json::{json, Value};

/// Frame grid gap, scene px (as `board.rs`).
const GAP: f64 = 200.0;

pub enum Shape {
    Nested { frames: usize },
    Flat { children: usize, columns: usize },
}

pub struct Spec {
    pub name: &'static str,
    pub shape: Shape,
}

pub const SPECS: [Spec; 4] = [
    Spec {
        name: "nested_200k",
        shape: Shape::Nested { frames: 453 },
    },
    Spec {
        name: "nested_1m",
        shape: Shape::Nested { frames: 2263 },
    },
    Spec {
        name: "flat_list_200k",
        shape: Shape::Flat {
            children: 200_000,
            columns: 16,
        },
    },
    Spec {
        name: "flat_grid_200k",
        shape: Shape::Flat {
            children: 200_000,
            columns: 448,
        },
    },
];

const PALETTE: [&str; 8] = [
    "#e8eefc", "#fdf2e9", "#eaf7ef", "#f6e9f7", "#fff8db", "#e6f4f8", "#f1f1f4", "#fbe9ec",
];
const INK: [&str; 4] = ["#1d2433", "#355f52", "#6b2737", "#2c3e75"];

/// Builds the nodes of one frame: `node(id, parent, kind, [x, y, w, h], extra)`.
struct Frame {
    id: String,
    nodes: Vec<Value>,
    next: usize,
}

impl Frame {
    fn new(id: String) -> Self {
        Self {
            id,
            nodes: Vec::new(),
            next: 0,
        }
    }

    fn node(&mut self, parent: Option<&str>, kind: &str, b: [f64; 4], extra: Value) -> String {
        let id = format!("{}-n{}", self.id, self.next);
        self.next += 1;
        let mut n = json!({
            "id": id, "parentId": parent, "kind": kind,
            "bounds": {"x": b[0], "y": b[1], "width": b[2], "height": b[3]},
            "lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24, "assetId": null,
            "fit": "contain", "opacity": 1, "clip": false, "radius": 0, "crop": null,
            "fill": "transparent"
        });
        if let (Value::Object(n), Value::Object(extra)) = (&mut n, extra) {
            n.extend(extra);
        }
        self.nodes.push(n);
        id
    }

    /// One greeked-or-glyph text node with `lines` lines of `width` px.
    fn text(&mut self, parent: &str, b: [f64; 4], size: f64, lines: usize, ink: &str) -> String {
        let lh = (size * 1.4).round();
        let lines: Vec<Value> = (0..lines)
            .map(|l| {
                json!({"text": "Synthetic copy", "x": 0, "y": size + lh * l as f64,
                    "width": b[2] * if l % 2 == 0 { 0.92 } else { 0.64 }})
            })
            .collect();
        self.node(
            Some(parent),
            "text",
            b,
            json!({"lines": lines, "fontId": FONTS[0].id, "fontSize": size,
                "lineHeight": lh, "fill": ink}),
        )
    }

    fn scene(self, width: f64, height: f64) -> String {
        let font = &FONTS[0];
        json!({
            "schemaVersion": 3, "coordinateSpace": "css-px",
            "provenance": {"projectId": "scale", "revision": 1, "frameId": self.id,
                "viewport": {"width": width, "height": height}, "theme": "default",
                "state": "default", "sceneVersion": "bench", "rendererVersion": "bench",
                "sourceSceneKey": self.id, "fontManifestHash": "", "assetManifestHash": ""},
            "nodes": self.nodes,
            "fonts": [{"id": font.id, "family": "Lato", "hash": fixture::sha256_hex(font.bytes),
                "url": ""}],
            "assets": [], "diagnostics": []
        })
        .to_string()
    }
}

const FRAME_W: f64 = 1440.0;
const SECTIONS: usize = 9;
const CARDS: usize = 8;
const SECTION_H: f64 = 320.0;

/// A landing-page frame: 9 sections of 8 cards, 442 nodes.
fn nested_frame(f: usize) -> (String, f64, f64) {
    let mut fr = Frame::new(format!("s{f}"));
    let height = 80.0 + SECTIONS as f64 * SECTION_H;
    let root = fr.node(
        None,
        "frame",
        [0.0, 0.0, FRAME_W, height],
        json!({"fill": "#ffffff", "clip": true}),
    );
    for s in 0..SECTIONS {
        let y = 40.0 + s as f64 * SECTION_H;
        let fill = PALETTE[(f + s) % PALETTE.len()];
        let section = fr.node(
            Some(&root),
            "frame",
            [40.0, y, FRAME_W - 80.0, SECTION_H - 20.0],
            json!({"fill": fill, "radius": 16, "clip": s % 3 == 0}),
        );
        let card_w = (FRAME_W - 80.0 - 24.0 * (CARDS as f64 + 1.0)) / CARDS as f64;
        for c in 0..CARDS {
            let x = 64.0 + c as f64 * (card_w + 24.0);
            let mut card = json!({"fill": "#ffffff", "radius": 12, "clip": c % 2 == 0});
            if c % 3 == 0 {
                card["stroke"] = json!({"color": ["#d0d5dd", "#d0d5dd", "#d0d5dd", "#d0d5dd"],
                    "width": [1, 1, 1, 1], "align": "inside"});
            }
            if c % 4 == 1 {
                card["shadow"] =
                    json!([{"x": 0, "y": 4, "blur": 12, "spread": 0, "color": "#1d24331f"}]);
            }
            let card = fr.node(Some(&section), "frame", [x, y + 24.0, card_w, 252.0], card);
            let ink = INK[(s + c) % INK.len()];
            fr.node(
                Some(&card),
                "frame",
                [x, y + 24.0, card_w, 96.0],
                json!({"fill": PALETTE[(c + 3) % PALETTE.len()]}),
            );
            fr.text(
                &card,
                [x + 12.0, y + 132.0, card_w - 24.0, 22.0],
                16.0,
                1,
                ink,
            );
            fr.text(
                &card,
                [x + 12.0, y + 160.0, card_w - 24.0, 40.0],
                12.0,
                2,
                "#5b6170",
            );
            let button = fr.node(
                Some(&card),
                "frame",
                [x + 12.0, y + 216.0, 96.0, 32.0],
                json!({"fill": ink, "radius": 8}),
            );
            fr.text(
                &button,
                [x + 24.0, y + 224.0, 72.0, 16.0],
                12.0,
                1,
                "#ffffff",
            );
        }
    }
    (fr.scene(FRAME_W, height), FRAME_W, height)
}

const CELL: (f64, f64) = (40.0, 24.0);
const PITCH: (f64, f64) = (48.0, 32.0);

/// One frame with `children` direct children in a wrap grid of `columns`.
fn flat_frame(children: usize, columns: usize) -> (String, f64, f64) {
    let mut fr = Frame::new("flat".into());
    let rows = children.div_ceil(columns);
    let (w, h) = (
        16.0 + columns as f64 * PITCH.0,
        16.0 + rows as f64 * PITCH.1,
    );
    let root = fr.node(
        None,
        "frame",
        [0.0, 0.0, w, h],
        json!({"fill": "#ffffff", "clip": true}),
    );
    for i in 0..children {
        let (col, row) = ((i % columns) as f64, (i / columns) as f64);
        let fill = PALETTE[(i * 7 + i / columns) % PALETTE.len()];
        let mut extra = json!({"fill": fill});
        if i % 5 == 0 {
            extra["radius"] = json!(6);
        }
        fr.node(
            Some(&root),
            "frame",
            [16.0 + col * PITCH.0, 16.0 + row * PITCH.1, CELL.0, CELL.1],
            extra,
        );
    }
    (fr.scene(w, h), w, h)
}

/// A model with the fixture's frames inserted, committed and placed in a grid of about
/// the device's aspect; returns it with the total node count.
pub fn build(spec: &Spec, aspect: f64) -> (Model, usize) {
    let mut model = Model::new();
    let font = &FONTS[0];
    model
        .load_font(font.id, &fixture::sha256_hex(font.bytes), font.bytes)
        .expect("font");
    let frames: Box<dyn Iterator<Item = (String, f64, f64)>> = match spec.shape {
        Shape::Nested { frames } => Box::new((0..frames).map(nested_frame)),
        Shape::Flat { children, columns } => {
            Box::new(std::iter::once(flat_frame(children, columns)))
        }
    };
    let count = match spec.shape {
        Shape::Nested { frames } => frames,
        Shape::Flat { .. } => 1,
    };
    // Columns so the board's aspect is about the device's (frames are all alike).
    let (fw, fh) = match spec.shape {
        Shape::Nested { .. } => (FRAME_W, 80.0 + SECTIONS as f64 * SECTION_H),
        Shape::Flat { .. } => (1.0, 1.0),
    };
    let columns = ((count as f64 * aspect * (fh + GAP) / (fw + GAP))
        .sqrt()
        .round() as usize)
        .clamp(1, count);
    let mut layout = Vec::new();
    let mut nodes = 0;
    for (k, (scene, w, h)) in frames.enumerate() {
        let summary = model.insert_scene(&scene).expect("insert_scene");
        nodes += summary.node_count;
        layout.push(Placement {
            id: summary.frame_id,
            x: (k % columns) as f64 * (w + GAP),
            y: (k / columns) as f64 * (h + GAP),
            width: w,
            height: h,
        });
    }
    model.set_layout(layout.clone());
    for p in &layout {
        assert!(model.commit(&p.id), "commit {}", p.id);
    }
    model.set_layout(layout);
    (model, nodes)
}
