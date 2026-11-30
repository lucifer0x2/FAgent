# Task 52 — Zoom-dependent node LOD: draw cost bounded by what is visible, not by project size

**Priority (user, 2026-11-30):** packaged at the user's request after the large-board lag investigation (log "Viewer lag on large boards", 2026-11-28). The user chose this over the [Task 31](31-vello-world-canvas-tiles.md) tile cache as the first fix; Task 31 stays in the backlog as a later, complementary step.
**Status:** NOT ASSIGNED. Phase 0 is a measurement gate; the threshold choice in phase 2 needs the user's approval of side-by-side images.
**Depends on:** `main` at `d916ced` (Task 37 prepared paint cache, PR #21). Independent of Tasks 31, 33 and 35.
**Owned scope:** `crates/paint-vello/src/` (`encode.rs`, `cull.rs`, `prepared.rs`, new `lod.rs` + tests), `crates/engine-wasm/src/draw.rs`, `crates/engine-wasm/src/web/mod.rs` (stats and LOD options only), `crates/engine-wasm/examples/paint_bench/`, `web/src/engine/` (status fields only), new browser benchmark in `web/tests/`, `docs/VIEWER.md`.
**Workspace:** new branch `perf/zoom-node-lod` from `main`; PR base `main`.
**Authority:** code, tests, docs on the branch; no new dependency; no change to the `vello_cpu` export or parity output; no Canvas2D/Konva work (`docs/REJECTED-APPROACHES.md`); temporary data roots only.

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
