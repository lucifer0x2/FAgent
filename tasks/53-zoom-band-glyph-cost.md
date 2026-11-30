# Task 53 — Glyph cost in the 0.35–0.5 zoom band: readable-size text within the draw budget

**Priority (user, 2026-11-30):** packaged at the user's request ("the zoom band 0.35–0.5 is still slow") after the Task 52 measurements. Order: after [Task 52](52-zoom-band-node-lod.md) merges.
**Status:** NOT ASSIGNED. Packaged 2026-11-30. Phase 0 is a measurement gate; no candidate direction is chosen (the user decides after phase 1).
**Depends on:** Task 52 merged to `main` (PR 1 `perf/zoom-node-lod`, PR 2 `perf/zoom-node-lod-scale`): this task builds on its `View::lod()` bands, `paint_bench --split` and `web/tests/engine-lod.mjs`. Overlaps [Task 31](31-vello-world-canvas-tiles.md) (tile cache) only through candidate E below.
**Owned scope:** `crates/paint-vello/src/` (`text.rs`, `resources.rs`, `gpu.rs`, the text branch of `encode.rs`, tests), `crates/engine-wasm/src/draw.rs` (text policy in `View`), `crates/engine-wasm/src/web/mod.rs` (text mode and options, stats), `crates/engine-wasm/examples/paint_bench/` (band split), `web/src/engine/` (flags and status fields only), `web/tests/engine-board.mjs` / `engine-lod.mjs` (per-band report), `docs/VIEWER.md`.
**Workspace:** new branch `perf/zoom-band-glyphs` from `main` after Task 52 merges; PR base `main`.
**Authority:** code, tests and docs on the branch. No new dependency and no Vello/glifo version change without the user's approval. `vello_cpu` export, the export PNG and the parity worker stay byte-identical. No Canvas2D/Konva work. Temporary data roots only. Choosing a direction, changing the greeking threshold or any default that changes viewer pixels is the user's decision.

## Context (checked in code on `perf/zoom-node-lod-scale` at `1221b99`)

**Reported (Task 52 work, 2026-11-30, not re-run here).**

- Recorded browser zoom on the `engine-board` fixture (12 frames, ~4.9k nodes, Chrome WebGPU, 1440×900 DPR 2): the slowest band is device scale 0.35–0.5, encode p50 ~43 ms with LOD (`lodPx=32`) vs ~51 ms without. Attributed to glyph outlines, which node LOD does not reach: collapse is gated off at ≥ 0.5 and its threshold ramps down approaching the gate (4 px in the band just under 0.5), so text is drawn in full.
- Phase 3 browser bench (`web/tests/engine-lod.mjs`, 50k/200k boards): zoom Fit→100% draw p95 10–16 ms, slowest draws just above device scales 0.031 and 0.125; 200k zoom latency p95 53–57 ms under load (AC 6 limit 50 ms).
- Draw budget: wheel/trackpad events every 15–17 ms; camera redraws capped at 60/s (accumulator, `DrawCap`); internal target encode + submit p95 ≤ ~12 ms.

**Measured for this package (2026-11-30).** A scratch variant of `paint_bench` (not committed) drew the default `--frames 52` board (~7k nodes) centered at fixed device scales on 2880×1800 with `--lod 32`, through `vello_cpu`, three ways: full encode, the same view with every text line greeked (`greek_below_px` = ∞, text as bars), and the null-painter walk. Apple M5, release, 21 runs, load average 11–25 (noisy; compare within a row). Encode only, ms:

| Device scale | Frames | Glyphs | Paths | Full p50 (p95) | Text as bars p50 | Walk p50 | Glyph share |
| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| 0.20 | 35 | 5,948 | 7,470 | 7.9 (8.2) | 3.9 | 0.4 | 51% |
| 0.25 | 24 | 25,427 | 26,673 | 22.3 (25.4) | 5.3 | 1.6 | 76% |
| 0.30 | 18 | 30,538 | 31,378 | 26.3 (26.8) | 4.0 | 1.3 | 85% |
| 0.35 | 18 | 23,674 | 24,284 | 21.3 (23.8) | 3.3 | 1.0 | 85% |
| 0.40 | 16 | 17,211 | 17,621 | 26.0 (40.3) | 3.9 | 1.1 | 85% |
| 0.45 | 11 | 12,250 | 12,537 | 19.3 (25.0) | 3.0 | 0.9 | 85% |
| 0.49 | 9 | 10,232 | 10,510 | 12.9 (22.0) | 2.4 | 0.5 | 81% |
| 0.55 | 9 | 9,488 | 9,757 | 12.2 (17.0) | 2.1 | 0.4 | 83% |
| 0.70 | 8 | 7,735 | 7,925 | 8.3 (10.3) | 1.6 | 0.3 | 81% |

Nothing collapsed in any row (`collapsed` = 0). Reading: the cost peaks where body text (12–16 px) has just crossed the greeking threshold (`font_size × device scale ≥ 4` from ~0.25–0.33 up) while many frames are still in view; glyphs are ~80–85% of encode from 0.25 to 0.7; each glyph is one ~28-element path costing ~0.7–0.9 µs; the walk, which includes the shaping-run and outline cache lookups, stays ≤ 1.6 ms. The browser split in this band was not measured (phase 0).

**The text paint path today.**

- `encode.rs` (text branch): a text node with a loaded font is greeked (`text::greek`, one bar per line at 40% alpha) when `font_size × device_scale < greek_below_px`, else drawn by `text::paint`. The threshold is fixed at 4 device px (`View::default()`, `draw.rs`); Task 52 left it out of scope. One font per text node (`font_id`); a missing font draws the "MISSING FONT" placeholder; there is no per-glyph fallback in the paint path.
- `text.rs` `paint`: per line, `Font::run` (cached shaped run, keyed by an owned copy of the line string, so one `String` allocation per line per draw), then `Painter::fill_glyphs`. The CPU painter and the default GPU mode (`GpuText::Outlines`) return `false`, so each glyph is `set_transform(camera × translate × scale(units→px, y flip))` + `fill_path(outline)`.
- `resources.rs` `Font::outline`: outlines are already cached across draws, in font units, per (glyph, size bits), because optical size can vary them. What is not cached is Vello's work per draw: flattening each outline at the device transform, strip generation and coarse binning (CPU, single-thread WASM). Caching outlines "in scene space" would therefore save little; only fewer glyph paths, cheaper per-glyph primitives or reused raster output do.
- `gpu.rs` `GpuPainter::fill_glyphs`: `GpuText::Atlas` (`?glyphAtlas=1`, `set_text_mode("atlas")`) sends the run through glifo `glyph_run(...).atlas_cache(true)`; `GpuText::GlyphRun` (glifo without the atlas) exists in the enum but `set_text_mode` does not expose it. Earlier numbers: P0 (`docs/VELLO-GPU-RENDERER-RESEARCH.md`) atlas cut 85,719 glyphs at Fit from ~54 ms to ~18 ms; 2026-11-17 the text-heavy 100% view went from 5.5 + 1.1 to 3.1 + 1.8 ms encode + submit. Atlas pixels differ from outlines (GPU vs CPU up to ~4%, text cases up to 7%), acceptable for the viewer, not for export.
- glifo 0.5.0 atlas (pinned with `vello_gpu` 0.4.0): the cache key holds the exact device ppem (`size_bits` of the font size after the run transform's uniform scale is absorbed), a horizontal subpixel bucket (4) and variation coordinates. During a continuous zoom every draw has a new ppem, so every glyph misses (raster + upload per draw); the atlas helps pans and rest at a fixed zoom. Defaults: entries unused for 64 frames are evicted, ppem above 128 is never cached; upstream calls atlas caching "highly experimental"; eviction under stress is an open item in `docs/VIEWER.md`.

**Rejected approaches that constrain this task** (`docs/REJECTED-APPROACHES.md`): Konva/Canvas2D viewer drawing gets no new features (no Canvas2D text path); `vello_gpu` for native export is rejected, so any GPU glyph cache stays viewer-only; RustyBuzz/`ttf-parser` are rejected as the text stack, so glyph data comes from `fagent-text` (HarfRust/skrifa) as today.

## Goal

Zooming through device scales 0.25–0.5 on a text-heavy board stays within the draw budget: encode + submit p95 ≤ 16.7 ms (internal target ≤ ~12 ms) on `engine-board`, without changing export or parity output and without visible popping inside a gesture (text changes only at zoom-band edges, AC 3).

## Candidate directions (to evaluate in phase 1; the user decides)

A. **Glyphs cached in device space per zoom band.** Reuse flattened/strip-ready or rasterized glyphs across draws keyed by (font, glyph, band ppem) instead of (exact ppem); note that font-unit outlines are already cached (above), so the gain must come from skipping per-draw flattening and strips.
B. **Band-quantized glyph atlas with the pinned glifo/`vello_gpu`.** Promote `?glyphAtlas=1` for the zoom bands, with the run's device ppem snapped to a band step (glyph shape scaled within a few percent, positions exact) so a gesture hits the atlas; also measure `GpuText::GlyphRun` (glifo outline cache, no atlas). Covers eviction and atlas size under stress, and the pixel difference vs outlines.
C. **Greeking threshold by band.** Raise or adapt `greek_below_px` per device-scale band (bands as in `View::lod()`, so it changes only at band edges), possibly per font size class; a pixel change at readable sizes, so side-by-side images go to the user.
D. **Text-run stand-ins.** A cheaper run representation between bars and glyphs (for example a bar per word from the shaping run, or one cached raster per line at the band scale).
E. **Per-frame retained scene fragments.** Reuse an encoded or rasterized frame between draws at the same band; strips are tied to the device transform, so this is close to the Task 31 tile cache: state the overlap and whether it belongs there.
F. *(added for evaluation)* **Gesture-time representation.** Use a cheaper text representation only while a camera gesture is in progress and redraw exact outlines once the camera rests (the last camera of a gesture is always drawn).

Smaller items found while reading the code (not directions on their own): `Font::run` allocates the line string per lookup; text nodes partly in view draw every line.

## Phases and AC

**Phase 0 — measurement gate (no implementation before it passes).**

- Native: add `paint_bench --band` (device scales 0.2–0.7 across the 0.35–0.5 band; full, text as bars, walk; LOD off and `--lod 32`; glyph and path counts), run at low machine load, and record it in `docs/VIEWER.md`.
- Browser: per-band encode/submit p50/p95 and `lastRender.glyphs` for a recorded zoom Fit → 100% on `engine-board` (and the 50k `engine-lod` board), `lodPx` 0 and 32, plus the same zoom with `?glyphAtlas=1` as a free data point; optionally a worker CPU profile in the band.
- Gate: glyph drawing is ≥ 60% of encode in 0.35–0.5 natively and in the browser. If not, report the split to the user before phase 1.

**Phase 1 — evaluate candidates (bench or flag prototypes only).** For each candidate the user wants evaluated (default A–D, F; E as a written assessment): encode p50/p95 per band natively and in the browser, pixel difference vs today's outlines at rest and mid-gesture (images outside the repo), memory and eviction behaviour, and risks. One comparison table goes to the user, who picks the direction, bands and defaults.

**Phase 2 — implement the chosen direction.**

1. Export, the `vello_cpu` PNG and parity stay byte-identical: `paint_bench` export hashes unchanged, `node spikes/vello-gpu/parity.mjs --gpu` 308/308 digests equal `main`.
2. Viewer-only and switchable: the new behaviour sits behind an engine option set by `View`/the worker (like `set_lod`), with an off value that reproduces today's images exactly.
3. No popping inside a gesture: while the camera moves, a text node's representation (glyphs, stand-in, bars, cached raster or its ppem step) changes only at band edges and, zooming in, only towards more detail, so the decision uses the band's scale (`lod_scale`, as collapse does), not the exact device scale that greeking uses today. A test over 300 scales from Fit to 100% checks both, as `lod_bands.rs` does for collapse. Band-edge changes are visible by design: mid-gesture images just below and above each edge where text changes go to the user with the phase 1 table. A switch when the camera rests or a gesture starts (candidate F) is allowed; any image change at rest is the user's call (AC 6).
4. Any cache is bounded in entries and bytes, evicts, and reports its size in `status()`; a stress test fills it.

**Phase 3 — verify in the browser.**

5. `engine-board` zoom Fit → 100% (Chrome WebGPU, 1440×900 DPR 2, default LOD): encode + submit p95 ≤ 16.7 ms in every band from 0.25 to 0.5 and p50 ≤ 12 ms in 0.35–0.5 (reported baseline ~43 ms p50). If phase 1 shows no candidate can reach this, the user sets the bar there.
6. No regression: Task 52 AC 6 rows of `engine-lod.mjs` (50k/200k) still pass; the text-heavy 100% pan is not slower; images at rest at device scale ≥ 0.5 are unchanged unless the user approved otherwise.

## Out of scope

Node LOD rules and the open Task 52 items (AC 5 rule, stand-in colours), the tile cache itself (Task 31), delta rendering (Task 33), text shaping/layout, font fallback, Canvas2D, export output.

## Verify

```
cargo test -p fagent-paint-vello
cargo test -p fagent-engine-wasm
cargo clippy -p fagent-paint-vello -p fagent-engine-wasm --all-targets -- -D warnings
cargo fmt --all --check
cargo run --release -p fagent-engine-wasm --example paint_bench -- --band --runs 41 --lod 32
cargo run --release -p fagent-engine-wasm --example paint_bench -- --frames 400
npm run build:engine-wasm
FAGENT_TEST_CHANNEL=chrome npm --prefix web run test:engine-board
FAGENT_TEST_CHANNEL=chrome npm --prefix web run test:engine-lod -- --strict
node spikes/vello-gpu/parity.mjs --gpu
scripts/check-public-content.sh
```

## Outputs

Phase 0 split in `docs/VIEWER.md` (measurement subsection); the phase 1 comparison table and images for the user (images outside the repo or ignored); code and tests for the chosen direction; `docs/VIEWER.md` text/level-of-detail section updated; this file's "Result" with deviations and open items; a log entry.
