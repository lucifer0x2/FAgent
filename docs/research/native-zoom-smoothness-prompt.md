OUTPUT_FILE: <repo root>/docs/research/native-zoom-smoothness.md
SCRATCH_DIR: $TMPDIR/fagent-native-smoothness
> Prompt for a research session. Edit the two lines above (output file and scratch folder) before pasting it into a new session. `<repo root>` is the checkout of the `feat/native-desktop` branch.

# Research: make the FAgent native desktop viewer smoother than the browser viewer

## Your job
Research, not shipping. Find out how the native desktop viewer (Task 47 spike) can be **measurably smoother than the browser viewer** when zooming and panning a large board, especially in the 13–20 % zoom band and in a full-screen window. Produce a ranked, evidence-backed recommendation. Write the full report to `OUTPUT_FILE` (create the folder if needed; overwrite the file as you go, so it is always the latest state). Put every script, log, image and benchmark output in `SCRATCH_DIR`, never in the repo.

The product question behind this: the owner will only move from the browser viewer to a native app if native is clearly smoother. If your conclusion is "native cannot be meaningfully smoother", say so plainly with the evidence.

## Where things are
- Repo worktree: `<repo root>` (a worktree of the repo), branch `feat/native-desktop` (pushed). Read `AGENTS.md` first (rules), then `docs/DESKTOP.md` (spike results, especially "Findings from the first manual run"), `tasks/47-native-desktop-app.md` (phases), `tasks/52-zoom-band-node-lod.md` (LOD, in progress elsewhere), `tasks/31-*` (tile cache) and the other Vello tasks 29–37, `docs/VELLO-GPU-RENDERER-RESEARCH.md`, `docs/ARCHITECTURE.md`, `docs/PERFORMANCE.md`, `docs/REJECTED-APPROACHES.md` (do not recommend a rejected approach without saying so explicitly).
- Spike crate: `spikes/desktop-shell` (egui 0.37 + egui-winit + egui-wgpu + winit 0.30, `vello_gpu` 0.4 drawing the board into a wgpu 30 texture on the same device). Release binary: `target/release/desktop-shell`. Useful modes: `--parity`, `--zoom-sweep`, `--frame-log`, `--auto-zoom`, `--text outlines|glyph-run|atlas`, `--layer-texture-min PX`. Always run with `FAGENT_DESKTOP_CONFIG_DIR="$(mktemp -d)"`.
- Engine: `crates/engine-wasm` (`Model`, `draw`, `View`, `DrawStats`; the same Rust code is compiled to WASM for the browser), `crates/paint-vello` (`Painter`, `GpuPainter`). Browser engine: `web/src/engine/**` (runs in a Worker). Browser board benchmark: `web/tests/engine-board.mjs` (`npm --prefix web run test:engine-board`). The worktree already has `node_modules`, built `web/public/engine-wasm` / `scene-wasm` and a pinned Chromium under `.runtime/browsers`.
- Third-party sources for reading: `~/.cargo/registry/src/*/vello_gpu-0.4.*`, `vello_common-*`, `vello_cpu-*`, `egui-*`, `wgpu-*`.

## What is already known (verify, don't assume)
- `vello_gpu` 0.4 is a hybrid "sparse strips" renderer: the CPU builds the scene every frame (walk nodes, scale/position glyph outlines, flatten curves, generate coverage strips); the GPU only fills/composites strips and layers. An earlier project measurement at Fit: encode ≈ 25 % node walk, 47 % strip generation, 27 % clip layers.
- Synthetic board: 229 frames (224 screens + 5 masters), ~31k scene nodes. Same fixture as the browser board benchmark.
- Owner's manual report on the native spike (release build, Apple Silicon): smooth when zoomed far out and far in; worst stutter at roughly **13–20 % zoom** with a non-full-screen window; **worse when full screen**.
- Spike measurements (machine was heavily loaded, compare only relative numbers): in the 5–45 % band 2,600–28,000 glyphs and 80–2,600 clip layers are in view; CPU encode is 20–50 ms per frame at 12–30 % zoom (budget at 60 Hz is 16.7 ms; at 120 Hz 8.3 ms). Raising `vello_gpu`'s layer-texture minimum from 512 to 2048 px cut GPU render cost ~5× in the band and removed 400 ms reallocation spikes; the browser still uses the 512 default (`crates/engine-wasm/src/web/webgpu.rs`). `--text atlas` roughly halved encode in the band. Fit is ~10 ms slower with 2048.
- The browser renders in a Worker, so its UI stays responsive while frames are slow; the native spike renders the board on the UI thread, so the whole window stalls.
- Native-only advantages not used yet: multiple CPU cores (browser WASM encode is single-threaded), no WASM overhead, direct Metal, control over presentation and frame pacing (ProMotion 120 Hz, CAMetalLayer), more memory for caches.

## Questions to answer
1. **Baseline:** on the same board, viewport size (a ~1440×900 window at scale 2 and full screen) and zoom levels (Fit, 10, 13, 16, 20, 30, 50, 100 %), what are CPU encode, GPU time and total frame time p50/p95 for (a) the browser viewer (WebGPU path, default) and (b) the native spike? Is native already faster, equal or slower, and where does the time go on each side? Interleave runs and record load average; the machine may be busy.
2. **Why 13–20 % and why worse full screen:** confirm with counts (glyphs, paths, clip layers, frames in view, pixels) vs time per zoom level.
3. **Candidate solutions:** for each, explain the idea in plain words, estimate the gain with a quick measurement or a prototype in `SCRATCH_DIR` (or in a throwaway git worktree/branch you create yourself, never on `feat/native-desktop`), list risks, effort and whether it needs engine changes (and so must wait for Task 52):
   - Parallel encode across cores (split the viewport into bands or tiles, each thread calls `draw` with its own `View`; or any multithreaded strip generation the vello crates expose). Is `Model` shareable across threads? Seams at band edges? Duplicated walk cost?
   - Glyph atlas / cached glyph bitmaps as default; quality vs the existing parity gate.
   - Decoupled presentation: render thread + UI thread that always presents the last finished board texture transformed by the current camera (scaled/translated) while the next frame renders, then swaps in the sharp frame — how Figma-like tools stay at refresh rate during zoom. Cost, visual artefacts, how to bound latency.
   - Tile cache (Task 31) and reuse across pan/zoom; zoom-level pyramids.
   - Node LOD (Task 52) — how much of the band cost it removes, using Task 52's own numbers.
   - Encode caching across frames (camera-independent path/strip caches, what `vello_gpu` allows).
   - Frame pacing: present mode, CAMetalLayer/maximumDrawableCount, 120 Hz.
   - Switching renderer (e.g. Vello classic GPU-compute) — check `docs/REJECTED-APPROACHES.md` first and say whether it is rejected and why.
   - Anything else you find (prior art: Figma, Zed/gpui, Rive, Skia/Graphite, Vello community discussions).
4. **Recommendation:** the smallest combination that makes native clearly smoother than the browser in the 13–20 % band, full screen included, with expected numbers, order of work, and which steps can be done now in the spike vs after Task 52 merges.

## Hard rules
- Research only. Write only `OUTPUT_FILE` and files under `SCRATCH_DIR` (or a throwaway worktree you create and delete). Do not commit or push. Do not edit files in `<repo root>` (a worktree of the repo) other than `OUTPUT_FILE`, and never touch the main checkout (another session's uncommitted work).
- Task 52 is in progress on another branch; do not edit `crates/paint-vello/src/**`, `crates/engine-wasm/src/draw.rs`, `crates/engine-wasm/src/web/**`, `crates/engine-wasm/examples/paint_bench/**`, `web/src/engine/**`, `web/tests/**`, `docs/VIEWER.md` even in experiments inside that worktree; copy what you need into your own scratch/worktree instead.
- Never read or write `~/.fagent`; never connect to databases or services you did not start. Synthetic fixtures only.
- `OUTPUT_FILE` lives inside a public repository: English only; no private names, usernames, hostnames, absolute local paths (use `<repo root>`, `$TMPDIR`), real project data or secrets. Reference scratch evidence by file name only.
- Report a number only if you measured it, and say how (metric, run count, machine load). Mark estimates as estimates.
- Long builds and benchmarks in the background; avoid running many heavy jobs at once (other sessions share the machine).

## Report structure (`OUTPUT_FILE`)
1. Verdict (5 lines max): can native be clearly smoother than the browser, by how much, with what.
2. Baseline table: browser vs native per zoom × viewport (encode / GPU / total p50/p95), with load average and method.
3. Root cause of the 13–20 % band and the full-screen effect, in plain words plus counts.
4. Options table: idea, measured or estimated gain, risk, effort, needs engine change (yes/no), can start now (yes/no).
5. Recommended plan: ordered steps, expected numbers after each, what waits for Task 52.
6. Evidence: list of scratch files (names only) and exact commands to reproduce.
7. Open questions for the owner.
