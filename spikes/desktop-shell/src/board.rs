//! The synthetic fixture board (the engine's `paint_bench` port of
//! `web/tests/engine-load-fixture.mjs`: 224 screens + 5 masters = 229 root frames by
//! default) loaded through the worker's native path: `load_snapshot` → fonts → image →
//! `frame_keys` → `compute` → `commit` → `set_layout`. Synthetic content only.
use crate::bench_board;
use crate::fixture::{self, Fixture};
use fagent_engine_wasm::Model;
use fagent_paint_vello::Image;
use std::time::Instant;

/// Screens per default board; the five masters are added by the fixture.
pub const DEFAULT_SCREENS: usize = 224;

pub struct Loaded {
    pub model: Model,
    pub frames: usize,
    pub scene_nodes: usize,
    pub compute_ms: f64,
}

/// Builds the fixture JSON for `screens` screens (+ 5 masters).
pub fn fixture(screens: usize) -> Fixture {
    fixture::build(screens)
}

/// The fixture's stripes image (opaque, so premultiplied = straight) and its size.
pub fn image_rgba() -> (Vec<u8>, u32, u32) {
    let (w, h) = fixture::IMAGE_SIZE;
    (fixture::stripes(), w, h)
}

/// A ready board whose image source belongs to the caller's backend.
pub fn load(fx: &Fixture, image: Image) -> Result<Loaded, String> {
    let mut model = Model::new();
    model
        .load_snapshot(&fx.json)
        .map_err(|e| format!("snapshot: {e:?}"))?;
    for font in &fixture::FONTS {
        let hash = fixture::sha256_hex(font.bytes);
        model
            .load_font(font.id, &hash, font.bytes)
            .map_err(|e| format!("font {}: {e:?}", font.id))?;
    }
    model.add_image(fixture::IMAGE_ID, image);
    let t = Instant::now();
    let digests = bench_board::digests(&model, fx);
    let scene_nodes = bench_board::compute_all(&mut model, fx, &digests);
    bench_board::commit_and_place(&mut model, fx);
    Ok(Loaded {
        model,
        frames: fx.frames.len(),
        scene_nodes,
        compute_ms: t.elapsed().as_secs_f64() * 1e3,
    })
}

/// Board extent in scene px (`max(x + width)`, `max(y + height)` over placed frames).
pub fn extent(model: &Model) -> (f64, f64) {
    model.placed().fold((0.0f64, 0.0f64), |(w, h), f| {
        let p = &f.placement;
        (w.max(p.x + p.width), h.max(p.y + p.height))
    })
}

/// Top-left corner of the first placed frame (the 100% view anchors there).
pub fn first_frame(model: &Model) -> (f64, f64) {
    model
        .placed()
        .next()
        .map_or((0.0, 0.0), |f| (f.placement.x, f.placement.y))
}
