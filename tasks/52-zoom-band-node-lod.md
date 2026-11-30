# Task 52 — Zoom-dependent node LOD: draw cost bounded by what is visible, not by project size

**Priority (user, 2026-11-30):** packaged at the user's request after the large-board lag investigation (log "Viewer lag on large boards", 2026-11-28). The user chose this over the [Task 31](31-vello-world-canvas-tiles.md) tile cache as the first fix; Task 31 stays in the backlog as a later, complementary step.
**Status:** IN REVIEW 2026-11-30. Phases 0–2 code (A1–A8, B, C) on `perf/zoom-node-lod` (PR 1) and phase 3 (A9) on `perf/zoom-node-lod-scale` (PR 2), both pushed, not merged. Waiting on the user: phase 2 defaults (C, clamp, presets, ramp) from the side-by-side images, and the AC 5 rule change for thin and wide content. Result below.
**Depends on:** `main` at `d916ced` (Task 37 prepared paint cache, PR #21). Independent of Tasks 31, 33 and 35.
**Owned scope:** `crates/paint-vello/src/` (`encode.rs`, `cull.rs`, `prepared.rs`, new `lod.rs` + tests), `crates/engine-wasm/src/draw.rs`, `crates/engine-wasm/src/web/mod.rs` (stats and LOD options only), `crates/engine-wasm/examples/paint_bench/`, `web/src/engine/` (status fields only), new browser benchmark in `web/tests/`, `docs/VIEWER.md`.
**Workspace:** new branch `perf/zoom-node-lod` from `main`; PR base `main`.
**Authority:** code, tests, docs on the branch; no new dependency (exception approved by the user, 2026-11-30: `png = "=0.18.1"` as a dev-dependency of `fagent-engine-wasm`, see the Result); no change to the `vello_cpu` export or parity output; no Canvas2D/Konva work (`docs/REJECTED-APPROACHES.md`); temporary data roots only.

## Context

Measured on a real 399-frame, ~46k-node board (WebGPU, DPR 2), two sessions on 2026-11-28:

| Device scale | Frames in view | Nodes encoded | Layers | Greeked bars | Encode + submit |
| --- | ---: | ---: | ---: | ---: | --- |
| ~0.007–0.04 (Fit) | 399 | 45,975 | 12,518 | ~24,200 | 25 ms p50 (1440×900) to 45 ms p50 (1024×768, loaded machine) |
| 0.077 | 53 | 6,221 | 1,736 | 3,118 | ~9 ms |
| 0.146 | 17 | 1,463 | 497 | 749 | ~4 ms |
| ≥ 0.3 | ≤ 4 | ≤ 450 | ≤ 190 | – | ≤ 3 ms |

At Fit only 167 of 252 camera updates of a pan produced an image (100% near one frame). A frame 1440 px wide is ~10 device px at Fit, yet all its nodes, clip layers and text bars are encoded on every camera change. Cost scales with the nodes in view; today's LOD (text < 4 device px as bars, analytic shadows below scale 0.5) makes each node cheaper but never skips one.

What already exists, so this task does not redo it:

- **Event coalescing.** `engineClient.setCamera` drops repeated cameras, the worker keeps only the latest camera and draws at most once per worker animation frame. A burst of wheel events never queues one draw per event; the missing images above are coalesced cameras.
- **Camera-independent caches.** `Prepared` (`prepared.rs`) holds the tree, subtree culling extents, parsed colors and scene-space node paths. What remains per draw is the tree walk, the per-path flattening and strip generation at the current transform (CPU, single-thread WASM; ~75% of a frame in the P0 profile) and the layers. Caching ready-made draw-command lists per zoom band would not remove strip generation; only **fewer paths and layers** do.

A traversal simulation on the same board (one representative per subtree whose device extent's longest side is below N px, stop descending) visited at Fit: baseline 46,791 nodes; 4 px 38,839 (−17%); 16 px 16,504 (−65%); 32 px 9,259 (−80%); 64 px 1,458 (−97%). Traversal count only, no timing or image check.

## Goal

The per-draw cost depends on how many subtrees are visible at their on-screen size, not on the project's node count: a 200k-node and a 1M-node board pan and zoom at Fit and mid zoom within a 60 Hz frame budget, and at device scale ≥ 0.5 the image is unchanged.

## Design (proposed; the implementer may change it with measurements)

1. **Representative per subtree, built in `Prepared`.** Camera-independent: the subtree extent (exists) plus a cheap stand-in, the node's own box with its fill (or the dominant visible fill of its first descendants when it has none), no text, no stroke, no shadow filter, no clip or opacity layer. Frames get the backdrop plus the stand-in.
2. **Collapse rule in the encoder.** When the subtree's device extent is below the threshold for the current zoom band, draw the stand-in and do not visit its children. The rule is gated by scale: no collapse at device scale ≥ 0.5, so icons and small text at 100% never change. Decide the band per draw from the scale quantized to fixed steps (for example powers of √2), so a subtree changes level only when the band changes and the image does not flicker within a gesture.
3. **Flat trees.** A parent with many children gets a precomputed hierarchy over runs of consecutive children in paint order (for example ≤ 64 per group, groups of groups), each with a union extent. Culling and collapse then test groups, so a 200k-sibling frame costs O(visible groups) and paint order is kept.
4. **Fewer layers.** Precompute per node whether every descendant extent lies inside its clip bounds; such a clip pushes no layer. A collapsed subtree pushes none.
5. **Off by default outside the viewer.** A new `EncodeOptions` field (for example `collapse_below_px`, 0 = off) is set only by the engine `View`; the export, parity and `vello_cpu` paths stay byte-identical.
6. **Stats.** `DrawStats` and `fagentEngine.status().lastRender` add `visited` (nodes tested) and `collapsed` (stand-ins drawn) next to `nodes`.

## Decisions (user, 2026-11-30)

These override the design and phases above where they differ.

**A. Collapse (CPU LOD): mechanism in paint-vello, policy in the engine.**

1. During the walk, a subtree whose on-screen size (longest device side of its stand-in rect) is below N device px draws its stand-in and its children are not visited; decided before any cache or path lookup for the node. No collapse at device scale ≥ 0.5 (images there stay byte-identical to `main`).
2. Stand-in, built once in `Prepared`, camera-independent: the rect is the union of the node's own and its descendants' bounds (no shadow/stroke growth), clipped by clip ancestors; the color is a coverage-weighted (area, premultiplied) average: own fill (gradients: mean of the stops), then children's stand-ins composited in paint order; text as its greek bars (0.55 × font size per line, 40% alpha), strokes by their area, images a neutral color for now, hidden nodes nothing; node opacity applied. Drawn with `fill_rect` (no `BezPath`) at the inherited alpha, no layer. An own-fill-only variant stays available in the bench for comparison images.
3. Bands: device scale quantized to powers of √2; the decision uses the band's scale, so it changes only at band edges. The threshold ramps down towards the 0.5 gate (for example 32 → 16 → 8 → 4 px; tuned in phase 2), so nothing pops at 0.5.
4. API: `EncodeOptions` gets `collapse_below_px` (0 = off) plus the decision scale; bands, ramp and gate live in the engine `View` (`draw.rs`) next to `greek_below_px` and `analytic_shadows_below`. A new wasm method `set_lod(...)`; the `set_draw_options` signature does not change; the parity worker calls `set_lod(0)`. Export, parity and `vello_cpu` output stay byte-identical.
5. Clip elision: skip a clip layer when every descendant extent lies inside the clip shape (rounded corners: 4-corner test with the max radius), gated like collapse (LOD on and scale < 0.5). Experiment only: `parity.mjs --gpu` with the gate off, reporting whether all 308 digests match; enabling it at all scales is the user's decision. **Update (user, 2026-11-30):** clip elision is on at every scale while LOD is on (`set_lod(n)`, n > 0) and off with LOD off, so export, the `vello_cpu` PNG and the parity worker (`set_lod(0)`) stay byte-identical; collapse keeps its scale < 0.5 gate. With LOD on, images at scale ≥ 0.5 now differ from `main` by clip elision only (supersedes the byte-identical note in A1 and phase 1 AC 2 for LOD on).
6. Under LOD, skip the frame backdrop shadow when its device blur is below 0.5 px. Image clip layers are counted in the stats.
7. Extents and longest sides are contiguous `f32` arrays.
8. `DrawStats` and `lastRender` add `visited` (nodes tested) and `collapsed` (stand-ins drawn).
9. Flat trees (phase 3): runs of consecutive children in paint order grouped (≤ 64 per group, groups of groups) with union extents; cull and collapse test groups first.
10. Known limit, documented: dense flat content at scale ≥ 0.5 stays O(visible nodes) by design.

**B. Dynamic threshold** (replaces the single-value choice of phase 2).

- Default N from the screen: D = screen.width × screen.height × devicePixelRatio²; N = clamp(round(sqrt(D / C)), 8, 64), starting with C ≈ 5,000; C and the clamp are tuned in phase 2.
- Presets in the viewer: detail (×0.5), balanced (×1, default), fast (×2), off (0, full detail, labelled as possibly slow on large boards).
- `localStorage` key `fagent.viewer.lod` stores the preset name, not px; every access in try/catch with balanced as the fallback; one setting per browser.
- The main thread computes N and sends it in a new protocol message; the worker calls `engine.set_lod` and redraws once; recomputed on a preset or DPR change (`matchMedia` resolution). `?lodPx=<n>` pins N and beats every other source.
- A small control in the viewer's existing display or zoom options; formula, presets and storage in a pure module (for example `web/src/engine/lodSetting.ts`) with unit tests.

**C. 60 Hz draw cap.**

- In the worker `tick`, a camera or layout redraw runs only when (time since the last draw start) + half the measured animation-frame interval ≥ 1000 / maxDrawHz: 60 on 60 Hz and 120 Hz displays, about 72 on 144 Hz. The first draw after idle is immediate, the last camera of a gesture is always drawn, urgent draws (sync completion, `drawAttached`, `FramePacer` progress) are not capped. **Update (user, 2026-11-30):** the half-frame rule is replaced by a fixed-timestep accumulator (`DrawCap` in `web/src/engine/drawPacing.ts`): each animation frame adds its elapsed time, a pending camera draws when the accumulator reaches 1000 / maxDrawHz less a quarter-frame tolerance, and the draw takes one budget out, so the average rate is min(display, maxDrawHz) on every display (60/s at 60, 90, 120, 144 and 165 Hz with the default cap). The urgent exceptions above stay uncapped and restart the budget; see the Result.
- Build option `VITE_FAGENT_MAX_DRAW_HZ` = 60 (default) | 120 | display (no cap), with a type declaration and docs; `?maxDrawHz=` overrides it through the worker init message. At 120 the auto N is multiplied by √2.
- A pure function in `web/src/engine/drawPacing.ts` with unit tests at 60, 90, 120 and 144 Hz (rates, trailing draw, immediate leading draw, urgent draws uncapped); no real 120 Hz display is available, so this is covered by unit tests only. A separate commit in PR 1, before phase 2.

**Phases.** Phase 0 adds `paint_bench --split` (walk only through a null painter, a painter that drops clip layers, full encode); if strip generation is not the dominant part, the user is told before phase 1. Phase 1 adds vello_cpu property tests (LOD off equals the plain encoder at every scale; LOD on collapses nothing at scale ≥ 0.5, where it differs only by clip elision), a paint-order test with a recording painter and unit tests for B and C, in small commits. Phase 2 side-by-side images (full, detail, balanced, fast, own-fill) at Fit, ~0.077 and ~0.146 for 1920×1080 DPR 1, 2880×1800 DPR 2 and 5120×2880 DPR 2, with pixel differences and encode timings, plus a flicker test over 300 scales. Phase 3 adds native fixtures (200k nested, 1M nested, 200k direct children) in a new `paint_bench` module and `web/tests/engine-lod.mjs`; internal target encode + submit p95 ≤ ~12 ms at Fit. PR 1 = phases 0–2 (A1–A8, B, C); PR 2 = phase 3.

## Phases and AC

**Phase 0 — measurement gate.** Split today's Fit draw on a synthetic board of the measured shape (~400 frames, ~50k nodes; `paint_bench --frames`) into tree walk, path flattening/strip generation and layers, natively and in the browser. Record the split in `docs/VIEWER.md`. If strip generation is not the dominant part, report to the user before phase 1.

**Phase 1 — collapse and layers.**

1. With the option off, every existing paint-vello, export, parity and engine test passes unchanged and `paint_bench` pixel hashes are identical to `main`.
2. At device scale ≥ 0.5 the viewer draws byte-identical images to `main` (engine smoke/parity captures).
3. On the ~50k-node synthetic board at Fit, `visited` per draw is at most 5% of today's value at the chosen threshold.
4. Clip layers whose children stay inside are not pushed; the layer count at Fit drops accordingly (reported).

**Phase 2 — threshold choice (user decision).** Side-by-side images (full detail vs 16, 32 and 64 px) at Fit and two intermediate scales, with pixel-difference numbers, go to the user; the user picks the threshold per band. Hysteresis or band steps must show no flicker in a recorded zoom from Fit to 100%.

**Phase 3 — scale.**

5. New synthetic fixtures, generated in memory (no `~/.fagent`): 200k nodes nested (many frames), 1M nodes nested, and one frame with 200k direct children. Natively (`paint_bench` or a new example), `visited` per draw at Fit and at scale 0.1 stays within a bound that does not grow with total node count (document the bound; target ≤ 5,000 at Fit).
6. In the browser (new `web/tests/engine-lod.mjs`, WebGPU, 1440×900, DPR 2, temporary backend), on the 50k and 200k boards: worker encode + submit p95 ≤ 16.7 ms for a pan at Fit and for a 300-event zoom from Fit to 100%; ≥ 95% of camera updates at Fit get an image; the last event → matching image ≤ 50 ms p95. 1M nodes in the browser only if seeding fits in a test run; otherwise native numbers only, stated as such.
7. `Prepared` build time and heap (`heap_bytes`) are reported for each fixture; the extra memory is ≤ 25% of today's `Prepared`.

## Out of scope

Tile or raster caches (Task 31), delta rendering (Task 33), compute/resolve speed (Task 35), the greeking threshold itself, Canvas2D, export output.

## Verify

```
cargo test -p fagent-paint-vello
cargo test -p fagent-engine-wasm
cargo clippy -p fagent-paint-vello -p fagent-engine-wasm --all-targets -- -D warnings
cargo fmt --all --check
cargo run --release -p fagent-engine-wasm --example paint_bench -- --frames 400
npm run build:engine-wasm
npm --prefix web run test:engine
npm --prefix web run test:engine-board
node web/tests/engine-lod.mjs
scripts/check-public-content.sh
```

## Outputs

Code and tests on the branch; `docs/VIEWER.md` "Level of detail" section (rule, bands, threshold, stats) and a measurements entry with before/after tables; the phase 2 images for the user (outside the repo or ignored); this file's "Result" with deviations and open items; a log entry.

## Result

Two PRs against `main`, both pushed, not merged. Measurements are in `docs/VIEWER.md` ("Fit draw split, Task 52 phase 0", "node LOD, Task 52 phase 1", "scale fixtures and child groups, Task 52 phase 3", "browser LOD boards, Task 52 phase 3"); the behaviour is in its "Level of detail" section.

**PR 1 — `perf/zoom-node-lod` (phases 0–2: A1–A8, B, C).**

- Phase 0: `paint_bench --split`; at Fit on the 400-frame board encode is ~25% walk, ~47% strips, ~27% clip layers, so phase 1 went ahead.
- Phase 1 (A1–A8): `EncodeOptions` `collapse_below_px`/`lod_scale`/`stand_in`/`elide_clips`, stand-ins in `crates/paint-vello/src/lod.rs`, bands/ramp/gate and the backdrop shadow skip in `View::lod()` (`crates/engine-wasm/src/draw.rs`), wasm `set_lod`, stats `visited`/`collapsed`; vello_cpu property tests, a recording-painter paint-order test.
- B: screen-based threshold (`web/src/engine/lodSetting.ts`, `fagent.viewer.lod`, `?lodPx=`, the Level of detail select).
- C: 60/s cap on camera redraws as a fixed-timestep accumulator (`DrawCap` in `web/src/engine/drawPacing.ts`, `VITE_FAGENT_MAX_DRAW_HZ`, `?maxDrawHz=`), with a bounded wait for a camera held during a load.
- Clip elision at every scale while LOD is on (user decision, A5 update); collapse keeps its 0.5 gate.
- Phase 2 tooling: `paint_bench --compare DIR` (full detail vs detail/balanced/fast/own-fill at Fit, ~0.077 and ~0.146 for the three viewports, pixel differences, encode timings, contact sheets, written outside the repo) and the flicker test over 300 scales (`crates/engine-wasm/src/model/tests/lod_bands.rs`: the collapsed set changes only at band edges and only towards detail).

**PR 2 — `perf/zoom-node-lod-scale` (phase 3: A9).**

- Child groups (`crates/paint-vello/src/groups.rs`): runs of ≤ 64 consecutive children, groups of groups, union extents and coverage-sum colors; culling with LOD on and off (LOD-off pixels byte-identical, asserted by `paint_bench --scale`), collapse with LOD on.
- Stand-in colors kept as premultiplied RGBA8 (needed for AC 7).
- Coverage-colour fix for node stand-ins (`192be9d`): side-by-side children add up (Σ area × color) instead of compositing by area share. It changes LOD-on colours, so the phase 2 images made before it must be regenerated (`paint_bench --compare`) before the defaults are approved.
- Fixtures `nested_200k`, `nested_1m`, `flat_list_200k`, `flat_grid_200k` in `paint_bench --scale`; browser benchmark `web/tests/engine-lod.mjs` (`npm --prefix web run test:engine-lod`, temporary release backend, 50k and 200k boards).

**AC status.**

| AC | Status |
| --- | --- |
| Phase 1 AC 1 (option off unchanged) | Met: LOD-off `paint_bench --frames 400` hashes equal `main`; tests pass except the engine-wasm `summary_matches_the_json_scene_the_canvas2d_path_receives` failure that predates the task. |
| Phase 1 AC 2 (≥ 0.5 byte-identical) | Met as amended by A5: LOD off is byte-identical (`parity.mjs --gpu` 308/308 digests equal `main`); LOD on differs at ≥ 0.5 by clip elision only (`dpr2_frame1`: 39 layers instead of 42), nothing collapses there. |
| Phase 1 AC 3 (visited ≤ 5% at Fit) | Met at the default N on 1440×900 DPR 2 (32 px): 405 of 56,069 (0.7%); 2,805 (5.0%) at N = 20. |
| Phase 1 AC 4 (fewer clip layers) | Met: layers at Fit 27,633 → 0 at N = 20 and 32 (native); in the browser on the 12-frame board elision removes 12 layers. |
| Phase 2 (threshold choice) | Pending the user (below). |
| AC 5 (bounded `visited`) | Partial. Bounded at scale 0.1 on the nested boards (37.6k / 9.1k at N = 20 / 32 on 200k; 37.6k / 8.6k on 1M) and at Fit on the flat list (3,175 / 50). Not bounded at Fit with N = 20 on nested boards with thin sections (1M: 185.6k, 5× the 200k board) nor on wide row-major grids (`flat_grid_200k`: 203k). The ≤ 5,000 target at Fit is met by the list only. A rule change (area or short side instead of longest side) or spatial grouping is the user's decision. |
| AC 6 (browser, 50k and 200k) | Met on warm loads in the recorded runs, with wide pan margins and narrow zoom margins: zoom draw p95 10–16 ms, latency p95 43–48 ms. Under load the 200k zoom misses the 50 ms latency limit (an earlier Chromium run: 51.6–56.5 ms at load average 16–30; reruns at ~24: 53–57 ms). The cold 200k load fell back to WebGL2 in 4 of 5 runs (WebGPU renderer probe 3 s timeout); the harness reports it apart and measures warm loads. 1M is native only (server cap 200,000 expanded nodes). |
| AC 7 (`Prepared` heap ≤ +25%) | Met: +18.7% nested (25.0 bytes/node), +20.8% flat (26.3 bytes/node). |

**Deviations.**

- Only camera redraws are capped; a layout message is urgent (a page switch must replace the old page before a following sync computes), as are sync completion, a new surface and paced load progress.
- The cap is an accumulator (user rule): the average rate is min(display, maxDrawHz) (a quarter-frame tolerance absorbs timestamp jitter), not the "time since last draw + half a frame" rule of C.
- `test:engine-board --strict` checks LOD with `?lodPx=32`, not 20: the small board's Fit scale is 0.189, where the ramp halves N, so 20 collapses nothing.
- Clip elision runs at every scale while LOD is on (A5 update); export, the `vello_cpu` PNG and the parity worker stay exact.
- `png` as a dev-dependency of `fagent-engine-wasm` (`=0.18.1`) for the `paint_bench --compare` contact sheets: the workspace already pins the same version (`fagent-paint-vello`, `fagent-paint-core`, `fagent-server`), so `Cargo.lock` gains only an edge, no new crate, and it is not linked into the wasm engine. Approved by the user as an exception to "no new dependency" (2026-11-30).

**Open items.**

- Phase 2 defaults: proposal C 5,000 → 20,000 (clamp 8–64, presets ×0.5/×1/×2 and the 4-band ramp kept), pending the user's approval on the real board with regenerated images.
- Image stand-ins use a neutral colour; use the image's mean colour instead.
- The 0.35–0.5 band is the slowest zoom range (glyph outlines, outside LOD).
- An occasional 55 ms main-thread long task in `test:engine` under load; not proven to come from load alone.
- 120 Hz and faster displays are covered by unit tests only.
- Stacked children: a node stand-in treats children stacked inside a smaller area as side by side (`children()` in `lod.rs`); exact for auto-layout rows and columns.
- 1M nodes cannot be seeded in the browser (server cap 200,000), so 1M has native numbers only.
- AC 5 for thin sections and wide grids (rule or spatial grouping, above).
