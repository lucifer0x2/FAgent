# Native zoom smoothness: options before the spike

Status: options for the owner's decision, 2026-11-30. On 2026-12-25 the desktop app got most of what
B and F were for, in another way: strips on several threads inside one scene, through a fork of
`vello_gpu`, and a board without most of its layers (`docs/DESKTOP.md` "How it is built"). The owner
keeps the renderer and declined a trial of Vello's compute renderer. A and C are not built.
Input: four research reports written from [the research prompt](native-zoom-smoothness-prompt.md)
(called R1–R4 below; they are not in the repository), each checked against the code and the
`vello_gpu` / `vello_common` / `vello_cpu` / `glifo` / `wgpu-hal` sources. Task 52 (node LOD) is
merged into `main`.

- R1: headless, interleaved native vs browser runs; Send/Sync checks; tiled encode prototype.
- R2: matched render targets on both hosts, on-screen 60 Hz runs, a board-thread prototype.
- R3: synthesis of R1/R2 plus a tile-cache geometry model.
- R4: survey of other canvas, compositor, map and text renderers; no new measurements.

## What all four agree on

- **The stutter is architectural.** The spike encodes and renders the board on the UI thread
  (`spikes/desktop-shell/src/app/redraw.rs`), so a slow board frame freezes the whole window.
  The browser draws in a Worker and moves the last image with a CSS transform
  (`web/src/engine/staleCamera.ts`), so it keeps moving while frames are slow.
- **Single-thread encode is close on both sides** (native about 1.5× faster). The ~5× GPU gap in
  the band comes from 2048 px layer pages (native) vs the 512 px default (browser), which the
  browser can adopt.
- **The 13–20 % band is a glyph peak.** Glyphs are 74–85 % of encode there. Node LOD does not help
  in the band (zero collapsed subtrees at 16 %); it helps at Fit.
- **Native's lasting advantages are threads and presentation control**, not "no WASM".
- `vello_gpu` 0.4 strip generation is single-threaded (`scene.rs`, `thread_idx: 0`); `Model` is
  `Send` but not `Sync` (`OnceCell`), and `draw` takes `&mut Model`.

Corrections to earlier notes: Metal frame latency 2 (the default) beats 1 (p95 49–55 vs 72–80 ms,
R2, one run each), so keep 2. `vello_gpu`'s depth buffer works on the root surface only, which
does include the board's offscreen texture: every target passed to `Renderer::render` is a root
(corrected and used since 2026-12-25, `docs/DESKTOP.md` "How it is built").

## Options for the native spike

| | Idea | Measured / estimated gain | Risk and cost | Effort |
|---|---|---|---|---|
| **A** | Board on its own thread; every refresh re-presents the last board texture under the live camera | Full-screen display gap p95 33.3 → 16.7 ms (R2, 60 Hz, prototype). Re-present costs ~0.02 ms CPU, 0.3–0.4 ms GPU (R1, headless) | While moving, the last image is stretched until a new one lands (the browser does the same today). R2's crude prototype made time-to-sharp worse (window 52–60 → 99–114 ms, full 46–52 → 76–78 ms); B is what shortens it. Board and UI share one GPU queue (not measured) | 3–5 days for the spike; a custom `CADisplayLink` for 120 Hz pacing adds 1–2 weeks (winit 0.30 has none) |
| **B** | Parallel encode: ~4 threads, viewport split into tiles with edges on multiples of 4 px (strip height), one shared renderer | About 1.7–2× against a quiet single-thread baseline: full screen at 16 % ~31 → 16–18 ms (R1/R2; R1's "3×" was measured under load) | ~80 MB extra memory (per-thread fonts/images), power on laptops (half the threads land on efficiency cores), seams must stay ≤ 2/255. Now doable as a tile-draw function in `draw.rs` instead of a copied loop | 4–6 days |
| **C** | No blank edges: coarse backdrop behind the stretched image, ~5 % overscan, reprojection bounded to 0.5–2× | Removes exposed edges when zooming out (estimate) | 5 % overscan adds ~21 % pixels | 2–4 days |

Recommendation: **A + B + C**. A + C alone only matches what the browser already does; B is the
only measured path to sharp frames near 60 Hz in the band, and the one the browser cannot copy
cheaply.

## Engine and browser options (unlocked by Task 52)

| | Idea | Notes |
|---|---|---|
| **D** | Browser layer pages at 1024 or 2048 px (`crates/engine-wasm/src/web/webgpu.rs`) | Hours. Large GPU win in the band at first reach; check memory on WebGL2 and mobile. Narrows native's lead. |
| **E** | Spatial groups for non-overlapping siblings (Task 52 follow-up) | Days, mostly helps Fit; shared engine, so both hosts gain. |
| **F** | Non-isolated clips (`push_clip_path` / `push_clip_rect`) | Low confidence: the band is CPU-bound and this moves work to encode; antialiased fringe pixels change; needs a `Painter` change. Built for the desktop board on 2026-12-25 where the fringe stays the same, with less encode work than the layers cost: `docs/DESKTOP.md` "How it is built". |

## Ruled out

- Anything soft while moving and sharp only after a stop (text bars, lower resolution while
  moving, a size-bucketed glyph atlas while moving): rejected by the owner (sharp frame 135–147 ms
  after the stop is not acceptable).
- Tile cache with a frozen raster scale: soft until the next 2× step; same rejection.
- Glyph atlas as the default: fails the parity gate (3–4.6 % of pixels).
- Encode caching across frames: `vello_gpu` 0.4 has nothing to reuse.
- Vello classic: already decided against (`docs/VELLO-GPU-RENDERER-RESEARCH.md`).
- WASM threads in the browser (see below).

## Do these apply to the web viewer?

| Option | Web | Why |
|---|---|---|
| A | Already there | Worker + stale-camera transform. |
| B | Possible in principle, too expensive | Needs `SharedArrayBuffer` and cross-origin isolation (COOP/COEP), which complicates embedding, the public viewer and cross-origin fonts/images; or one `Model` copy and one GPU device per Worker (WebGPU devices cannot be shared across Workers) plus ImageBitmap compositing. All four reports rule it out. |
| C | Yes | Overscan exists (default 0); backdrop and bound go in `web/src/engine`. |
| D | Yes, web only | |
| E, F | Yes, both hosts | Shared Rust engine compiled to WASM. |

After C, D and E the browser gets noticeably smoother and the gap shrinks. Native's remaining
edge is B (sharp frames ~1.7–2× sooner in the band) and presentation control, 120 Hz included,
which nobody has measured yet.

## Suggested order

1. C + D + E for the web: cheap, helps every user, independent of the native decision.
2. In parallel, the native spike with A + B + C.
3. Measure on screen at the owner's window size and full screen, browser (improved) vs native,
   on two metrics: display cadence while moving and time to a sharp frame after the stop. Move to
   native only if it is clearly ahead in the 13–20 % band and full screen.

## Gaps nobody has measured

- 120 Hz / ProMotion; physical trackpad input; the owner's real window and full-screen sizes
  (R2's on-screen boards were smaller, so the reported stutter was not reproduced).
- Visual artefacts of the stretched image; the shared GPU queue wait under A.
- Combined memory of 2048 px pages, two board targets and tiles; WebGL2.
