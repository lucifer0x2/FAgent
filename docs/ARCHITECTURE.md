# Architecture

How the server, storage, render jobs and the browser viewer fit together, and how to choose a render backend.

```text
agent (MCP) / browser ──► fagent-server  HTTP API · MCP · SSE · serves web/dist and the
                            │            hash-named, immutable /engine-wasm module
                            ├─► fagent-storage  SQLite | PostgreSQL (+ node-memory, always on)
                            └─► export jobs: queue → admission → runner, backend fixed at build time
                                  ├─ vello:    in process  fagent-layout → fagent-text →
                                  │            fagent-paint-vello (vello_cpu) → PNG via paint-core
                                  └─ chromium: Node worker → layout-step + Playwright Chromium
                                               (renderer/ Canvas2D) → PNG
browser viewer (web/) ──► engine-wasm in a Worker: scene-wasm → fagent-paint-vello →
                          vello_gpu WebGPU → WebGL2 → vello_cpu → Canvas2D fallback
fagent-desktop ───────► egui + engine-wasm (native) → fagent-paint-vello → vello_gpu Metal/Vulkan/DX12
                          ├─ local:    fagent-server's library in process (one storage; MCP optional)
                          └─ external: HTTP API · SSE of another fagent-server
```

| Crate | Role |
| --- | --- |
| `crates/server` (`fagent-server`) | HTTP/MCP/SSE, jobs (render, export), viewer static files, public viewer |
| `crates/storage` | SQLite or PostgreSQL storage, revisions, assets and fonts |
| `crates/node-memory` | `NodeMemory`: in-memory engine for hot projects, no database knowledge; every latest-revision read (scoped and full snapshots) and every batch goes through it. A load only indexes; the host may have the project validated in full after it, for a report. Each batch is validated on its delta (per-op checks, then the end-of-batch rules of `scene-input` `validate::delta`). Storage keeps identity and freshness, persists the rows a batch returns and reads past revisions from the database; there is no storage snapshot cache |
| `crates/scene-input` | Authored models, validation and scene input preparation |
| `crates/layout` | Taffy layout with text measurement (also the chromium worker's `layout-step`) |
| `crates/vector` | Path data of `vector` nodes, apart from scenes and painters (`kurbo` only): strict parser with the place of a mistake, limits, view box placement, strokes as outlines, curves as lines. Layout, `paint-core`, `paint-vello` and the SVG export read paths through it. Also `Corners`: the outline of a box with round or smoothed corners, and those at a distance from it, for `paint-vello`, the SVG export and the desktop app |
| `crates/text` | Font loading, HarfRust shaping and glyph outlines shared by measure and paint |
| `crates/paint-core` | Backend-neutral paint contract: wire scene, validation, strict resources, image decode/ICC, PNG encode |
| `crates/paint-vello` | scene-3 encoded for Vello: `vello_cpu` export and the viewer's `vello_gpu` path |
| `crates/scene-wasm` | Snapshot → resolved scene in the browser |
| `crates/engine-wasm` | Viewer engine Worker: scene-wasm compute + paint-vello + `vello_gpu`/`vello_cpu` |
| [`vello_gpu`](https://github.com/lucifer0x2/fagent-vello) | In a repository of its own, pinned by commit in `Cargo.toml`: a fork of 0.4.0 that generates strips on several threads, for the desktop app, and draws boxes and computed blurs mostly without strips, in the web viewer as well. It computes the blur of a box as good as a filter does |
| [`vello_common`, `vello_cpu`, `vello_gpu_shaders`](https://github.com/lucifer0x2/fagent-vello) | Beside it, for everything that draws with Vello (exports, the web engine and the desktop app): 0.4.0 with one fix and that blur. Its README says which side a problem is on, and how to try a change here before it is pushed there |
| `crates/desktop` (`fagent-desktop`) | Native viewer app: tabs, settings, tray, local or external data source ([DESKTOP.md](DESKTOP.md)) |

The server's `vello` export and the viewer share `fagent-layout`, `fagent-text` and
`fagent-paint-vello`; the former tiny-skia painter (`crates/render`) was removed. Details:
[docs/VIEWER.md](VIEWER.md), [docs/SERVER.md](SERVER.md#render-backends-render_backend),
[Task 34](../tasks/34-vello-cpu-export-unify.md).

Effects and the paints `noise`, `pattern` and `mesh` ([Task 65](../tasks/65-figma-effects.md)) are
**pictures made once on the CPU** and drawn as images by every backend, since a filter layer would be made anew in every frame. `Prepared`
lists the pictures a scene needs (`paint-vello/src/effects.rs`) in the order in which they are drawn, so
that one that shows others comes after them. `Prepared::make` (`made/make.rs`) draws them with
`vello_cpu` through the same encoder: a layer blur is the node with everything in it, a backdrop what its
group painted before it, up to the root frame's edge and mirrored there, with the solid fills of the node
over it: a bar and its backdrop are one image, whose frame needs no layer for its edge. On the desktop's board (`Prepared::for_board`) that
goes for fills that blend as well, which `vello_cpu` then does, but not in what a pattern repeats: a node paints its fills
in one way everywhere. Until the picture is there they are left out. A blur is made at
3 px for one standard deviation, a few kilobytes that serve every zoom, patch and export band. The host
keeps them on its `Shelf` (textures, or pixels for `vello_cpu`), gives `make` a time limit per frame, and
asks for another frame while some are left; until then the effect is left out. An export and a cover make
all of them first. Pictures go with their `Prepared`: a lost device or another backend
drops them, and what a late font or image changes is made again. After a commit those of the revision before stand in
until the new ones are made (`made/last.rs`), for effects that are as they were, in the same place and with the same
nodes in them. That of what is behind a box goes with the box wherever that is moved, unless a node behind it is gone. Images inside a picture, of nodes and of
fills, need pixels on the CPU, so a GPU host keeps a copy of those images alone, 512 px at most
(`Resources::add_copy`); an export has all of theirs. A picture is much smaller than what it shows, so the encoder takes the copy
halved as often as its scale needs: without that a fine pattern would come out as one of its dots instead
of its mean.

All pictures of a frame have 32 Mpx together, and each at most 1 (`made/room.rs`). Where they would be more, the largest become
coarser until they fit, so nothing fails for it; of a tile that would be too coarse only what shows is made.
On a board all frames in view share as much as one alone has (`Room`): from afar, where many are seen, theirs are
coarser. What each may have goes in powers of two, down when it has to and up only when there would be room for twice
as many, so frames that come and go do not have the pictures of all others made anew. The old ones are drawn until the new ones are there. Beyond 64 MB frames out of view
keep none. That is the web viewer's way (`engine-wasm/src/draw.rs`). The desktop app has a thread that makes them: the one that draws
asks `Prepared::wanted`, the other one makes each as pixels with fonts and images it shares (`Sources`), and
`Prepared::take` puts them on the shelf (`made/ordered.rs`). What shows through a glass is then only as fine as it is looked at,
unless another kind of picture shows the glass ([DESKTOP.md](DESKTOP.md)). A pixel of it that is wider than the line of light along the
outline has the mean of that (`made/glass.rs`).
Pictures with edges (`texture`, `halftone`, `dither`, `glass`, blurs that grow, and the tile of a pattern) are made at 2 pixels per px
and come with halves of themselves, which are drawn from further away. The
effects of a node are steps over the pixels of one picture (`made/texture.rs`, `made/screen.rs`). A blur that grows
(`made/growing.rs`) is mixed for every pixel from the two of 3 to 9 even ones next to it, each twice as wide as the one before and
made only where it is needed; `glass` (`made/glass.rs`) looks up every pixel in the blurred backdrop, further inside near
the outline, and adds the light. Where either changes nothing its picture is empty, so that the board itself is seen there. A paint has one
picture for all that is painted with it; noise and meshes (`made/drawn.rs`) show nothing of the scene, so nothing makes
them anew. What a pattern repeats is drawn as if it were a root frame: a blur in it has another picture there than in
its place on the board. Brushes find the pictures in `paint::Images`. `export::pictures` gives them to the HTML
preview as PNG files.

**Blend modes** work on what a node's group has painted before it (`paint-vello/src/blend.rs`; the web preview and
SVG files follow the same rules). A layer starts empty, so between what blends and its group there may be none. A
frame that clips and has something like that in it is *open*: it has no layer, its shape cuts the blended node inside
of that node's own layer, and what does not blend is cut together from one such node to the next. A box that clips and
has a fill that hides what is behind it *seals* instead: its layer has its fills in it, and nothing around it has to
know. So most frames need no layer as large as themselves. A root frame that neither seals nor is free of blending is
one layer: a board's sheet never shows in it. `Prepared` finds this once; a scene where nothing blends takes the calls
it took before. The plans of `direct` drawing leave everything below and in a blended node exactly as the layered
drawing has it (`direct/exact.rs`): a blend mode can make any difference larger.

**Masks** (`paint-vello/src/mask.rs`) are a layer in the group they are for, which keeps what it covers (`DestIn`). For
a node with a `mask` that is its own group. A node that masks its siblings and those siblings are one entry in the
tree that `Prepared` keeps, at the index of the mask: culling, stand-ins, child groups, pictures and plans meet one
node with one extent, and only who comes to it asks what is seen through it. An opaque box masks as a clip, without a
second layer. Luminance has no layer in Vello: a single fill is drawn in white with its luminance as alpha, which is
the same for gradients too, and any other mask is a made picture of 2 pixels per px.

**Turns** (`paint-vello/src/turns.rs`, `encode/turn.rs`). A scene has every node where it is as long as nothing is turned, and
the painter keeps it so: boxes, paths, colors and pictures of a node and of all that is in it are in the px of its *own*
space, and the encoder's camera takes the way from there to its parent, and so on up. So whatever paints knows nothing of
turns; what others ask of a node, its extent and its stand-in, is the box around it in its parent. A turned node is one
part for the clips around it, a group for blend modes, as in CSS, and for the plans of `direct` drawing, which keep every
layer in it. The picture of a layer effect is made upright and drawn turned. That of a backdrop is in the space of its node
too, drawn from its group on with a camera that ends upright at the node, and mirrored at the edges of the root frame where those are. The
copies of a repeated node are the same calls under other cameras, below its effects and its opacity. Who looks for a node by
its place (`engine-wasm/src/spaces.rs`: hits, outlines) goes the same way back.

**Adjusted images** (`paint-vello/src/adjust.rs`) are images of their own. Their name is that of the asset with the
sliders behind it (`fagent_layout::image_key`), the frame's summary lists them under it, and whoever decodes one applies
them once, before anything else is done with the pixels: exports, covers and boards have the same bytes. An image
whose value no frame has any more is dropped, in WASM and on the GPU. All ways that an asset is shown in but the first are copies
of it, and there is room for 64 Mpx of those: past that the largest have fewer pixels each (`copy_side`), in an export counted
over the scene and on a board over all its frames. There frames come one after the other: what each copy may have goes in steps
(`Room::fit_copies`), and copies that came before are made smaller at each (`Model::crowded`), in WASM from their pixels and on
the desktop from the file, which it asks for again. The formulas are in
`crates/layout/src/model/adjust.rs`; the preview has them again (`web/src/preview/adjust.ts`), and `fixtures/adjust.json`
holds both to the same numbers.

A scene node of kind `vector` keeps its paint in a field of its own (`vector`), and its `fill` is
transparent: Canvas2D and other code that fills boxes draws nothing for it. Paints are inherited when
they are drawn, by one helper (`SceneVector::paints`), because an interaction state may replace the
node's after layout. `paint-vello` prepares each distinct path and stroke once per scene as an outline
in view box units, and draws it as straight lines within 0.08 px of its curves, made anew at each step
of 19 % in scale (`crates/paint-vello/src/lines.rs`): Vello's own curves are too coarse for icons.
Text and boxes go to Vello as before. Its shadows go through the same code as those of a text
(`crates/paint-vello/src/shadow/cast.rs`): the filter over all that casts them in one color or, too
soft for a filter, rows of pixels computed from its outlines. Dash patterns of boxes and paths are one
type, `Dashes` in `crates/vector`. What a commit takes is judged by the same
parser (`crates/scene-input/src/validate/vector.rs`), and tree reads leave path data out
(`crates/server/src/reads/path_data.rs`). `crates/server/src/vector` turns SVG markup into these props
before a batch reaches storage: `input` takes `svg` out of the operations, `markup` reads the elements
(`roxmltree`, behind limits of its own), `shapes` writes path data, and `paint` and `merge` decide on
colors and entries. See [the contract](CONTRACT.md#vectors) and
[Task 61](../tasks/61-vector-node.md).

## Viewer and render backends

The viewer paints with the Vello engine by default (WebGPU, then WebGL2, `vello_cpu`, Canvas2D);
the status bar shows the active backend. `?renderer=canvas2d` selects the Canvas2D painter, and
`?scene=server` computes scenes on the server (Canvas2D only). With Canvas2D, browser scene
failures fall back to the server. `FAGENT_VIEWER_OVERSCAN` (server environment, percent per side,
0–50, default 0 = off) makes the Vello engine draw that much beyond each viewport edge, so a pan
during a long frame computation slides in drawn pixels instead of a blank strip; an invalid value
stops startup. See [Overscan](VIEWER.md).

PNG rendering and exports run on the server with one of two render backends. `chromium`: a Node
worker drives headless Chromium with the shared Canvas2D renderer. `vello`: the server computes
in process and paints with `vello_cpu`, the viewer's encoder, without Node, Chromium or
layout-step (pixels differ slightly from Chrome). The default is chosen **at build time** with
`FAGENT_RENDER_BACKEND=chromium|vello` (default `vello`), read by `npm run build`,
`npm run build:release`, `scripts/native/build-release.sh` and the Docker build:

```sh
npm run build:release                                  # vello: server and viewer
FAGENT_RENDER_BACKEND=chromium npm run build:release   # also renderer bundle + layout-step
```

A `vello` build needs no Node or Chromium to run (Node still builds the viewer).
`RENDER_BACKEND` or `--render-backend` overrides the default at startup; asking a `vello` build
for `chromium` without its worker runtime fails at startup. Details:
[render backends](SERVER.md#render-backends-render_backend) and
[Task 34](../tasks/34-vello-cpu-export-unify.md).

## Export backends: Chromium vs Vello

Numbers from the Task 34 measurements ([PURE-RUST-EXPORT.md § Task 34](PURE-RUST-EXPORT.md#task-34--export-vello_cpu)):
a 12-frame board (4 944 nodes) through real server jobs, on a moderately loaded machine, so they
compare the two backends rather than set a baseline.

| | `vello` (default) | `chromium` (`FAGENT_RENDER_BACKEND=chromium`) |
| --- | --- | --- |
| Runtime | One binary + `web/dist` + engine WASM; no Node, Playwright or Chromium | Node, Playwright Chromium, `worker/`, `renderer/dist`, `layout-step` |
| Peak RAM (server process tree) | ~324 MiB | ~1.4 GiB (1 393 MiB) |
| Server start | ~102 ms | ~303 ms |
| Board, cold (p50) | ~1 972 ms | ~2 501 ms |
| Frame, warm (p50 / p95) | ~125 / 162 ms | ~132 / 151 ms |
| Vectors (icons and shapes) | Drawn | Left out; the PNG says so with `VECTOR_NOT_DRAWN` |
| Image, conic, diamond, noise, pattern and mesh fills, gradient handles, turned radials | Drawn | Left out; the PNG says so with `CANVAS_NOT_DRAWN` |
| Pixels match | What the FAgent viewer draws: the same layout → text → `paint-vello` path (baselines above scale 1: see below) | What a Chromium browser draws (Canvas2D in headless Chromium) |

**Two renderers, one design.** The backends differ the way two browser engines do (Firefox's
WebRender and Chromium's Skia drawing the same page): geometry, colour, layout and text
positions are the same; the differences are at the level of anti-aliasing, text rasterization
and numeric precision. Measured against Chromium, 44 of 75 non-text parity cases stay under the
strict gate (< 0.5% of pixels differing by more than 8/255); the others differ in low-alpha
gradient and shadow tails, stroke edges at scale 1 and image sampling (0.5–1.8% of pixels on
white). Text differs in up to ~6.6% of pixels (Vello outlines vs CoreText glyphs), with identical
line positions and geometry at scale 1; above it, see the next section.

**Baselines above scale 1** ([Task 65](../tasks/65-benchmark-followups.md), part D). Layout is that of
a 1x screen: ascent, descent and half-leading are whole CSS pixels. Chrome rounds them to device
pixels, and puts each baseline on one, so on a 2x screen half of all texts sit a little higher or
lower than at 1x, nearly always by half a CSS pixel. PNGs of the `vello` backend (`render_frame`,
`export_nodes`) follow it at every scale above 1 (`LineExtents::baseline` in `crates/text` has the
rule, `Placement` in `crates/paint-vello/src/text.rs` applies it). Underlines and strike-throughs
move along and keep their distance and thickness, which Chrome also takes from device pixels: at 2x
its line can be one device pixel thicker or closer to the text.

- Unchanged: line breaks, boxes and every number of `inspect_layout` and `get_design_context`, whose
  line `y` stays the baseline of scale 1; pictures of scale 1 and below; `chromium` PNGs; SVG files,
  which have no scale.
- The viewers keep the baselines of the layout at every zoom, because texts would jump by a device
  pixel while zooming. So a 2x export and the same frame at 200% may differ by half a CSS pixel in
  the height of a text, seldom by a whole one.
- To compare HTML with a 2x PNG, give Chrome a real scale (`--force-device-scale-factor=2`). An
  emulated one (`deviceScaleFactor` of Playwright, the device mode of the developer tools) enlarges
  the layout of 1x and does not show what a 2x screen does.

Choosing:

- `vello` exports what the FAgent viewer shows, with no Node or Chromium at runtime, about a
  quarter of the memory and a faster cold start. The raster is single-threaded and CPU-only
  (a GPU export, Task 34 phase 5, was not pursued: raster is not the bottleneck); the warm p95
  was slightly above Chromium's in this run.
- `export_nodes` PNGs above 16 Mpx (up to 64 Mpx, so any frame at 2x) exist only on `vello`,
  drawn in row bands and streamed into the PNG
  ([Task 57](../tasks/57-large-frame-renders.md)); `chromium` stops at 16 Mpx.
- Dashed strokes (`stroke.dash`) are drawn only by `vello` (and the Vello viewer); `chromium`
  draws them solid, and says so (`CANVAS_NOT_DRAWN`) of more than one pair, a cap or an offset, as of smoothed
  corners, which it draws round. Likewise a stroke list (Task 55): `vello` draws every entry, `chromium`
  only the first (the scene's `stroke`; `extraStrokes` are ignored). Effects (Task 65)
  are drawn only by `vello`, and `chromium` reports them as `CANVAS_NOT_DRAWN`. So it does with a
  painted stroke, which it draws in its mean color, with the paint, outline and shadows of a text, which it leaves
  out, and with blend modes and all fills over the first, which it draws as if they were not
  there. It draws text without features and axes, every underline solid, and a text along a path straight, and says so
  (`TEXT_FEATURES_UNAVAILABLE`, `CANVAS_NOT_DRAWN`). It measures without features and axes, too, so its SVG files have none.
- `chromium` exports what a Chromium browser draws, so it is the closer reference when an agent's
  implemented HTML/CSS is scored against the design by raw pixel diff (for example "> 90%
  match"), where a 1–2% difference (text up to ~6.6%) can count. It needs the Node worker,
  Playwright Chromium and their artifacts at runtime. Element-level comparison
  ([Task 23](../tasks/23-implementation-conformance.md)) or a pixel diff that ignores anti-aliasing
  is less sensitive to the renderer either way.

`RENDER_BACKEND=chromium|vello` overrides a build's default at startup, provided that build
ships the runtime the backend needs.
