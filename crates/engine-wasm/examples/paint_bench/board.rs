//! The worker's native path on the fixture: snapshot → fonts/image → `compute` → `commit`
//! → `set_layout`, then board views and `vello_cpu` rendering of what `draw` records.
use crate::fixture::{self, Fixture};
use fagent_engine_wasm::{draw, Backdrop, DrawStats, Model, Placement, View};
use fagent_paint_vello::vello_common::peniko::ImageAlphaType;
use fagent_paint_vello::{pixmap_source, StandIn};
use serde_json::Value;
use std::time::Instant;
use vello_cpu::{Pixmap, RenderContext};

pub const REVISION: u64 = 1;
const COLUMNS: usize = 8;
const GAP: f64 = 200.0;

pub fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

/// A model with the snapshot accepted and every font and the image loaded.
pub fn loaded(fx: &Fixture) -> Model {
    let mut model = Model::new();
    model.load_snapshot(&fx.json).expect("snapshot");
    for font in &fixture::FONTS {
        let hash = fixture::sha256_hex(font.bytes);
        model.load_font(font.id, &hash, font.bytes).expect("font");
    }
    let (w, h) = fixture::IMAGE_SIZE;
    model.add_image(
        fixture::IMAGE_ID,
        pixmap_source(fixture::stripes(), w, h).expect("image"),
    );
    model
}

/// Content digests by frame (`frame_keys`, which also resolves the snapshot once).
pub fn digests(model: &Model, fx: &Fixture) -> Vec<String> {
    let request: Vec<Value> = fx
        .frames
        .iter()
        .map(|f| serde_json::json!({"frameId": f.id, "width": f.width, "height": f.height}))
        .collect();
    let keys = model
        .frame_keys(REVISION, &Value::from(request).to_string())
        .expect("frame keys");
    let keys: Vec<Value> = serde_json::from_str(&keys).expect("keys json");
    keys.iter()
        .map(|k| k["digest"].as_str().expect("frame digest").to_owned())
        .collect()
}

/// Computes every frame into staging; returns the scene node count.
pub fn compute_all(model: &mut Model, fx: &Fixture, digests: &[String]) -> usize {
    fx.frames
        .iter()
        .zip(digests)
        .map(|(f, d)| {
            let summary = model
                .compute(REVISION, &f.id, f.width, f.height, d)
                .unwrap_or_else(|e| panic!("compute {}: {e:?}", f.id));
            summary.node_count
        })
        .sum()
}

/// Commits every staged frame and places them in a grid (board order = fixture order).
pub fn commit_and_place(model: &mut Model, fx: &Fixture) {
    let mut layout = Vec::new();
    let (mut x, mut y, mut row_height) = (0.0, 0.0, 0.0f64);
    for (i, f) in fx.frames.iter().enumerate() {
        assert!(model.commit(&f.id), "commit {}", f.id);
        let summary = &model.frame(&f.id).expect("committed").summary;
        if i > 0 && i % COLUMNS == 0 {
            (x, y, row_height) = (0.0, y + row_height + GAP, 0.0);
        }
        layout.push(Placement {
            id: f.id.clone(),
            x,
            y,
            width: summary.width,
            height: summary.height,
        });
        x += summary.width + GAP;
        row_height = row_height.max(summary.height);
    }
    model.set_layout(layout);
}

/// A ready board: computed, committed and placed.
pub fn board(fx: &Fixture) -> Model {
    let mut model = loaded(fx);
    let digests = digests(&model, fx);
    compute_all(&mut model, fx, &digests);
    commit_and_place(&mut model, fx);
    model
}

pub const DEVICE: (u16, u16) = (2880, 1800);

fn device_view(scale: f64, tx: f64, ty: f64) -> View {
    View {
        scale,
        tx,
        ty,
        width: f64::from(DEVICE.0),
        height: f64::from(DEVICE.1),
        ..View::default()
    }
}

/// The placed board's size in scene px (it starts at the origin).
fn board_size(model: &Model) -> (f64, f64) {
    model.placed().fold((0.0f64, 0.0f64), |(w, h), f| {
        let p = &f.placement;
        (w.max(p.x + p.width), h.max(p.y + p.height))
    })
}

/// The board's center at `scale` in a `width` × `height` device (viewer defaults).
pub fn centered(model: &Model, scale: f64, width: f64, height: f64) -> View {
    let (w, h) = board_size(model);
    View {
        scale,
        tx: (width - w * scale) / 2.0,
        ty: (height - h * scale) / 2.0,
        width,
        height,
        ..View::default()
    }
}

/// "Fit all" in a `width` × `height` device: the whole board centered.
pub fn fit_in(model: &Model, width: f64, height: f64) -> View {
    let (w, h) = board_size(model);
    centered(model, (width / w).min(height / h), width, height)
}

/// "Fit all": the whole board centered in the device (viewer defaults: greeking and
/// analytic shadows on at this scale; node LOD off).
pub fn fit_all(model: &Model) -> View {
    fit_in(model, f64::from(DEVICE.0), f64::from(DEVICE.1))
}

/// The viewer's node level-of-detail settings for the board views (`--lod`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Lod {
    /// `set_lod` value; 0 = off.
    pub px: f64,
    /// `--own-fill`: stand-ins in their own fill only (comparison images).
    pub own_fill: bool,
    /// `--elide-clips-always`: clip elision with LOD off too, on every view including
    /// the export views (the viewer elides clips only while LOD is on).
    pub elide_always: bool,
}

impl Lod {
    pub fn apply(self, view: View) -> View {
        View {
            collapse_below_px: self.px,
            stand_in: if self.own_fill {
                StandIn::OwnFill
            } else {
                StandIn::Coverage
            },
            elide_clips_always: self.elide_always,
            ..view
        }
    }
}

/// 100% zoom at DPR 2 on the top-left corner of the first placed frame.
pub fn dpr2_frame1(model: &Model) -> View {
    let p = &model.placed().next().expect("a placed frame").placement;
    device_view(2.0, -2.0 * p.x, -2.0 * p.y)
}

/// Export-like views: every frame alone at scale 1, exact (no backdrop, no LOD).
pub fn export_views(model: &Model) -> Vec<(View, u16, u16)> {
    model
        .placed()
        .map(|f| {
            let (w, h) = f.scene.device_size(1.0).expect("frame device size");
            let view = View {
                scale: 1.0,
                tx: -f.placement.x,
                ty: -f.placement.y,
                width: f64::from(w),
                height: f64::from(h),
                greek_below_px: 0.0,
                analytic_shadows_below: 0.0,
                backdrop: Backdrop::None,
                collapse_below_px: 0.0,
                stand_in: StandIn::Coverage,
                elide_clips_always: false,
                direct: false,
                widest_blur: 0.0,
                whole_labels: false,
            };
            let px = |v: u32| u16::try_from(v).expect("frame device size fits u16");
            (view, px(w), px(h))
        })
        .collect()
}

/// `draw` into `ctx` (reset first); returns the stats and the encode ms.
pub fn encode(ctx: &mut RenderContext, model: &mut Model, view: &View) -> (DrawStats, f64) {
    ctx.reset();
    let t = Instant::now();
    let stats = draw(ctx, model, view);
    (stats, ms(t))
}

/// Flushes and renders what `ctx` recorded; returns the ms and straight RGBA8 pixels.
pub fn render(ctx: &mut RenderContext, res: &mut vello_cpu::Resources) -> (f64, Vec<u8>) {
    let mut pixmap = Pixmap::new(ctx.width(), ctx.height());
    let t = Instant::now();
    ctx.flush();
    ctx.render(&mut pixmap, res);
    let elapsed = ms(t);
    (elapsed, pixmap.take_rgba8(ImageAlphaType::Alpha))
}
