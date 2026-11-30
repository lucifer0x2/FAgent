# Task 53 — Glyph cost in the 0.35–0.5 zoom band: readable-size text within the draw budget

**Priority (user, 2026-11-30):** packaged at the user's request ("the zoom band 0.35–0.5 is still slow") after the Task 52 measurements. Order: after [Task 52](52-zoom-band-node-lod.md) merges.
**Status:** phases 0–1 done (2026-11-30) on branch `perf/zoom-band-glyphs`, draft PR; waiting for the user's direction (see "Decision needed from the user" below); phase 2 not started.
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

## Phase 0 result

Gate passed: glyph drawing is 81–85% of encode in 0.35–0.5 natively, 73–74% on `engine-board` in the browser and ~55–75% on the 50k `engine-lod` board. Tables, method and machine load: `docs/VIEWER.md` "Measurements — 2026-11-30 (zoom-band glyph cost, Task 53 phases 0–1)".

## Phase 1 results

Prototypes are debug flags only (`?engineDebug=1&textLod=…`, `glyphRun=1`, `textRestMs`; `docs/VIEWER.md` "Vello engine"); per-band and per-variant tables in the `docs/VIEWER.md` subsection above. Browser = `engine-board` Chrome WebGPU, lodPx 32, encode + submit p50/p95 ms (AC 5: p95 ≤ 16.7 in both bands, p50 ≤ 12 in 0.354–0.5). Native = encode p50 saved vs full at device scale 0.40, LOD 32. Pixels = changed % / % off by > 8 / max channel difference vs today's outlines (`vello_cpu`), at rest | mid-gesture.

| Candidate (mode) | 0.25–0.354 | 0.354–0.5 | Native saved | Pixels rest \| mid-gesture | Memory / eviction | Effort | Risk | AC 5 |
| --- | --- | --- | ---: | --- | --- | --- | --- | --- |
| Today (`outlines`) | 14.2/16.4 | 24.5/32.3 | — | — | — | — | — | no |
| A1 band glyphs (`bandGlyphs`) | 13.9/16.1 | 23.1/31.6 | 2% | ≤ 0.12/0.06/48 \| ≤ 0.16/0.06/44 | 131 entries / 198 KB (native ≤ 453 KB), bounded LRU, 0 evictions | medium | no gain | no |
| A2 line paths (`linePaths`) | 14.0/16.5 | 24.9/33.3 | −5% | ≤ 0.42/0.01/23 \| ≤ 0.37/0.02/20 | 96 entries / 1.7 MB (native ≤ 6.0 MB), 0 evictions | medium | slower | no |
| B atlas + ppem snap 1/8 (`atlasSnap`) | 13.6/15.0 | 13.3/17.2 | −1% (shape only) | 3.2–4.9/0.7–1.2/159 \| 1.5–4.3/0.5–1.3/136 (`snap125`, plus GPU-atlas vs CPU differences) | glifo atlas: size and eviction not observable | low | experimental upstream atlas | no (~1 ms over) |
| B atlas + ppem snap 1/4 (`atlasSnap25`) | 13.1/14.5 | 13.4/17.9 | −1% (shape only) | 3.3–4.9/1.1–1.5/164 \| 1.6–4.2/0.8–1.5/202 (`snap25`) | as above | low | as above, coarser shapes | no |
| B' glyph run, no atlas (`glyphrun`) | 14.6/18.5 | 28.1/38.3 | n/a (GPU only) | not imaged | glifo outline cache | low | 15% slower than outlines | no |
| C band threshold 6 px (`c6band`) | 12.3/14.0 | 8.4/9.3 | 65% | 3.0–5.6/2.5–4.1/224 \| 1.5–5.1/1.2–3.9/236 | none | low | body text is bars at rest in 0.35–0.5 | yes, rest images change |
| C band threshold 8 px (`c8band`) | 12.5/14.2 | 8.4/9.4 | 82% | 4.1–5.6/3.5–4.1/240 \| 1.5–5.2/1.2–4.1/240 | none | low | as above | yes, rest images change |
| D word bars alone (`words`) | 14.6/17.2 | 24.0/32.2 | 1% | ≤ 0.03/0.01/51 \| ≤ 0.73/0.54/93 | none | low | no gain above 0.25 | no |
| D + C (`c8words`) | 12.7/15.0 | 8.6/9.8 | 80% | 4.0–5.6/3.3–3.9/240 \| 2.2–5.0/1.6–3.8/240 | none | low | as C | yes, rest images change |
| E retained fragments | — | — | — | — | — | Task 31 | see below | not assessed |
| F gesture bars (`fBars`) | 12.0/14.1 | 8.3/9.3 | 85% (= bars) | 0 (unchanged) \| every line a bar (≈ `c8band` in the band; not imaged separately) | none | low–medium | bars in motion; one full-cost draw at rest | yes |
| F gesture word bars (`fWords`) | 12.8/14.7 | 8.5/9.7 | not measured (`c8words` 80%) | 0/0/0 (= full) \| 2.6–5.6/2.0–4.3/240 (every line as word bars) | none | low–medium | as `fBars` | yes |
| F gesture atlas snap (`fAtlasSnap`) | 13.4/14.8 | 13.3/17.4 | −1% (shape only) | 0 vs `glyphAtlas=1` (the atlas itself differs from outlines) \| ≈ `snap125` | as B | low | as B | no |

The 0.354–0.5 cells of the atlas and F rows are the re-measure after the review fixes (reverse run within 0.3 ms). Effort is an estimate for productizing the prototype (switch, AC 3 band test, AC 4 cache bounds).

**E (written assessment).** Strip and raster output is tied to the device transform, so reusing an encoded or rasterized frame across zoom means resampling a cached raster at another scale: that is the Task 31 tile cache (world-canvas tiles at band scales, with its own invalidation and memory budget). Recommendation: E moves to Task 31; Task 53 only records the requirement that a band's tiles be reusable across the draws of one zoom band.

**Findings.**

- A1 and A2 do not help: ~94–95% of the glyph cost is Vello's per-path strips and flattening; the encoder's own text CPU is ≤ 0.9 ms per draw. `linePaths` draws 16× fewer paths yet is 5–10% slower; `bandGlyphs` saves 1–3%.
- Glyph runs without the atlas (`glyphrun`) are ~15% slower than outlines.
- Word bars alone change nothing above 0.25: body text is above 4 px there, so `words` only affects lines that are already bars.
- Today's greeking already switches text mid-band at the exact scale 0.25 (9,003 → 25,427 glyphs between 0.249 and 0.251).
- The glifo atlas's size and eviction are not observable through the `vello_gpu` 0.4 public API.
- [0.5, 0.707) is also over budget with outlines (p95 ~19 ms) but outside AC 5's scope.
- In 0.25–0.354 even all-bars costs 12.1/14.1 ms: the remainder is not text.

**Recommendation** (made while the user was away; open to revision): **F with word bars** (`fWords`: `{"whileMoving":true,"small":"words","belowPx":1e9}`): word bars only while a camera gesture is in progress below device scale 0.5, exact outlines redrawn at rest, so rest images are unchanged and AC 6 holds by construction. It is the only candidate family with a large margin (8.6/9.7 ms vs 16.7) and no change at rest. Cost: text reads as word bars during a zoom and sharpens ~100 ms after the gesture; one full-cost draw at gesture end. Runner-up: B, atlas + ppem snap 1/8 (near-invisible: 3–4.9% of pixels changed, mostly anti-aliasing) at 13.3/17.2 ms; it misses AC 5 by ~1 ms and relies on glifo's experimental atlas, whose size and eviction cannot be observed; it could be F's moving representation if the user prefers glyph shapes in motion and relaxes the bar. Not recommended: A1, A2 (no gain); C at rest (body text becomes bars at rest in 0.35–0.5, 4–5.6% of pixels changed); E (Task 31).

**Decision needed from the user.**

1. Direction: F-words (recommended) / F-bars / B atlas snap (relax AC 5 to ~p95 18 ms) / F with atlas snap / C.
2. The rest delay (default 100 ms, clamped to 34–2000) and whether F also covers [0.5, 0.707) (outlines 16/19 ms there, outside AC 5).
3. Whether to promote the experimental glifo atlas in any form.
4. Whether the image changes in motion are acceptable. Images to review (on the maintainer's machine, outside the repo): `$TMPDIR/fagent-t53/p1/sheets/` `sheet_0.249.png`, `sheet_0.353.png`, `sheet_0.355.png`, `sheet_0.400.png` (columns full | c8band | words | snap125) and `zoom3x_<scale>_<variant>.png`; with the recommended `fWords` as a fifth column, `$TMPDIR/fagent-t53/p1-fwords/` `sheet_<scale>.png` and its mid-gesture images `fWords_<scale>.png` (at rest and at 0.501 it equals full, so none is written there). Regenerate with `paint_bench --text-compare <dir> --text-variants c8band,words,snap125,fWords`.

**Open items.** The atlas glyph counter reads ~13% higher than outlines (it counts glyphs without an outline, such as spaces); the 50k board's +1 ms at lodPx 32 with nothing collapsed (Task 52 area); `atlasSnap` faster than `atlas` above 0.5, where the policy is off (probably carried atlas state); no Safari measurement.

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
