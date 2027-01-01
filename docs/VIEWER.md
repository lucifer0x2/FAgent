# Read-only browser viewer

The viewer lives in `web/` and imports the shared Canvas2D renderer from `renderer/`. React and Konva manage the editor shell, local pan/zoom, and selection overlays. By default, WASM computes default-state frame scenes and text lines with the shared Rust core in a browser Worker, using accepted snapshots and exact font bytes; failures fall back to the server. Use `?scene=server` to select server computation explicitly. See [build instructions, measurements and limits](VIEWER-WASM-SCENE.md). Both paths use the existing `paintScene` and `loadResources`; WASM does not paint. A blue outline highlights selection without resize handles.

The Vello engine is the default renderer: a Worker computes and draws the scene on the GPU (WebGPU first) and the main thread keeps a thin overlay; `?renderer=canvas2d` keeps the Canvas2D painter. See [Vello engine](#vello-engine-renderervello).

## Run

```sh
cd web
npm ci
npm run dev
```

The Vite server proxies `/api` to `http://127.0.0.1:3847`. Set `FAGENT_API_URL` to override that target for an isolated test server. `npm run build` creates `web/dist` for the production backend to serve. No demo data is created by starting the viewer.

Project → page → frame selectors use authored snapshots; layers are sorted by numeric storage `sortKey`. Viewport choices are frame size, desktop 1440×900, tablet 768×1024, and mobile 390×844. Frame size uses authored numeric width/height with an explicit 800×600 fallback for nonnumeric values. These choices request computed scenes and never change authored data. The inspector separates authored properties from frame-local computed bounds and records the scene revision.

Drag to pan; wheel, pinch or the zoom buttons to zoom; Fit or `F` to fit. The camera fits once when the selected project/frame/viewport preset first has a ready scene and a nonzero measured pane. Revision refreshes, authored frame dimension changes, panel toggles and window resizing preserve manual pan and zoom. Selecting another project, frame or preset starts a new camera scope; Fit always uses the currently displayed scene and pane dimensions. Wheel zoom is proportional to the wheel delta, so a mouse notch still steps about 1.1x while a trackpad glides in small increments. The frame name and zoom controls float over the canvas, which fills the pane edge to edge. Focus the canvas and use arrow keys to pan and `+`/`-` to zoom. Every layer is a keyboard accessible native button. The header buttons toggle layers and inspector, including at narrow widths; see [Panels and touch](#panels-and-touch) for resizing, narrow layouts and gestures. The canvas remains read only. Font resource import is the explicit mutation exception described below.

## Project fonts

**Fonts** in the header opens an accessible modal for the selected project. It lists
family, weight, style, license and whether a font is stored in the project or bundled
with FAgent. **Download** saves the original font bytes, including bundled
FAgent Noto Sans. Missing files are labeled unavailable.

**Add font** accepts TTF, OTF or WOFF2 files up to 10 MiB. Select the file and enter
its family, weight, style and optional license. Fonts are stored with the project;
there is no OS installation or system-font lookup. Imports do not replace fonts on
existing text nodes. The modal renders metadata in the UI's normal font and does
not claim to preview the selected font.

An interrupted response offers **Retry same import**, retaining the exact request
and idempotency key. A revision conflict refreshes the list and requires an explicit
new **Add font** submission. Switching projects clears the form and cancels requests
for the previous project. Escape closes the modal and returns focus to **Fonts**;
Tab stays within it. The modal scrolls on narrow/short screens.

## Element actions and links

Select an element to reveal **Copy link**, **Export PNG** and **Export SVG** in
the Inspector. Right-click a canvas element or layer to select it and open the
same small action menu. `Shift+F10`/the context-menu key works on layer buttons;
arrow keys move through the menu, Escape closes it and restores focus, and an
outside click dismisses it. The Inspector lists the authored properties; of a vector's `path` it
shows the first 200 characters and the length. Export uses authored frame dimensions and the existing
strict node-export pipeline, independent of viewer zoom/viewport. Pending work,
download completion and errors appear in an accessible status message. SVG keeps
live text rather than outlining it. Export requests never change design revisions.

`Cmd+C`/`Ctrl+C` copies the selected element's link. Native copying in text inputs,
editable content and selected page text is preserved. Clicking empty canvas clears
selection and input focus; a pan or right-click does not deselect. Empty selection
survives snapshot reconciliation and live SSE refreshes.

Navigation lives in the search query: `project`, `page` and `frame` identify the
scope; `node` is optional. A three-key address opens the scope without highlighting
an element. Four-key links also highlight the addressed node, including
percent-encoded virtual instance child IDs. `frame=%3Aall%3A` means All frames;
`page=%3Aall%3A` means [All pages](#all-pages) (Vello engine only).
The URL is the selection authority on load, reload and Back/Forward; legacy
`fagent.selection` storage is no longer read or written. Missing/invalid IDs
are normalized against the authoritative list/snapshot and display fallback notices.
Explicit choices push history; automatic defaults and revision cleanup replace
the current entry. Address-bar changes preserve other query parameters and hash.
Copy link keeps its canonical `/?project=…&page=…&frame=…[&node=…]` contract,
excluding transient viewport/cache/revision parameters. On the All pages board, links and
actions resolve the node's own page and root frame, so a copied link never carries `:all:` as
its page. The MCP connection instructions and
`skill://fagent/implement-frame.md` teach AI clients to confirm the exact node ID
with `find_nodes`, then read its `get_design_context`; deleted/moved IDs must be
reported rather than guessed. A stale browser address displays a fallback notice.

## Panels and touch

### Layers panel

The Layers list is virtualized (`web/src/components/Layers.tsx`, `web/src/components/layers/`).
The visible tree (collapsed nodes and closed pages skipped) is flattened into rows of a fixed
33 px (`ROW_HEIGHT`, matching `.layer-row` and `.layer-group-heading` in `workspace.css`); only
the rows inside the panel's scroll viewport plus 12 rows of overscan on each side are mounted,
each placed absolutely at its index × row height, and the panel turns off scroll anchoring. The
row holding keyboard focus stays mounted when it scrolls out of the window. Expanded/collapsed
state lives above the rows (`useLayerExpansion`), so it survives rows leaving the window: node
rows start expanded, and a new selection reopens its collapsed ancestors.

A new selection, a revision or the panel shown again scrolls the selected row to the centre of
the panel unless it is already fully visible; expanding or collapsing other rows afterwards
leaves the scroll alone. A virtual instance child has no row of its own, so its instance row is
revealed instead (the deepest selection ancestor with a row).

On the [All pages](#all-pages) board, frames are listed under one collapsible heading per page
(page accent dot, frame count). Pages start collapsed; the page holding the selection opens,
also after the user closed it by hand, and can be closed again.

### Resizing and narrow layouts

On layouts wider than 800 px, the inner edge of Layers and of the Inspector is a resize handle
(`PanelResizer`, an ARIA `separator`): drag it, use the arrow keys (16 px steps) or Home/End
(minimum/maximum), and double-click to restore the stylesheet's responsive default. Widths are
clamped to 200–500 px, each panel is also capped so the canvas keeps room, and the chosen width
is remembered per panel in `localStorage` (`left-panel-width`, `right-panel-width`; unreadable or
invalid values mean the default). A drag sizes the panel element directly and commits once on
release.

At 800 px and narrower the panels are overlays without resize handles (`usePanelVisibility`):
both start closed so the canvas gets touch input, only one is open at a time (opening one closes
the other), and the choice is kept in memory only. Wide layouts keep the remembered `left-open`/
`right-open` choice (default open). Crossing the breakpoint re-applies these defaults.

### Touch gestures

`useCanvasGestures` handles wheel zoom and multi-touch on the canvas host for both the Vello
engine view and the Canvas2D/Konva view; its pointer bookkeeping (`PointerGesture`) and the pan
step live in `hooks/canvasPointers.ts`. One pointer pans and taps: both views pan on the host
(Konva's stage drag is not used) with pointer capture, applying each move as a delta to the
latest camera (`panBy`). Wheel and ctrl+wheel (trackpad pinch) zoom about the cursor as a step on
the latest camera too, so a dense smooth-scroll stream (e.g. Mac Mouse Fix, momentum included)
composes with a drag in progress: the point grabbed stays under the cursor and nothing jumps.
A second pointer stops that pan: two fingers pinch-zoom about their midpoint and pan as the
midpoint moves, starting from where the fingers are when the second one lands; lifting one finger
keeps panning with the other. The pointer-up that ends a multi-pointer gesture is never a tap, so
a two-finger tap does not select or deselect. Pointer cancel and the host losing pointer capture
count as an up, and a new first pointer ends a gesture whose up was missed. On iOS Safari,
`gesturestart`/`gesturechange`/`gestureend` are prevented so the page itself does not pinch-zoom
over the canvas.

## Zoom rendering

The canvas paints the scene as vectors on every draw: a Konva `Shape` whose `sceneFunc` calls the
shared `paintScene` under the stage transform (zoom times `devicePixelRatio`). Text and edges are
therefore rasterized at the size they are shown, during a wheel or trackpad gesture as well as at
rest, up to the 4x maximum zoom, and the picture does not change once a gesture stops. Nothing is
re-rasterized or cached per zoom level: the Konva layer stays the size of the canvas pane, so a
zoom allocates no canvas and costs one paint of the scene per frame (about 1.4 ms p95 for an
857-node, 716-line scene in headless Chromium). Images are drawn with
`imageSmoothingQuality = "high"`, which only affects the viewer, never the worker PNG.
This describes the single-frame view. The All board paints the same vectors during a zoom
gesture, then caches each frame as a bitmap once the zoom rests
([VIEWER-FRAME-PAINT.md](VIEWER-FRAME-PAINT.md)).

`paintScene` is the same code the worker PNG runs through `drawScene`, which only validates the
pipeline, sizes and clears the target and sets its scale before painting. The viewer still draws
the scene once at 1:1 with `drawScene` when a job arrives: that offscreen canvas checks the
pipeline and stays byte-identical to the worker PNG, which is what the acceptance run compares.
Each node paints fill, then image or text; a node's `stroke` paints after its whole subtree
(`renderer/stroke.ts`), under ancestor clips and opacity but not its own clip, so an outside
stroke of a clipping frame stays visible. The engine paints `extraStrokes` the same way, each
over the previous one, and counts each entry as one paint for group opacity.
`npm --prefix web run test:zoom` measures sharpness against a `drawScene` reference mid-gesture
and at rest, canvas allocation, and frame cost on 800×600, 1440×900 and 2880×1800 fixtures.

## Opacity

`opacity` composites like CSS (`renderer/layers.ts`, `paintTree`): the scene is walked as a tree,
and a node below opacity 1 whose subtree issues two or more paints renders into an offscreen layer
at alpha 1, which is then drawn once at the accumulated opacity, so overlapping children do not
show through each other. A node's fill and its stroke count as two paints, so a faded stroked box
fades as one image like a CSS border. A single paint (a leaf, or a group with one painting child) folds the
alpha instead, which is identical and keeps such scenes byte-identical to the old per-node alpha.
A layer covers the device-pixel box of what its subtree paints (`renderer/scene-tree.ts`; text is
padded for glyph overhang; outside/center strokes widen it past bounds, and a node's own clip never
cuts its own stroke), clipped to the target and to clipping ancestors, offset only by whole
pixels so antialiasing matches direct painting. Layers are `HTMLCanvasElement`s: Chromium's
`OffscreenCanvas` clips without antialiasing. Live layers share a 16M-pixel budget; a group over it
folds its alpha like before and counts in `opacityLayerFallbacks` of `drawScene`'s result, next to
`opacityLayers`. The viewer allocates its layers on every draw (no pool): a 2880×1800 scene with
56 opacity groups measured about 3.4 ms p95 per zoom frame against 1.6 ms without them.

## Consistency

### All frames on a page

**All** is the default for initial, invalid, project and page selections. A valid saved
single-frame selection or element deep link remains respected. All shows every root
frame of the page on a shared pan/zoom canvas and persists across reload and SSE. Packing
(`fitFrameBoard`, `web/src/scene/frameLayout.ts`) uses actual frame dimensions and authored
order only: each frame, with a label band above it, goes to the highest free spot of a skyline
(`web/src/scene/skyline.ts`), then the leftmost, so short frames stack in columns beside a
tall one instead of starting a shelf row under it. Frames never fill holes under the skyline,
and a later frame never starts both above and left of an earlier one, so the order reads left
to right, top to bottom. The target width comes from a bounded search (40 log-spaced widths
between the widest frame and one long row) scoring the Fit envelope at a fixed 16:10 reference
view (`REFERENCE_VIEW`, 800×500 CSS px after the Fit margins: the pane of a 1440×900 window with
both drawers open) plus the wasted area. Label room is sized so labels read at that reference
Fit (28 px), which also holds on wider and taller panes. Labels stay 12 CSS pixels
at Fit and normal zoom, with ellipsis bounded to the displayed frame width. At extreme
zoom-out, collision-prone labels hide; names remain in Layers. Neither zoom/pan nor the pane
size (window resize, Layers or Inspector drawer) repacks: they only move the camera, which
keeps its scale and offset from the pane's top-left corner, as for a single frame (Fit or `F`
re-fits). About 10 ms for 200 frames (Node, Apple Silicon), computed once per change of frame sizes.

The whole board appears immediately with static skeleton slots. WASM computes one
frame at a time, yields for paint/input between frames and pauses new admissions while
the tab is hidden. Each frame replaces its skeleton as soon as its own resources are
ready; accessible `x/y` progress stays compact and the camera/geometry stays stable.
Production builds share a bounded IndexedDB scene cache between All and single-frame
views, always after an accepted authoritative snapshot, keyed by each frame's content
digest so unchanged frames are reused across revisions.
See [cache identity, bounds and verification](VIEWER-PROGRESSIVE-CACHE.md).
The board shares loaded manifests. Each ready frame keeps one bitmap at the resting zoom,
never larger than the canvas, so board redraws blit instead of repainting every frame; see
[VIEWER-FRAME-PAINT.md](VIEWER-FRAME-PAINT.md).
Server mode and fallback admit batches of four, waiting for confirmed terminal jobs
before advancing; unknown timeout/transport errors stop admission and expose Retry.
Failed frames retain labeled slots, and fallback retains completed browser frames.
Selection, actions, links and inspector stay frame-local; healthy current frames remain
inspectable during progressive loading and partial failure. Board revision changes keep
older scenes on screen until each frame revalidates (unchanged frames immediately); they
never expose old geometry as current to hit testing or the inspector.
Hidden nodes (`visible:false`, scene `hidden: true`) take no layout space and are skipped by
every paint path (Vello, Canvas2D, Chromium export, SVG, the DOM preview with
`display:none`) and by both hit tests (`web/src/canvasHitTest.ts`, the engine's `hit_test`);
selecting one in Layers shows a zero-size outline at its parent's origin.
Turned nodes (`rotate`, `flip`) are hit and outlined where the engine draws them: `bounds` keep the upright box of layout, and `quad`
has the four corners as they are seen (`crates/engine-wasm/src/spaces.rs`). The inspector says where that is. Copies of a repeated node are not hit.

See [ALL-FRAMES-REPORT.md](ALL-FRAMES-REPORT.md) for checks and the macOS Chromium
launch limitation. Unit regressions run in `npm --prefix web test`; the isolated
browser fixture is `npm --prefix web run test:all-frames`.

Selection persists in the URL query. Reload validates the project, page, frame, and optional node against the current snapshot, falling back to All when a frame disappears. A visible message explains removed page/frame/layer fallbacks.

The first snapshot request and event stream start together. SWR owns project-list and
snapshot server state inside the authorized viewer lifetime. Snapshot request keys include
project, known revision watermark, object representation, visibility scope and an explicit
metadata invalidation epoch; scene viewport/theme/frame parameters are independent. The
snapshot endpoint returns latest, so a newer response is stored only under its actual
canonical revision. Same-revision events, list refreshes, focus/reconnect and warm project
switches reuse that payload without another snapshot GET. Every stream open reconciles the
authoritative list/revision watermarks, and durable commits replay from the last accepted
HTTP snapshot cursor. Foreign/duplicate commits are ignored; newer commits advance the
watermark. Different revision requests share an in-flight latest read, then perform a
follow-up if the response did not satisfy a newer queued watermark. Explicit reset,
visibility and manual retry invalidate metadata even at the same authored revision, retaining
ETag/304 and monotonic snapshot checks. Reconnect uses bounded exponential backoff and jitter.

Each render request has an effect lifetime and validates project/revision/frame, expected job ID, viewport, theme/state, and source scene key. A newer revision in the same project/frame/preset retains the last ready scene and loaded resources while pending or failed. A compact, nonblocking status explicitly names the displayed scene revision and requested revision, with Retry on failure; the canvas remains mounted and interactive even during an active drag. The region exposes `aria-busy` while pending. Computed inspector geometry is suppressed until the scene exactly matches the current request, so it cannot silently mix with newer authored properties. Project/frame/preset navigation immediately hides incompatible content before effects run. Late resources and jobs cannot publish into a newer request. Pending jobs are polled at 500 ms and time out after 45 seconds. The top-level job error is distinct from snapshot/connection error; missing fonts and assets display labeled shared-renderer placeholders and explicit status text. Scene and authored revisions are displayed separately.

`npm --prefix web run test:continuity` covers rapid revisions, retained Stage/canvas identity,
zoom and active drag during refresh, failed/retried renders, mismatched and obsolete jobs,
authored dimension changes, panel/window resizing, explicit Fit/F, and deliberate scope changes.
Its in-memory fixture and Vite server use random loopback ports and are cleaned up after the run.

### All pages

With the Vello engine the Page selector lists **All** first (described by its page count).
`page=%3Aall%3A` (`ALL_PAGES` in `web/src/frameScope.ts`, never sent to the server as a page ID)
shows every root frame of every page on one board, in page order; the frame scope is always All
frames. Canvas2D (chosen, server scenes, or the engine fallen back) has no All pages board
(`useAllPagesBoard` in `web/src/engine/useEngine.ts`): the option is not offered and an All pages
address moves to the first page with All frames (replacing the history entry).

All pages is the default scope: an address without `page` (fresh open, project switch, public
viewer) whose `frame`/`node` names no page opens the board and writes `page=%3Aall%3A&frame=%3Aall%3A`
back with replaceState, so a reload shows the same view (`reconcileSelection` in `web/src/state.ts`).

**Layout** (`fitPageBoard`, `web/src/scene/pageBoard.ts`). Each page's frames are packed as on a
single page board, with padding and label room scaled by that page's own fit unit (board units
per screen pixel when the page alone is fitted into the reference view), so any page zoomed to
fit shows about the same padding and label size. The pages are then packed as blocks with the
same skyline packer and width search, so small pages stack beside a tall page instead of in a
row under it; blocks are spaced by the mean fit unit, with room above each block for its page
title sized to read at the whole board's Fit in the reference view. As with `fitFrameBoard`,
positions depend only on the content (frame sizes, pages, authored order), never on the pane
size, the drawers or zoom. About 7 ms for 200 frames over 30 pages.
Each page also has a focus rectangle: its area plus the title room above it.

**Sections** (`web/src/engine/sections.ts`). Page backdrops (light tint and a 1 px square outline
in the page's accent colour, cycled per page) are painted on the `.engine-underlay` canvas under
the engine image, which clears to transparent. Title tabs (page name and frame count, 13 CSS px)
are painted on the overlay above each page, never over its content; when the page's top is
scrolled off, the tab stays pinned to the top of the canvas. A crowded tab drops the count, then
ellipsizes the name up to the next tab, and shrinks to an accent dot when no name fits. Clicking
a tab zooms to that page (`fitTo` its focus rectangle).

**Selection.** The Frame selector lists every frame with its page name as description; choosing
one opens that frame on its own page. Reconciliation keeps a selected node of any page while the
board is shown. Layers groups frames under their pages ([Layers panel](#layers-panel)), and
links and actions resolve the node's real page and frame. The canvas title reads
`All pages · <pages> · <frames> frames`.

## Live workspace

The viewer keeps **exactly one `EventSource` per tab**. The server speaks HTTP/1.1 without TLS, so
a browser allows about six connections per origin; two streams per tab would starve snapshot, job
and asset requests after three tabs. With a project selected the tab uses the project stream
(`/api/v1/projects/{id}/events`); with none (an empty workspace) it uses the workspace stream
(`/api/v1/events`). Switching closes the previous stream before opening the next, and a failed
stream is closed before its backoff timer opens a replacement.

No stream opens until `GET /api/v1/viewer` answers. When it reports `liveUpdates:false` (a public
listener with live updates off, see [SERVER.md](SERVER.md#public-live-updates)) the tab opens no
`EventSource` at all: `useProjectLive` reports connection `static`, the status bar shows
"Reload for latest" instead of Live/Reconnecting and hides "Follow agent", the project list does
not revalidate on focus or reconnect, and the public preview keeps the snapshot it loaded. A
reload reads the newest revision.

- **Live project list.** `project_created` refreshes the authoritative HTTP list. All pages
  are read before publishing membership. While the workspace is empty the viewer selects
  the first listed project and switches to its project stream; otherwise a short notice
  names the new project. A hint alone cannot add a project to the selector.
- **Activity marks.** `project_activity` from another project bumps its revision in the list,
  marks it with `●` in the selector, shows a count next to the selector and a short notice with
  the project's name. It never refetches the snapshot in view. Selecting the project clears its
  mark and loads its newest revision.
- **Hints are not durable.** Every stream open/reconnect and reset refreshes
  `GET /api/v1/projects`, including pagination. HTTP owns visible membership; hints retain
  newer revision watermarks for listed projects. Unchanged watermarks reuse snapshots;
  reset/visibility events explicitly revalidate snapshot metadata. Removed projects and
  snapshot 404s invalidate their cached payloads.
- **Follow agent** (status bar checkbox). When on, `project_created` or `project_activity` moves
  the viewer to that project. It is **off by default** (`FOLLOW_AGENT_DEFAULT` in
  `web/src/hooks/useFollowAgent.ts`), because jumping away from the project in view loses
  context, and the choice persists in local storage (`fagent.followAgent`) when available.

Code: App explicitly composes `useProjectList` (SWR list and revision hints),
`useProject` (URL-derived selection/fallback notices only), `useSnapshot` (SWR snapshot), and
`useProjectLive` (single-stream handlers, follow/activity). `useProjectStream` owns connection
lifetime/backoff; `useFollowAgent` owns the follow preference. Pure reducers
`mergeProjects`, `bumpRevision`, `markActivity`, `clearActivity`, `pickProject` and
`followTarget` live in `web/src/state.ts` with unit tests. Passive scene viewing sends only GET;
explicit font imports and computed exports use their documented POST endpoints.

The scoped cache retains at most eight latest project snapshot payloads, with no historical
trees. Revisiting an evicted project reads it again. Small request/pointer/epoch records
remain until that project is evicted or the authorized route unmounts. Locking/unmounting
discards the whole provider and aborts its pending snapshot reads; another authorization
lifetime cannot reuse its payloads or validators.

`useNavigationUrl` observes history through `useSyncExternalStore`; selection is
never copied into a React reducer or localStorage. Pure selection transitions are
applied to the address, with obsolete-address checks before automatic writes.
Follow hints for unlisted projects wait for authoritative membership and cancel
when the user navigates, disables follow, retries, disconnects or unmounts.
See `docs/URL-NAVIGATION.md` for verification and the navigation contract.

## Vello engine (`renderer=vello`)

Default renderer since 2026-11-17 (built in Task 30, P1 of [VELLO-GPU-RENDERER-RESEARCH.md](VELLO-GPU-RENDERER-RESEARCH.md)).
Canvas2D/Konva remains selectable and is the fallback; this path never removes it. Dashed strokes
(`stroke.dash`) are drawn only by the engine: Canvas2D (and so `?scene=server`) draws them solid and
the HTML preview uses CSS `border-style: dashed` for one pair of lengths, and a path for
longer patterns, caps and offsets, which Canvas2D reports as `CANVAS_NOT_DRAWN` (Task 65), like
round corners in place of smoothed ones. A stroke list (Task 55) reaches the scene as
`stroke` plus `extraStrokes`: the engine and the HTML preview (one `.oc-stroke-<k>` overlay per
entry) draw every entry; Canvas2D and `?scene=server` draw only `stroke`. Fills that Canvas2D does not
know (Task 65: images, conic and diamond gradients, handles, turned radials, noise, patterns, meshes) come as `extraFills` over a
`transparent` `fill`, so it draws nothing for them. Nor does it draw a text with a paint, `textStroke` and
`textShadow`; a painted stroke it draws in its mean color. A text
with `fontFeatures` or `fontVariations` it draws without them at the measured places, and every underline as
a solid line in the color of the text; one along a path (`textPath`) it draws straight. The
viewer counts all such nodes as it does vectors (below), and the notice bar says, likewise also when it is off,
`CANVAS_NOT_DRAWN: nodes are without fill (2), textPath (1) in the Canvas2D fallback`. The scene module built for it finds no `gaps` (`skipInk`): that needs
outlines, 78 KB of WASM (brotli) that only the engine has.
Of a list of fills it draws the first, if it knows that, and it knows neither `blendMode` nor `showBehind`, `mask`, `isMask` nor `adjust`. Turned nodes (`rotate`, `flip`) it draws
upright and repeated ones once, and `web/src/canvasHitTest.ts` finds them there. The viewer counts these
nodes as it does vectors (below), and the notice bar, when it is on, says
`CANVAS_NOT_DRAWN: nodes are without fill (2), rotate (1) in the Canvas2D fallback`.

**Vectors on Canvas2D** (Task 61). Nodes of kind `vector` are drawn by the engine and the HTML
preview, never by Canvas2D: their own `fill` is `transparent`, so it paints nothing in their place.
The viewer then counts the shown vectors (`web/src/scene/undrawnVectors.ts`; hidden ones and those
faded out by `opacity:0` are left out, a board is counted as a whole) and says `VECTOR_NOT_DRAWN: 12 icons and shapes are not drawn
by the Canvas2D fallback`. Like the notice of a renderer fallback, it shows in the notice bar even
when the bar is switched off (`web/src/app/viewerNotice.ts`): beside the fallback's notice when
both apply, and in front of missing resources and other diagnostics when the bar is on. The note
that a Chromium server adds about its own PNG (`VECTOR_NOT_DRAWN node=…`, and `CANVAS_NOT_DRAWN`) is not repeated here or
in the preview. Of what other nodes lack the viewer itself says, when the bar is on,
`CANVAS_NOT_DRAWN: nodes are without fill (2), cornerSmoothing (1) in the Canvas2D fallback`.

**Selecting it.** With no choice the viewer starts the engine at WebGPU (`?renderer=vello` is the
same). `?renderer=canvas2d` (or `localStorage["fagent.renderer"] = "canvas2d"`) keeps Canvas2D,
and so do server scenes (`?scene=server` or `fagent.scene`), which only Canvas2D consumes; an
explicit renderer wins over the scene choice and the query wins over storage. `?renderer=webgl2`
and `?renderer=cpu` start further down the chain (testing). Browser tests of the Canvas2D painter
pin it with `web/tests/canvas2d.mjs`. `?glyphAtlas=1` switches GPU text from outlines
to the experimental `vello_gpu` glyph atlas (outlines stay the default and the fallback). The status
bar shows the backend (`Vello · WebGPU`, `Vello · WebGL2`, `Vello · vello_cpu`).

**Text beside a 2x export** (Task 65). The engine draws baselines where the layout has them, at every
zoom. PNGs above scale 1 have them where Chrome puts them on such a screen, for half of all texts
about half a CSS px away ([ARCHITECTURE.md](ARCHITECTURE.md#export-backends-chromium-vs-vello)).

**Architecture.** One dedicated Worker (`web/src/engine/engine.worker.ts`) owns one module,
`crates/engine-wasm` (scene-wasm compute + paint-vello encoder + `vello_gpu`/`vello_cpu`):

- The page sends the accepted snapshot once per revision (`sync`), the frame targets, the board
  layout and the camera. The worker parses the snapshot once, computes frames one at a time
  (fonts fetched and hash-checked in the worker, images decoded with `createImageBitmap`; see
  "Font and image loading" below), keeps
  every scene in Rust and draws on its own `OffscreenCanvas`, at most one draw per worker
  animation frame and camera redraws capped at about 60/s ([draw cap](#level-of-detail); layout redraws are not capped). Between two frame computations the worker yields through a `MessageChannel`
  (`web/src/engine/yieldTask.ts`; a nested `setTimeout(0)` chain is clamped to 4 ms per frame),
  so camera, layout and sync messages received meanwhile run first, and a camera or layout
  change is drawn before the next frame starts (also after a frame fetched its fonts, since
  messages ran during the fetch). Waits on the GPU (backend attach, renderer and
  present probes) poll on a timer instead (`pollTask`), so they do not spin the worker. Committed frames are drawn progressively but
  paced (`web/src/engine/drawPacing.ts`): every draw encodes the whole board, so the first frame
  of a sync is drawn at once and later ones together at most once per gap (10× the last draw
  time, 100–250 ms); the last ones are drawn right before `synced`, so they never wait for an
  animation frame (hidden or non-composited page). A committed frame's `frame` message is held
  until the image that shows it and posted just before that `drawn`, so the page never drops a
  skeleton before the pixels; camera and layout draws in between show held frames without
  releasing them (releasing would change hug heights, hence the layout, one draw per frame
  again). If that last draw fails (no backend, a GPU error), the held frames and `synced` wait
  for the first image the rebuilt or next backend draws, then go out in the same order (frames,
  `drawn`, `synced`); a newer sync drops the pending `synced`. Failed and reused frames are
  reported at once, except a reused frame whose message from an older sync still waits for its
  image (that draw failed): it waits with it. Unchanged frames (same content digest) move
  to the new revision without recomputing and repeat the summary and missing assets the engine
  shows, so a view that never received them (another scope showed the frame first, or a newer
  sync replaced the view) replaces that frame's skeleton too. A frame stays drawn until its
  replacement is committed; a commit the engine refuses (the frame was released meanwhile) is
  reported as that frame's error, never as shown. Frames are computed only once the backend is
  attached (its async setup would otherwise wait one whole frame computation per step).
- Each draw goes to the page as an `ImageBitmap` (`drawn`, transferred) with the layout and camera
  it was drawn with. The page shows it on a `bitmaprenderer` canvas and, in the same task, places
  it for the current camera with a CSS transform (`web/src/engine/staleCamera.ts`). A frame
  computation (~0.75 s for a large frame, synchronous WASM) keeps the worker from redrawing; during
  it a pan or zoom moves and scales the last image with the overlay, and the next draw replaces it
  in the same main-thread commit as its placement. A canvas transferred to the worker would reach
  the screen on the compositor's own schedule, out of step with the overlay.
- **Overscan.** Off by default. The server environment variable `FAGENT_VIEWER_OVERSCAN` (percent
  per side, integer or decimal 0–50, default 0; an invalid value stops startup) sets how far the
  worker draws beyond each viewport edge; for example `FAGENT_VIEWER_OVERSCAN=10` draws 10%. Both
  listeners report it as `overscan` (ratio, `0.1`) in `GET /api/v1/viewer`; `useEngineStart` reads
  it (`useViewerOverscan`, 0 while pending, after a failed probe or from an older server) and
  `engineClient.setOverscan` sends it to the worker as an `overscan` message, before or after the
  worker starts. With ratio 0 the canvas is exactly the viewport and stale placement is unchanged.
  With a ratio r (`web/src/engine/overscan.ts`; margin = round(r × side) device px per axis) the
  worker draws a canvas of viewport + 2·margin with the camera offset by the margin, and `drawn`
  carries the margin. The page places
  that image at −margin (`stalePlacement`), so on-screen pixels match the camera exactly, and while a
  new image is pending a pan of up to the margin slides in drawn pixels instead of a blank strip. The
  margin shrinks (never the viewport) so the canvas fits the backend's max texture size (WebGPU device
  `maxTextureDimension2D`, WebGL2 `MAX_TEXTURE_SIZE` capped by `MAX_RENDERBUFFER_SIZE`, 4096 when
  unknown, e.g. vello_cpu); `fagentEngine.status().overscan` reports `{ratio, x, y, maxTexture}`. The
  vello host uses `overflow: clip`. Hit tests, outlines, labels, Inspector bounds and `fitTo` use the
  page camera, unchanged. Cost of 10% on `engine-board` (WebGPU, DPR 2, A/B in one session): no measurable
  change at Fit (all 12 frames already in view; run-to-run noise ±5 ms), ~100% pan p50/p95 4.3–6.2 /
  4.9–8.6 → 8.5–11.9 / 10.9–14.0 ms (253 instead of 177 nodes encoded, 1.44× pixels).
- Scenes never come back. The page receives a small summary per frame (revision, size,
  diagnostics, missing assets, renderer version, hit area) and asks the engine for hit tests and
  node bounds (`hit_test`, `bounds`, `frame_status`). Clicks outside every frame's hit area are
  background immediately, as on the Konva canvas.
- The main thread draws only a thin Canvas2D overlay (`web/src/engine/overlay.ts`): frame labels
  (12 CSS px, screen space), skeleton and error slots, hover and selection outlines, and on the
  [All pages](#all-pages) board the page title tabs (page backdrops go on a Canvas2D underlay
  below the engine image). Selection changes send nothing to the GPU.
- Board drawing (`crates/engine-wasm/src/draw.rs`): per placed frame the white box with the Konva
  drop shadow, then the scene through the shared encoder. Always on: WASM `simd128`, viewport
  culling (whole frames and subtrees). Level of detail from Task 29: text below 4 device px is
  drawn as bars; shadows use the analytic blurred rect below device scale 0.5 and the filter layer
  above.

**Engine scene cache (Task 42).** The worker keeps computed frames on disk, so reopening a
project whose frames are unchanged imports them instead of running `frame_keys` and `compute`
(measurements below):

- **Store.** IndexedDB `fagent.engine-scenes`, opened in the worker and separate from the
  Canvas2D `fagent.browser-scenes` (`web/src/engine/recordStore.ts`; policy in `sceneCache.ts`).
  `records` are keyed by `[build, projectId, digest, width, height, theme]`, never a revision:
  the record bytes, the fonts `[{id, hash}]` and assets they draw with, and their size. `usage`
  holds the same keys with size and last use, so eviction never loads records; `manifests` map
  `[build, projectId, etag, framesKey]` (`framesKey` = SHA-256 of the theme and frame list) to a
  digest per frame id. `build` is the module's content hash (its manifest file name) plus the
  record format; a module without a hash keeps nothing. A worker's first committed write deletes
  every row of other builds, once per worker: a tab left open on another build (across a deploy)
  does not wipe this build's rows on each of its loads, nor this one its rows.
- **Records.** `export_record` writes a committed frame (`crates/engine-wasm/src/record.rs`,
  format 1): JSON of the scene, its structured diagnostics, the request viewport and digest,
  serialized from the frame's own paint scene (no second copy in memory). Every `f32` reads back
  bit for bit (digits that would round differently through `f64` are written as their exact
  `f64` widening; `float_roundtrip` parses `f64` exactly), so an imported frame paints,
  hit-tests and measures like the computed one. `import_record` stages exactly what `compute`
  stages, restamped to the accepted revision like `reuse` (its `sourceSceneKey` names the
  computing revision), and refuses a record whose format, project, frame, viewport or digest
  differs, one that repeats a node id, or one whose fonts are not all loaded (an error, never a
  frame without text).
- **Bounds.** Records measured 61 KB on average on the 229-frame fixture (14.0 MB) and 62 KB on
  the 904-frame one (56.2 MB): 2,000 records / 256 MiB (two 1,000-frame boards of such frames, e.g. before and
  after a shared token edit), 16 MiB per record (larger ones are not stored; counted as
  `oversized`), least recently used first on write (a load's imports and manifest hits refresh
  their last use, and records touched in a batch rank as used now before that batch evicts, so a
  load never evicts what it has just imported); 32 manifests. The Canvas2D cache's 256 entries
  would not hold one large board.
- **Load.** `sync` carries the strong ETag the server sent with the accepted snapshot
  (`useSnapshotEtag`). A new ETag at the same revision (a 200 with new bytes) sends the snapshot
  again, and the worker trusts an ETag only when it arrived with the snapshot it loaded, so
  digests are never filed under another representation's ETag. The worker reads the manifest
  for that ETag and frame list: a hit gives the digests without `frame_keys`; a miss runs
  `frame_keys` and stores them; a sync superseded during that read stops before `frame_keys`
  and stores nothing. Then one readonly
  transaction asks for every frame the engine does not already show with its digest; each
  record resolves on its own, and the read starts before the first frame, so it overlaps the
  backend attach. Per frame: in-memory `reuse` first, then a stored record (its fonts through the
  hash-checked path, `import_record`, images as for a computed frame, commit), else `compute`.
  Imports wait for the backend like computations: on a warm reload the attach ends ~60 ms after
  `sync` (no `frame_keys` blocks it any more), so starting imports earlier could save at most
  that. Restored frames never trigger the first-frame draw of a sync (`drawPacing.ts`): they are
  shown once the progress gap has passed since the first of them, or right before `synced`;
  the first computed frame of the sync is still drawn at once after restored ones were shown.
- **Writes.** After `synced` (after the draw that shows the frames): one `export_record` per
  yield, never while a load runs, in batches of at most 64 records / 32 MiB per transaction,
  with the manifest and the last use of imported records.
- **Failures.** Opening has a 1 s deadline, a read 3 s, a write 10 s; a timeout, quota error or
  blocked database reads as a miss or skips the write. A record the engine refuses (damaged,
  another format) is deleted and its frame computed and written again; a damaged font list
  computes too, and a damaged manifest (digests not an object of strings) is a miss. A font a
  record lists but whose fetch fails is not remembered as failed (computing asks which fonts
  the frame needs and reports those); neither is a failure of a sync a newer one replaced. Retry
  (`bypass`) reads neither manifest nor records and replaces what it
  recomputes; a newer sync aborts the older one's read. The cache never fails a frame.
  `fagentEngine.status().cache` reports hits, misses, bytes and time read, imports, rejections,
  writes and pending writes.
- **Access.** The cache never decides access: the worker reads it only for a sync that carries a
  snapshot the server answered in this session (digests from that snapshot or its ETag). It holds
  computed scene records, digest manifests and verified font bytes; no credentials, tokens or
  snapshot JSON. `navigator.storage.persist()` is called where the worker has it (browsers expose
  it to windows only, so no permission prompt is raised).
- **Fonts.** Fonts are served without caching headers, so every load fetched and hash-checked
  them again, mostly before the first import: an 86 ms font window in a 631 ms warm `synced`
  (14%, above the 5% threshold of Task 42 item 5) before this cache, 0 after it. The worker
  keeps verified font bytes in the Cache API (`fagent.engine-fonts`, `web/src/engine/fontCache.ts`),
  keyed by content hash under a synthetic same-origin URL, at most 64 fonts and 128 MiB (oldest
  stored first; sizes kept in a response header, so eviction reads no font body; a font over
  128 MiB is not kept); a hit is hash-checked again and a damaged entry fetched anew. A failed
  `caches.open()` is retried by the next load; a put over the origin's quota frees at least
  that font's size from the oldest entries and is tried once more (the fetched bytes are used
  either way).

**Fallback.** WebGPU (adapter + device + Vello renderer probe) → WebGL2 (`failIfMajorPerformanceCaveat`,
probe) → `vello_cpu` into an `ImageBitmap` (`transferFromImageBitmap`) → Canvas2D for the rest of
the session. A canvas keeps its first context type, so each step draws on a fresh worker canvas
(and the page mounts a fresh display canvas). A lost
WebGPU device is rebuilt once on the same canvas; a second loss moves to WebGL2. WebGPU also leaves for WebGL2
(for the session) when it fails without losing the device: a one-time present probe at attach
(`web/src/engine/presentProbe.ts`: two 16 px frames of known opaque colours through the real
canvas path, `getCurrentTexture` → submit → `transferToImageBitmap`, read back in the worker; ~13 ms
once in headless Chromium, nothing per frame) catches a canvas that stays blank, keeps a stale
frame or swaps channels, which Vello's offscreen renderer probe cannot see; uncaptured GPU errors
(validation, out of memory, internal; wgpu's web backend installs no handler, so they would only
reach the console) are captured in Rust and checked before each render and every second; a
render/present that throws fails over too. A Rust panic aborts the module: the page moves to
Canvas2D with "Engine module aborted: …" (the panic text is logged as `fagent engine panic: …`).
Each fallback is also logged as `[fagent engine] …` in the console. Debug hooks for these paths:
`?engineDebug=1&gpuFault=blank|throw|error` (at attach) and `fagentEngine.gpuFault(…)` (later). Every step is
recorded (`window.fagentEngine.state().notes`, the view's diagnostics); a module that cannot load
shows "Vello renderer unavailable; using Canvas2D: …" and never leaves a blank canvas.
`window.fagentEngine` (status, state, camera, selection, `loseDevice` test hook) exists only in
this mode.

**Build.** `npm run build:engine-wasm` (needs `wasm32-unknown-unknown` and wasm-bindgen 0.2.129, as
for scene-wasm) builds the speed profile (O3, thin LTO, `+simd128`, `panic=abort`) and writes
`web/public/engine-wasm/fagent_engine_wasm[_bg]-<content hash>.{js,wasm}` with `.br`/`.gz` and a
`manifest.json` the worker reads with `no-store`; `vite build` copies them to `web/dist`. The
server marks the hashed `.js`/`.wasm` (and their `.br`/`.gz`) `immutable` for a year while the
manifest stays `no-store` ([cache policy](VIEWER-CACHE-POLICY.md)). Docker
builds it in the `engine-wasm` stage. Without the module, `renderer=vello` falls back to Canvas2D.

### Effects

Effects and the paints `noise`, `pattern` and `mesh` (Task 65) are pictures the engine makes with `vello_cpu`
and keeps as textures ([ARCHITECTURE.md](ARCHITECTURE.md)). `render()` makes those in view for 4 ms at most, one at least;
`unfinished()` then says whether some are left, and the worker draws again at the next animation frame until
none is. A board at rest draws nothing. `status().lastRender.unfinished` is the same for tests. Textures are
deleted when others take their place or their frame is released (WebGPU ones destroyed, as nothing else frees them before garbage is collected); after
a commit the old ones are drawn until the new ones are made. A new surface (a lost device, another backend) gets
pictures of its own. A 390 × 90 px bar takes 0.4 to 2.3 ms in WASM (radius 40 to 4, Apple M3 Pro), the very
first one after the module loads up to 8. Noise takes 2 to 7 ms, a mesh 1, a tile less; an effect on 1 Mpx (500 ×
500 px) 24 ms for a dither, 43 for a halftone, and for a texture 24 where most of the layer is of one color, else 80. A 390 × 90 px bar of `glass` takes 9 ms and one whose blur grows 8, 1 Mpx of either 40 to 50.

### Font and image loading

Task 36 item 4 (`web/src/engine/frameLoader.ts`, `fontFetches.ts`, `fontLookahead.ts`,
`fetchSlots.ts`):

- A frame's missing fonts are fetched at once and loaded into the engine in `required_fonts`
  order; a font without a manifest or already in `failedFonts` fails the frame with
  `Missing font: <id>` before anything is fetched. After each awaited fetch the loader checks that
  its sync is still current and loads nothing otherwise.
- Fetches go through one in-flight map keyed by `id:hash`, so a font is never fetched twice while
  a fetch is running; a failure counts against a font (`failedFonts`) only when it was the frame's
  own attempt in the current sync, otherwise the frame fetches once more. Settled and queued
  fetches are released when the loader goes idle.
- A lookahead (`PREFETCH_FRAMES = 4`) plans the next frames' fonts with `required_fonts` (memoized,
  so it still runs once per frame) and starts their fetches. It skips frames the engine reuses and
  plans a frame with a scene cache read only once that read misses, so a warm reload never asks
  for fonts early. The first plan runs before the backend-attach wait: it reads font requirements
  and fetches, it never computes.
- Fonts and images share `FETCHES_AT_ONCE = 5` request slots (one HTTP/1.1 connection per origin is
  left for the page's event stream; the 10 s fetch timeout starts only when a slot is taken).
  A frame's own fonts and images take the next free slot before lookahead fetches, and the
  lookahead holds at most four running slots.
- A frame's images are fetched and decoded concurrently; each is added once it and every earlier
  one have settled, so `missing` keeps the order of `summary.assets` and only a few decoded images
  wait at a time. One that is adjusted (`adjust`) is an image of its own there: its ID is that of the asset and what is
  done to it (`assetOf`), and the engine applies that to the pixels when it gets them and drops it with the last frame
  that has it.

The route chunk (`App`/`PreviewApp`) is revealed without a Suspense fallback (Task 36 item 3,
`web/src/app/RouteBoundary.tsx` `routeModule`): it renders the same "Loading viewer…" status while
the chunk loads and shows the module with a plain state update, so React's 300 ms retry throttle
after a committed fallback no longer delays the app. The import still starts only when the route
renders behind `ViewerGate`.

### Level of detail

Task 52 ([tasks/52-zoom-band-node-lod.md](../tasks/52-zoom-band-node-lod.md)). The mechanism
lives in `crates/paint-vello` (`lod.rs`, `encode.rs`), the zoom policy in the engine
(`View::lod()` in `crates/engine-wasm/src/draw.rs`), and the threshold N on the page.

**Collapse rule.** While walking a frame, after the hidden, cull and zero-opacity tests and
before any cache or path lookup for the node, a subtree whose stand-in rect has a longest side
× decision scale below the threshold is drawn as its stand-in and its children are not
visited. The stand-in is built once per frame in `Prepared` and does not depend on the camera:

- Rect: the union of the node's own bounds and its visible descendants' rects (no shadow,
  stroke or text growth, but all that a vector paints), each clipped by its clipping ancestors. A zero-area box (a
  1000 × 0 divider) with a centre or outside stroke uses the stroke's outer rect instead.
  Rects and their longest sides are contiguous `f32` arrays, so the test reads one `f32` per
  visited node.
- Never collapsed: a node with no rect that can still paint (a 0 × 0 box with a spread
  shadow, text lines outside a zero box) has longest side ∞, so it is always drawn in full;
  so are its ancestors below the nearest clipping one, whose stand-ins could not cover that
  paint (a clipping ancestor bounds it and may still collapse). A node with no rect that
  paints nothing has longest side 0 and collapses to nothing.
- Color: a coverage-weighted (area, premultiplied) average over that rect, in paint order:
  the own fills (a gradient as the mean of its stops, an image as a neutral gray, `#c8ccd2`), text as
  its greek bars (0.55 × font size per line at 40% alpha, more with an outline, whose color is mixed in), an image node as that gray, then the children's
  stand-ins as one layer source-over (each child taken to overlap the ones before it as
  little as the areas allow: side by side they add up by area, as child groups do, and a
  child over a full-size one composites over it), then the stroke ring by its area; node
  opacity last. Hidden nodes, nodes with opacity ≤ 0 (the encoder returns before
  drawing them) and shadows add nothing, to the rect or to the color.
- Drawn with one `fill_rect` at the inherited alpha, no path and no layer. `StandIn::OwnFill`
  (the node's own fill only) exists for comparison images in the bench.

**Bands, ramp and gate** (`View::lod()`). The device scale is quantized down to a power of √2
(band = floor(2 · log2 scale)) and the decision uses the band's scale, so a subtree changes
level only at a band edge, never within a gesture. Nothing collapses at device scale ≥ 0.5
(`LOD_GATE_SCALE`), so there the only difference from LOD off is clip elision (below). In
the four bands just below the gate (`LOD_RAMP_BANDS`) the threshold halves per band towards
it: for N = 32,
32 below 0.177, then 16, 8 and 4 px in the band just under 0.5, so nothing pops at the gate.
`EncodeOptions` carries the result (`collapse_below_px`, 0 = off, and `lod_scale`, the
band's scale); `vello_cpu` export and parity captures never set it and stay byte-identical
(the parity worker calls `set_lod(0)`).

**Clip elision: on at every scale while LOD is on** (`View::options()`, user decision
2026-11-30). A clipping node's layer is skipped when every visible child's culling extent
(shadows to 3 sigma) lies inside its box and the child's 4 corners lie inside the box rounded
by the largest corner radius, or by all that a smoothed corner takes of an edge
(`cull::inside_clip`, precomputed per node). Image and text
descendants count with their "MISSING IMAGE/FONT" placeholder box too (resources are not
known when this is precomputed, and the label runs past a small node). It is not
guaranteed byte-identical (antialiasing at touching edges, layer compositing rounding), so it
is tied to LOD being on (`set_lod(n)`, n > 0: every viewer preset except Off) and stays off
for export, the `vello_cpu` PNG and the parity captures (`set_lod(0)`). Measured with elision
forced on every path: CPU bench hashes all change (random scenes: max channel diff 2, 0.015%
of pixels), while `parity.mjs --gpu` keeps all 308 digests: its fixtures have clipping nodes
in only 2 cases and none of those clips is elidable, so parity does not exercise it.

**Also gated by LOD**: the frame backdrop shadow is not drawn when its device
blur (sigma 7.07 × scale) is below 0.5 / √2 px, which is below a scale of 0.05.

**Stats.** `DrawStats` and `lastRender` report `visited` (nodes the walk tested: hidden, culled,
collapsed and drawn) and `collapsed` (stand-ins drawn, counted at their root); `nodes` counts
only fully drawn nodes. `layers` now counts every pushed layer: clip layers of nodes and
images, shadow cut-outs and blurs, dash clips and stroke-wedge clips, plus opacity layers
(before Task 52 image clips and the shadow, dash and wedge layers were missing). On the
400-frame bench board at Fit with LOD off that is 27,633 (27,232 clip + 401 opacity).

**Known limit.** Collapse prunes subtrees, so dense content that is flat (many direct children
of one node) or drawn at scale ≥ 0.5 still costs O(visible nodes) per draw, by design. Phase 3
plans grouping runs of consecutive children for flat trees.

**Threshold.** The engine draws a subtree smaller than N device px on screen as one stand-in
rect; it applies its bands, ramp and 0.5 scale gate to N. The main thread picks N
(`web/src/engine/lodSetting.ts`; workers have no `screen` or `devicePixelRatio`) and sends it
to the worker as `{type: "lod", collapseBelowPx: N}` (0 = full detail), before or after the
worker starts; the worker calls `engine.set_lod(N)` (wasm, `f32` device px) and redraws once.

- Default: D = `screen.width` × `screen.height` × `devicePixelRatio`²; auto N = clamp(round(
  sqrt(D / C)), 8, 64) with C = 5,000 (to be tuned in phase 2): 20 px at 1920×1080 DPR 1, 32 px
  at 1440×900 DPR 2, 54 px at 2560×1440 DPR 2, 64 px (the clamp) at 2880×1800 DPR 2 and above.
- Presets (the "Level of detail" select after Fit in the zoom controls of the Vello view,
  `web/src/components/LodControl.tsx`): Detail ×0.5, Balanced ×1 (default), Fast ×2, Off (0,
  always full detail; its note says it may be slow on large boards). N = round(auto N × preset
  × rate factor); the rate factor is sqrt(maxDrawHz / 60) above 60 draws/s (√2 at
  `VITE_FAGENT_MAX_DRAW_HZ=120`, since draw cost ∝ 1/N²) and 1 otherwise, `display` included.
- `localStorage["fagent.viewer.lod"]` keeps the preset *name*, not px, so the default follows
  the screen when the window moves to another monitor; one setting per browser, not per project.
  Every access is in try/catch; an unreadable, blocked or unknown value reads as `balanced`.
- N is recomputed on a preset change, on a `devicePixelRatio` change (`matchMedia`
  `(resolution: <dpr>dppx)`, re-armed after each change) and on window resize
  (`web/src/engine/useEngineLod.ts`); an unchanged N is not resent.
- `?lodPx=<n>` (device px, 0–4096; 0 = off) pins N for tests and benchmarks and beats every other
  source; the select is disabled while it is set and shows the pinned value ("Pinned: 32 px",
  "Pinned: off" for 0). The trigger is named and titled "Level of detail: <value>".
- Diagnostics: `fagentEngine.lodPx()` (last N sent), `fagentEngine.status().lod`
  (`{collapseBelowPx}`), and `lastRender.visited` / `collapsed` / `layers` (`RenderStats` in
  `protocol.ts`).

**Draw cap.** Camera redraws are capped so each draw keeps a ~16 ms budget on a high-refresh
display (`DrawCap` in `web/src/engine/drawPacing.ts`, used by `tick` in `workerRuntime.ts`);
layout redraws are an urgent exception (below). The cap is a fixed-timestep accumulator, as in a
game loop (the user's rule, 2026-11-30): the worker still runs every animation frame and draws
only inside it, each frame adds its elapsed time (from the frames' timestamps) to the
accumulator, and a pending camera is drawn when the accumulator reaches the budget
(1000 / maxDrawHz) less a tolerance of a quarter of the measured frame interval (at most a
quarter of the budget); the draw then takes one budget out and the remainder carries over. The
average rate is therefore min(display, maxDrawHz), and the gap alternates between the two
nearest whole numbers of frames. The tolerance absorbs timestamp jitter (with ±0.5 ms per
timestamp, two 120 Hz frames can add up to 1 ms less than 1/60 s, which would otherwise skip to
a third frame); it only shifts which frame draws, never the average, since a draw always takes
a whole budget out. Simulated rates (3 s of a continuous pan; exact and ±0.5 ms jittered
timestamps give the same rates and gap ranges):

| Display | Cap 60: draws/s | Frames per draw | Cap 120: draws/s | Frames per draw |
| --- | --- | --- | --- | --- |
| 60 Hz | 60 | 1 | 60 | 1 |
| 90 Hz | 60 | 2, 1, 2, 1 … | 90 | 1 |
| 100 Hz | 60 | 2, 2, 1 … | 100 | 1 |
| 120 Hz | 60 | 2 | 120 | 1 |
| 144 Hz | 60 | 3, 2, 2, 3, 2 … (avg 2.4) | 120 | 2, 1, 1, 1, 1 … (avg 1.2) |
| 165 Hz | 60 | 3, 3, 3, 2 … (avg 2.75) | 120 | 2, 1, 1, 2, 1, 1, 2, 1 … (avg 1.375) |

So the rate is a flat 60/s on average, but where the display rate is not a multiple of the cap
the intervals are uneven (at 144 Hz 20.8 and 13.9 ms, at 90 Hz 22.2 and 11.1 ms).

- Credit does not build up into a burst: when a draw was already allowed and not taken (nothing
  pending), after idle, or after a late frame (longer than 1.5 measured frame intervals: a slow
  draw, GC), the accumulator is capped at one budget, so the schedule restarts from the next
  draw instead of catching up. It stays within [−budget, budget].
- The frame interval is the shortest of the last 16 gaps between consecutive worker animation
  frames (2–100 ms; 60 Hz until frames were seen); it sets the late-frame limit and is reported
  in `status().pacing.frameMs`.
- The first draw after idle is immediate; a held redraw stays pending and is drawn at a later
  frame, so the last camera of a gesture is always drawn (at most one draw gap later).
- While a sync computes frames the worker gets no animation frames. A camera the cap holds back
  at a yield between two frame computations is not left for the next yield (after the next
  frame's computation, which can take seconds): the yield waits on a timer until the
  accumulator would reach the threshold (`DrawCap.wait`, at most one budget; same accounting)
  and draws it before the next frame computes.
- Urgent draws are not capped: a layout message (drawn at once, so a page switch replaces the
  old page before a following sync computes), the last draw of a sync (`render(true)` before
  `synced`), the first draw on a new surface (`drawAttached`) and paced load progress
  (`FramePacer`). Each counts as a draw by restarting the budget (`DrawCap.restart`: the
  accumulator goes to 0), so the next camera waits one budget from it and the cap is not
  exceeded right after. Taking a whole budget out instead would hold a camera up to two budgets
  after a burst of urgent draws (a layout, then a load's first frame).
- `VITE_FAGENT_MAX_DRAW_HZ` (build time, `web/src/vite-env.d.ts`): `60` (default), `120`, or
  `display` (no cap, every animation frame). `?maxDrawHz=<n|display>` overrides it for one page
  load (any number 1–1000; anything else falls back to the build option, then 60). The page
  sends the value with each `attach` message (`maxDrawHz`, omitted when 60);
  `fagentEngine.status().pacing` reports `{maxDrawHz, frameMs}` (0 = no cap).
- No 120 Hz or 144 Hz display was available: the 120 Hz+ behaviour is covered by unit tests
  only (`web/tests/draw-cap.test.ts` simulates 60, 90, 100, 120, 144 and 165 Hz frames with and
  without jitter: average rates within 1%, gaps, late frames, idle, urgent draws; and
  `engine-runtime-pacing.test.ts` runs the worker at 120 Hz: the cap, urgent draws within 8 ms
  of a camera draw, and a held camera during a load).

### Measurements — 2026-11-17

Apple M3 Pro, Chromium 156 (full build, new headless, real GPU), production build.

- **Module:** `.wasm` 6.00 MB raw / 1.83 MB gzip / **1.25 MB brotli**; glue JS 104 KB / 15 KB
  brotli. In this mode it replaces scene-wasm (3.77 MB / 0.70 MB brotli), so the extra transfer is
  ~0.55 MB brotli (vello_gpu + wgpu WebGPU/WebGL + vello_cpu).
- **Board** (`web/tests/engine-board.mjs`: 12 frames, 4 945 nodes, 1440×900 at DPR 2, WebGPU),
  worker-side encode + submit per full redraw: Fit (device scale 0.15, text and shadows at LOD)
  **11.8–12.0 + 2.3 ms**, draws while panning at Fit p50/p95 **13.3/13.8 ms**, while zooming
  11–12 ms; ~100% (2 frames in view, 623–3 026 glyphs) encode + submit 1.6 + 0.6 to 5.5 + 1.1 ms,
  pan p50/p95 2.1/2.8 to 5.6/6.4 ms. Glyph atlas (`?glyphAtlas=1`) changes nothing at Fit (text is
  at LOD) and cuts the text-heavy 100% view to 3.1 + 1.8 ms (pan 3.3/4.0 ms). Module fetch +
  instantiate 23–28 ms (warm cache), WebGPU init 44 ms (136 ms on the first launch). Time to
  "Scene rN" for the whole board: 1.8–1.9 s (Canvas2D 2.8–3.6 s on the same run).
- **Main thread:** no long task over 50 ms while panning or zooming, and none while loading with
  the Layers panel closed. With Layers open, one ~90 ms task remained on load for both renderers
  (Canvas2D 91–96 ms): React commit and style recalculation of 4 945 layer rows (CPU profile), not
  the canvas path. The Layers list has since been virtualized ([Layers panel](#layers-panel)),
  which mounts only the rows in view; this task has not been re-measured.
- **Pixels:** the engine module on `OffscreenCanvas` reproduces the Task 29 captures on all 77
  parity cases (`node spikes/vello-gpu/parity.mjs --gpu --engine`): same verdicts (WebGPU/WebGL2
  40 pass / 29 fail / 8 text review, vello_cpu 39/30/8), max channel difference from Task 29 = 1
  on WebGPU/WebGL2. In the viewer, `engine-smoke` differs from Canvas2D in 0.58% of pixels of the
  fixture screenshot (text antialiasing).

### Measurements — 2026-11-26 (large-board cold load)

Apple M3 Pro (quiet: load average 2.3–2.9 on 11 cores), Google Chrome 158 (new headless, real
GPU, WebGPU), production build, 1440×900 at DPR 2, Layers closed. Fixture
(`web/tests/engine-load-fixture.mjs`): 225 screens over 10 pages + 4 component masters = 229 root
frames, 6,782 authored nodes, 3,602 instances, 5 fonts, root frames `height: "hug"`. Base is
`77e2430` (viewer and engine wasm both built from it); new adds paced draws, `MessageChannel`
yields and the shape plan cache. Interleaved: five rounds of one cold run per build (base, new,
base, …), each run a new browser context; the same release server for both. p50 (min–max), ms
from navigation:

| | base All pages | new All pages | base `pg-1` (23 frames) | new `pg-1` |
| --- | --- | --- | --- | --- |
| Worker created | 362 (360–365) | 359 (355–362) | 361 (355–369) | 363 (361–366) |
| `sync` sent | 416 (414–418) | 410 (408–415) | 393 (383–399) | 394 (389–396) |
| `backend` (WebGPU attached) | 946 (943–961) | 944 (938–945) | 837 (823–844) | 836 (827–847) |
| First frame committed | 983 (979–996) | 980 (975–983) | 969 (959–978) | 967 (958–976) |
| First `drawn` with it | 984 (980–997) | 980 (976–983) | 976 (966–985) | 967 (958–976) |
| **`synced`** | **8,595 (8,534–8,777)** | **2,824 (2,812–2,829)** | **1,739 (1,721–1,754)** | **1,199 (1,192–1,210)** |
| Last `drawn` | 8,610 (8,550–8,793) | 2,844 (2,832–2,849) | 1,755 (1,736–1,770) | 1,217 (1,210–1,228) |
| Draws while loading | 413 (408–419) | 33 (32–34) | 39 (37–39) | 7 |
| Worker `render` total | 4,805 | 393 | 528 | 110 |
| Worker `compute` total | 2,526 | 1,305 | 293 | 165 |
| Worker `frame_keys` | 466 | 466 | 362 | 365 |
| Worker `required_fonts` | 99 | 80 | 12 | 11 |
| Worker `set_layout` (calls) | 31 (227) | 4 (20) | 1 (24) | <1 |
| Main-thread long tasks | none | none | none | none |

- `synced` on All pages drops by 5.8 s (−67%), on one page by 0.54 s (−31%); every run of the
  new build is faster than every run of the base. `load_font` (11 ms) and `load_snapshot`
  (10 ms) are unchanged; the remaining cost is `compute` (1.3 s: shaping, allocation, JSON,
  sha256 digests) and `frame_keys` (0.47 s, whole-snapshot resolve; Task 35).
- Progressive display: the new build draws every ~56 ms on average while loading ((`synced` −
  first frame) / draws). The 250 ms bound caps the pacing gap, not the interval between two
  draws: pacing is checked between frame computations, so one computation longer than the gap
  delays the next draw by its own length. The harness then timed
  "commit → drawn" from the page's `frame` message, which is ~0 on the new build because that
  message is posted just before the `drawn` that shows it (base: p95 18 ms, one draw per frame);
  since 2026-11-27 it measures from the worker's commit (below).
- Zooming while loading (`--interact`, 3 runs each, 6 cameras per run): every camera is drawn
  before the next frame; camera → `drawn` p50 14–20 ms, max 25–33 ms (base 11–18 / 19–22 ms);
  `synced` 2.86–2.89 s (base 8.51–8.69 s).
- GPU waits now poll on a timer (`pollTask`). With the `MessageChannel` yield there, the attach
  spun ~5.7k probe polls in ~0.5 s of worker time; the timer costs ~20 ms on `synced` (All pages
  2,806 → 2,824 ms in two interleaved series) and leaves the core idle during the attach.
- Board (`test:engine-board --strict`, 12 frames, base then new back to back): Vello pan at Fit
  draw p95 14.5/15.7 → 14.3/14.9 ms (Layers open/closed), pan at 100% 8.9/8.5 → 8.5/8.4 ms, zoom
  17.5/16.8 → 18.1/18.8 ms (24 draws, noisy), cold load 828–838 → 827–835 ms, no long task.

Rerun (the base dist must carry the base engine wasm: build it in a worktree of the base commit
with `npm run build:engine-wasm`, then `vite build --outDir <base-dist>` there):

```bash
export REPAINT_SERVER_BIN=target/release/fagent-server
node web/tests/engine-load.mjs --channel chrome --runs 1 --scopes all,pg-1 --dist <base-dist> --label base-1
node web/tests/engine-load.mjs --channel chrome --runs 1 --scopes all,pg-1 --dist <new-dist> --label new-1
node web/tests/engine-load.mjs --channel chrome --runs 3 --scopes all --interact --dist <new-dist> --label interact-new
```

Repeat the first two lines alternately for each round; summaries land in
`artifacts/engine-load/summary-<label>.json` (ignored).

### Measurements — 2026-11-27 (review follow-up, plan cache isolated)

Apple M5 (10 cores, desktop apps running: load average 3.8–6.3), Google Chrome 158 (new headless,
WebGPU), production builds, the 2026-11-26 fixture and method; another machine than 2026-11-26,
so compare ratios, not absolute times. Three builds, five interleaved rounds with the order
rotated: **base** `77e2430`; **no cache**, this branch's viewer with the base engine wasm (byte
identical to base's: the plan cache is the only Rust change); **new**, this branch with the
review fixes. Commit → `drawn` now runs from the worker's `commit` to the page receiving the
first image drawn after it. p50 (min–max), ms from navigation:

| | base All pages | no cache All pages | new All pages | base `pg-1` | no cache `pg-1` | new `pg-1` |
| --- | --- | --- | --- | --- | --- | --- |
| Worker created | 349 (348–365) | 351 (344–352) | 350 (349–363) | 348 (346–355) | 352 (346–354) | 356 (345–377) |
| `/snapshot` request | 349 (347–364) | 351 (344–351) | 350 (348–362) | 347 (346–354) | 351 (345–353) | 355 (344–376) |
| `backend` attached | 840 (821–909) | 836 (820–855) | 861 (827–865) | 734 (727–799) | 745 (728–780) | 736 (722–852) |
| First frame message | 868 (848–941) | 864 (848–887) | 889 (855–893) | 837 (828–904) | 853 (836–897) | 839 (822–959) |
| **`synced`** | **7,222 (7,045–7,550)** | **3,301 (3,274–3,540)** | **2,345 (2,309–2,398)** | **1,440 (1,411–1,521)** | **1,104 (1,089–1,162)** | **1,043 (1,019–1,154)** |
| Last `drawn` | 7,235 (7,057–7,562) | 3,313 (3,290–3,555) | 2,360 (2,323–2,415) | 1,452 (1,422–1,540) | 1,118 (1,103–1,176) | 1,056 (1,032–1,168) |
| Draws while loading | 424 (413–426) | 41 (39–43) | 28 (26–29) | 38 (37–40) | 6 | 7 (6–7) |
| Commit → `drawn` p95 | 14 (14–15) | 107 (106–110) | 102 (101–109) | 13 (12–19) | 96 (93–101) | 108 (102–109) |
| Commit → `drawn` max | 16 (15–18) | 125 (124–137) | 131 (122–137) | 13 (13–20) | 104 (99–113) | 114 (108–115) |
| Worker `render` total | 4,067 | 387 | 286 | 412 | 65 | 88 |
| Worker `compute` total | 2,066 (1,976–2,138) | 1,937 (1,924–2,085) | 1,066 (1,047–1,093) | 236 (230–252) | 230 (225–242) | 137 (134–145) |
| Worker `frame_keys` | 384 | 382 | 388 | 278 | 281 | 278 |
| Worker `required_fonts` | 89 | 69 | 70 | 11 | 9 | 10 |
| Main-thread long tasks | none | none | none | none | none | none |

- Whole patch: All pages `synced` −4.88 s (−68%), `pg-1` −0.40 s (−28%); every new run is faster
  than every base run.
- The plan cache alone (no cache → new, same viewer): `compute` 1,937 → 1,066 ms (−45%) on All
  pages and 230 → 137 ms (−40%) on `pg-1`, `synced` −0.96 s. The viewer changes alone (base → no
  cache) leave `compute` within run spread (−6%, ranges overlap) and cut `render` 4,067 → 387 ms.
- Commit → `drawn` on the new build: p95 101–110 ms, max 122–137 ms (Task 36 AC: p95 ≤ 250 ms).
  The base draws after every frame, hence 14/16 ms at 424 draws.
- The `/snapshot` request starts with the Worker (~350 ms) in every build: Task 36 item 3 is open.
- Zooming while loading (`--interact`, 3 interleaved rounds, then 5 more runs of new): camera →
  `drawn` max 18–34 ms (base 24–26 ms), `synced` 2.42 s (base 7.37 s). The new `cameraOrder`
  check found a frame computed between a camera and its draw in 1 of 3 base runs and in 4 of 4
  runs of the branch before the loader fix, always `load_font:font_lato compute:nav`: the camera
  arrived while the loader awaited a font. The loader now yields after fetching fonts; 0 of 8 runs
  since.
- `test:engine-board --strict` passes on this machine (Vello long tasks none).

Rerun (dists built as in the 2026-11-26 rerun; the no-cache dist from a worktree of this branch
with `crates/text/src` checked out from the base commit and `plans.rs` removed):

```bash
export REPAINT_SERVER_BIN=target/release/fagent-server
node web/tests/engine-load.mjs --channel chrome --runs 1 --scopes all,pg-1 --dist <dist> --label <build>-<round>
node web/tests/engine-load.mjs --channel chrome --runs 1 --scopes all --interact --dist <dist> --label interact-<build>-<round>
```

Builds sharing one cargo target dir across worktrees can reuse a stale engine (cargo compares
source mtimes, and paths are workspace-relative): touch the crate sources after switching trees
and check the engine wasm hash in each dist.

### Measurements — 2026-11-27 (engine scene cache, Task 42)

Apple M5 (10 cores, desktop apps running: load average 1.9–2.7 during the series), Google Chrome
158.0.8127.37 (new headless, WebGPU), production builds, 1440×900 at DPR 2, Layers closed. The
2026-11-26 fixture now paints its white fills with one color token (`paper`, same value, so the
same pixels) for `--edit-shared`. **base** is `66d82f4` (`perf/viewer-large-project`, engine wasm
`16c9ef85d470`), **new** this branch (`e018392ca174`). Cold: five interleaved rounds of one run per
build, each in a new browser context (empty profile, so the new build also creates its database
and writes every record after `synced`). Warm: one persistent profile per series, a cold fill,
then five reloads. Before the cache, a warm series of this fixture equalled cold (All pages warm
`synced` p50 2,217 ms against a 2,233 ms fill; `pg-1` 1,040 against 1,132). p50 (min–max), ms
from navigation:

| | base cold All | new cold All | **new warm All** | base cold `pg-1` | new cold `pg-1` | **new warm `pg-1`** |
| --- | --- | --- | --- | --- | --- | --- |
| Worker created | 347 (346–349) | 346 (343–348) | 337 (333–338) | 349 (346–349) | 351 (346–353) | 344 (340–346) |
| `backend` attached | 813 (803–820) | 817 (808–823) | 436 (431–438) | 736 (731–737) | 721 (713–751) | 435 (431–440) |
| First commit (worker) | 843 (828–847) | 844 (833–850) | 456 (450–457) | 829 (824–831) | 815 (806–846) | 478 (474–481) |
| **`synced`** | **2,203 (2,184–2,294)** | **2,212 (2,189–2,235)** | **560 (555–561)** | **1,026 (1,015–1,031)** | **995 (985–1,035)** | **520 (516–524)** |
| **`synced` − `backend`** | 1,388 (1,381–1,481) | 1,395 (1,380–1,411) | **123 (123–124)** | 292 (284–294) | 270 (268–285) | **84 (83–86)** |
| Last `drawn` | 2,220 (2,200–2,309) | 2,228 (2,205–2,251) | 588 (584–589) | 1,040 (1,028–1,045) | 1,011 (999–1,049) | 535 (531–539) |
| Draws while loading | 25 (24–27) | 25 (24–26) | **2** | 7 | 6 (6–7) | 2 |
| `frame_keys` / `compute` / `import_record` calls | 1 / 229 / 0 | 1 / 229 / 0 | **0 / 0 / 229** | 1 / 23 / 0 | 1 / 23 / 0 | 0 / 0 / 23 |
| Cache hits, MB read, IndexedDB read ms | – | 0, 0, 2 | 229, 14.0, 10 (10–11) | – | 0, 0, 3 (1–10) | 23, 1.4, 7 (1–8) |
| Worker `frame_keys` | 367 | 369 | 0 | 286 | 287 | 0 |
| Worker `compute` total | 1,019 | 1,017 | 0 | 132 | 131 | 0 |
| Worker `import_record` total | 0 | 0 | 51 (49–51) | 0 | 0 | 16 |
| Worker `render` total | 239 | 240 | 76 | 86 | 72 | 50 |
| Font window (requests) | 84 (4) | 86 (4) | 0 (0) | 61 (4) | 62 (4) | 0 (0) |
| Main-thread long tasks | none | none | none | none | none | none |

| | warm `--edit 1` (All) | warm `--edit-shared` (All) | base cold 4× | new cold 4× | **new warm 4×** |
| --- | --- | --- | --- | --- | --- |
| `backend` attached | 799 (792–810) | 793 (778–795) | 458 (439–2,187) | 461 (429–2,185) | 474 (455–489) |
| First commit (worker) | 809 (800–819) | 810 (796–813) | 2,284 (2,223–2,339) | 2,303 (2,225–2,359) | 494 (476–509) |
| **`synced`** | **938 (918–940)** | **2,153 (2,136–2,159)** | **8,564 (8,360–8,684)** | **8,601 (8,448–8,950)** | **870 (861–887)** |
| **`synced` − `backend`** | 136 (126–139) | 1,360 (1,341–1,381) | 8,084 (6,173–8,181) | 8,159 (6,265–8,500) | **396 (395–406)** |
| Last `drawn` | 957 (937–958) | 2,169 (2,151–2,175) | 8,608 (8,404–8,729) | 8,646 (8,492–8,995) | 920 (909–936) |
| Draws while loading | 4 | 25 (24–26) | 79 (74–80) | 79 (78–82) | 5 |
| `frame_keys` / `compute` / `import_record` calls | **1 / 1 / 228** | **1 / 229 / 0** | 1 / 904 / 0 | 1 / 904 / 0 | **0 / 0 / 904** |
| Cache hits, MB read, IndexedDB read ms | 228, 14.0, 11 | 0, 0, 8 | – | 0, 0, 6 (5–6) | 904, 56.2, 39 (39–48) |
| Worker `frame_keys` | 364 | 363 | 1,680 | 1,693 | 0 |
| Worker `compute` total | 15 | 1,018 | 3,956 | 3,965 | 0 |
| Worker `import_record` total | 50 | 0 | 0 | 0 | 162 (160–165) |
| Worker `render` total | 59 | 249 | 1,939 | 1,950 | 254 |
| Font window | 0 | 0 | 147 | 147 | 0 |
| Main-thread long tasks | none | none | 59 (0–63) ms | 60 (0–63) ms | none |

- Warm All pages: `synced` −1,652 ms (−75%) against cold in the same session, `synced` −
  `backend` 123 ms (AC ≤ 300 ms), 2 draws (the attach draw and the last one; AC ≤ 3), every frame
  imported. `backend` attaches ~380 ms earlier because `frame_keys` (367 ms of synchronous worker
  time) no longer runs during the attach; 229 imports take 51 ms (0.22 ms each). Before the font
  cache (item 5) the same series gave `synced` 631 ms and `synced` − `backend` 195 ms with an 86 ms
  font window.
- Cold: within run spread on both scopes (All +9 ms at p50, ranges overlap; `pg-1` −31 ms). The
  new build writes after `synced`: 229 records (14.0 MB) cost 42 ms of export work spread over
  worker yields, 23 records 7 ms.
- Partial (`--edit 1`, the page away while one screen is retitled through MCP): exactly one
  `frame_keys` (the ETag changed), one `compute`, 228 imports and one record written, in every
  run; `synced` 938 ms, `synced` − `backend` 136 ms, 4 draws. `frame_keys` still blocks the attach
  (Task 35 would shrink it).
- Shared edit (`--edit-shared`, a new value of the token every root frame paints with before
  each reload): every frame recomputes and is written again in every run (1 / 229 / 0);
  `synced` 2,153 ms against 2,212 ms cold (−3%, AC within 10%): fonts come from the font cache.
- 4× (`--frames 900 --pages 40`: 904 root frames, 27,057 nodes, 41 pages): warm `synced` 870 ms
  against 8,601 ms cold (−90%), `synced` − `backend` 396 ms (AC ≤ 1 s), 5 draws; 904 imports take
  162 ms and the read 39 ms for 56.2 MB. Cold over six runs per build (three interleaved, three
  sequential): +37 ms at p50 (+0.4%), ranges overlap. The fill wrote 904 records (56.2 MB) after
  `synced` with 167 ms of export work. `backend` lands at ~0.45 s or ~2.2 s in both builds: the
  1.7 s `frame_keys` blocks the attach when it starts first.

Rerun (the base dist as in the 2026-11-26 rerun):

```bash
export REPAINT_SERVER_BIN=target/release/fagent-server
node web/tests/engine-load.mjs --channel chrome --runs 1 --scopes all,pg-1 --dist <dist> --label cold-<build>-<round>
node web/tests/engine-load.mjs --channel chrome --scopes all,pg-1 --runs 5 --warm --label warm
node web/tests/engine-load.mjs --channel chrome --scopes all --runs 5 --warm --frames 900 --pages 40 --label warm-4x
node web/tests/engine-load.mjs --channel chrome --scopes all --runs 5 --warm --edit 1 --label warm-edit
node web/tests/engine-load.mjs --channel chrome --scopes all --runs 5 --warm --edit-shared --label warm-shared
node web/tests/engine-load.mjs --channel chrome --runs 1 --scopes all --frames 900 --pages 40 --dist <dist> --label cold4x-<build>-<round>
```

Summaries land in `artifacts/engine-load/summary-<label>.json` (ignored); each warm summary keeps
its fill run (`results.<scope>.fill`) and per-run traces of the load window.

### Measurements — 2026-11-30 (Task 36 items 3 and 4)

Apple M3 Pro, Chromium 156.0.8078.4 (Playwright, full Chromium with GPU), debug `fagent-server`,
the synthetic fixture of `engine-load-fixture.mjs` (6,782 nodes, 3,602 instances, 229 root frames,
11 pages, 5 fonts). The approved test instance was not available on this machine, so the AC
numbers for it were not re-measured. Base is `main` before the change; each dist was built once
and the builds ran one after the other on a quiet machine. p50 of 5 cold runs [min–max], ms from
navigation; `accessOpen` is the `responseEnd` of `/api/v1/viewer/auth`.

| Mark | All, base | All, after | pg-0, base | pg-0, after | All +50 ms, base | All +50 ms, after |
| --- | --- | --- | --- | --- | --- | --- |
| `accessOpen` → `/snapshot` request | 315 | 45 | 315 | 48 | 314 | 46 |
| `/snapshot` request | 355 | 87 | 353 | 88 | 356 | 88 |
| `sync` sent | 382 | 115 | 372 | 109 | 383 | 116 |
| `backend` | 937 | 693 | 821 | 568 | 959 | 691 |
| First frame committed | 1,042 | 811 | 1,316 | 817 | 1,121 | 854 |
| First frame drawn | 1,043 | 812 | 1,324 | 826 | 1,123 | 856 |
| `synced` | 3,273 [3,260–3,428] | 2,824 [2,721–2,873] | 1,402 | 903 | 3,606 | 2,888 |
| Font window | 490 | 240 | 455 | 219 | 755 | 341 |
| Worker `render` total / count | 413 / 37 | 424 / 36 | 47 / 5 | 48 / 5 | 401 / 35 | 426 / 36 |
| Commit → `drawn` p95 / max | 122 / 141 | 124 / 157 | 54 / 54 | 54 / 54 | 124 / 150 | 123 / 143 |
| Long tasks | 0 | 0 | 0 | 0 | 0 | 0 |

- Item 3 moves the `/snapshot` request ~270 ms earlier on every page; the gain reaches the first
  frame. Item 4 halves the font window (−55% with `--latency 50`, a 50 ms delay on fonts and
  assets) because a frame's fonts and the next frames' fonts are fetched together and the first
  fetches overlap the backend attach.
- Draw count, draw time and commit → `drawn` latency are unchanged. All pages `synced` (2.8 s) is
  bounded by frame computation (`compute` ~1.35 s, `frame_keys` ~0.5 s for 229 frames), which this
  task does not touch (Tasks 35 and 37).
- `test:engine-board --strict`: pan Fit/100% p95 within +2% of base in every case (measured one
  commit before the shared request slots, which change no draw code).

Rerun (from the repository root; `<dist>` is a `vite build` of `web/` at the measured commit):

```bash
node web/tests/engine-load.mjs --scopes all,pg-0 --runs 5 --dist <dist> --label <build>
node web/tests/engine-load.mjs --scopes all --runs 5 --latency 50 --dist <dist> --label <build>-lat50
```

### Measurements — 2026-11-30 (prepared paint cache, Task 37)

`Prepared` (`crates/paint-vello/src/prepared.rs`) now holds, per node, the parsed fill, stroke,
shadow and gradient stop colors (before alpha) and a scene-space path built on first use
(`OnceLock`, so `Prepared` stays `Send + Sync`); `color::parse` no longer allocates. Values that
depend on group alpha, device scale (side seams, dashes), shadow technique, greeking or text runs
are still computed per draw. The engine builds `Prepared` once per committed scene
(`crates/engine-wasm/src/frame.rs`), so pans and zooms reuse it; the export lane builds one per
render and draws it once, so it only gains the non-allocating parse.

Native bench (`crates/engine-wasm/examples/paint_bench`): a synthetic board of 57 frames and
7,250 scene nodes (masters, instances with overrides, gradients, dashed and per-side strokes,
drop and inset shadows, group opacity, clips, decorated text, an image; four fonts), driven through
the worker's own path (`Model::load_snapshot` → `compute` → `commit` → `draw` into `vello_cpu`).
Apple M3 Pro, release build; **base** `f878cc3` (bench only), **new** `26a5f23`; three
interleaved rounds of 7 runs per build, median of the round p50s, ms:

| | base | new | change |
| --- | --- | --- | --- |
| Resolve snapshot | 79.8 | 79.6 | 0 |
| `compute`, all 57 frames (cold plan cache) | 260.9 | 259.5 | 0 |
| **`draw`, Fit all** (2880×1800, greeking and analytic shadows on) | **7.38** | **6.44** | **−13%** |
| `draw`, 100% at DPR 2 (frame 1, 61 nodes, glyph-bound) | 1.08 | 1.09 | 0 |
| `vello_cpu` flush + render, Fit all | 28.8 | 28.8 | 0 |
| Export-like pass, 57 frames: `draw` / total with render | 129.8 / 1,045 | 129.0 / 1,042 | −1% / 0 |
| `Prepared` heap after the first draw | 502,288 B (69 B/node) | 3,073,448 B (424 B/node) | +2.6 MB |

The SHA-256 of every rendered image (Fit all, 100% DPR 2, all 57 export frames) is identical
between base and new, and `node spikes/vello-gpu/parity.mjs --gpu` (77 cases; its cpu column is the server's `vello` export, plus WebGPU and WebGL2) gives the same report and the same SHA-256 for all 308 captured PNGs on `ce4dd2e` and this branch. Memory grows mostly through the cached paths (a rounded rect is ten
`PathEl`s, ~560 B); about 0.4 MB of the growth is fixed per-node data. Compute is unchanged
because this item only touches paint; the plan cache (item 2) is measured in
"Measurements — 2026-11-27 (review follow-up, plan cache isolated)".

In the browser (same M3 Pro, load average 2.6–4.1, Google Chrome 158.0.8127.89 new headless,
WebGPU every run, 1440×900 at DPR 2, Layers closed; the 2026-11-26 synthetic fixture; base
`f878cc3`, new `93c7504` (the later lookup fixes, `86995ba`, measured the same in three more rounds), each built in its own worktree and `target/`; five interleaved rounds,
`engine-board` one run per round, `engine-load` three runs per round), p50 (min–max), ms:

| | base | new | change |
| --- | --- | --- | --- |
| **Pan at Fit, draw p50** | **14.6 (14.6–15.0)** | **14.0 (13.9–14.1)** | **−4%** |
| Pan at Fit, draw p95 | 15.2 (15.1–15.6) | 14.6 (14.4–14.8) | −4% |
| Fit encode (one render) | 16.1 (15.6–16.9) | 15.7 (15.6–15.8) | −2% |
| Pan at 100%, draw p50 / p95 | 7.2 / 8.8 | 6.9 / 8.2 | −4% / −7% |
| All pages load: Worker `render` total | 427 (384–436) | 390 (333–397) | −9% |
| All pages load: ms per `render` call | 11.9 (11.5–12.1) | 10.8 (10.4–11.0) | −9% |
| All pages load: `compute` total / `synced` | 1,330 / 2,901 | 1,322 / 2,850 | within spread |

Every new pan run at Fit beats every base run. The task's target (pan at Fit p50 −10%) is not
reached in the browser: color parsing and path building were ~11% of the 2026-11-17 draw profile
together, so −10% was close to the ceiling for this item, and the rest of the draw is vello
strip/tile/sort and `vello_gpu` scheduling (~43%), allocation and the layer atlas, which this item
does not touch. The share of `color::parse` in a new draw profile was not traced. The ~7k-node
test instance was not measured.

```bash
cargo run --release -p fagent-engine-wasm --example paint_bench -- --runs 7
export REPAINT_SERVER_BIN=target/release/fagent-server FAGENT_TEST_CHANNEL=chrome
node web/tests/engine-board.mjs --renderers vello --layers closed
node web/tests/engine-load.mjs --channel chrome --runs 3 --scopes all --dist <dist> --label t37-<build>-<round>
```

Engine wasm build flags (Task 37 item 4): `scripts/build-engine-wasm.sh` now builds with fat LTO and
one codegen unit instead of thin LTO and 16 units (O3 and `panic=abort` unchanged; `scene-wasm`
and the root profile unchanged). Same source (`2a3833d`), each variant built from an empty target,
same machine and harness as above, six interleaved rounds (`engine-load` 18 runs, `engine-board`
6 runs per variant; a `cargo test` ran throughout, adding noise to both), p50 (min–max):

| | thin LTO, CGU 16 | **fat LTO, CGU 1** |
| --- | --- | --- |
| `.wasm` raw / brotli (q11), bytes | 6,409,745 / 1,309,321 | **5,605,541 / 1,272,858** (−12.5% / −2.8%) |
| Clean engine wasm build / rebuild after an engine-wasm edit | 48.5 s / 3.5 s | 50.5 s / 7.9 s |
| All pages load: `compute` total | 1,389 (1,345–1,442) | **1,340 (1,315–1,427)** |
| All pages load: `synced` | 2,949 (2,849–3,050) | **2,875 (2,759–3,012)** |
| All pages load: ms per `render` call | 11.1 (10.5–11.6) | 10.9 (10.3–11.4) |
| Pan at Fit, draw p50 / p95 | 14.3 / 15.2 | 14.3 / 15.2 |

The fat build was faster on `compute` and `synced` in all six rounds (about −3.5% and −2.5%);
draw is unchanged. Not tried: `wasm-opt` (binaryen is not in the toolchain), another allocator,
`FxHash`.

### Measurements — 2026-11-30 (Fit draw split, Task 52 phase 0)

Where a Fit draw's encode time goes, before any level-of-detail change (`main` at `96367eb`).
`paint_bench --split` (`crates/engine-wasm/examples/paint_bench/split.rs`) builds the
`--frames 400` board (405 frames, 56,069 scene nodes) and runs the engine's `draw` at Fit
(2880×1800, device scale 0.0131, greeking and analytic shadows on) through four painters,
interleaved per run, each with its own context: a counting null painter (**walk**: tree walk,
culling, cache lookups, per-draw geometry; Vello does nothing), `vello_cpu` with every layer
dropped, `vello_cpu` with only clip layers dropped, and the full `vello_cpu` draw. **Strips** =
no-clip − walk (flattening, strip generation and coarse binning of every fill), **clip layers**
= full − no-clip (the clip paths' own strips plus layer bookkeeping). Fine rasterization
(`flush` + `render`) is not part of encode. The full variant's image has the same SHA-256 as
the normal bench's `fit_all`. Apple M5, release build, load average 4–7 (other work running),
four rounds of 41 runs; p50 (p95) of the median round, range of round p50s, ms:

| Part | p50 (p95) | Round p50s | Share |
| --- | --- | --- | ---: |
| Walk (null painter) | 4.64 (5.04) | 4.14–5.03 | 25% |
| Strips (fills) | 8.67 | 7.63–9.46 | 47% |
| Clip layers | 5.31 | 4.62–5.81 | 26–29% |
| Opacity layers | ~0 | −0.06–0.06 | 0% |
| **Full encode** | **18.61 (19.91)** | 16.39–20.30 | 100% |

Per draw the encoder asks for 23,634 paths (600,805 path elements), 43,654 rects (mostly
greeked bars), 6,012 blurred rects (analytic shadows), 27,232 clip layers and 401 opacity
layers. `DrawStats.layers` reports 21,224, so 6,409 clip layers (the clip `draw_image` always
pushes) are not counted today.

In the browser (Google Chrome 158 new headless, WebGPU, 1440×900 at DPR 2, Layers closed; one
page of 400 screens from the `engine-load` fixture on a temporary backend; a 150-step pan of
±15 CSS px at the initial view, device scale 0.04, 260 of 400 frames in view: ~32.6k nodes,
~12.6k layers, ~23.9k greeked bars per draw; render reports from a wrapped `Engine.render`,
138 draws): encode 24.9 ms p50 / 30.4 p95, submit 9.4 / 11.4, encode + submit 34.4 / 42.0.
No per-part split was taken in the browser: the release module keeps its `name` section, so a
CDP worker CPU profile is possible but was not run in phase 0. `vello_gpu` builds strips with
the same `vello_common` code as `vello_cpu`, so the native shares should carry over to its
encode; submit adds about a quarter on top.

Conclusion: strip generation is the largest part (~47%); with the clip layers' own strips,
Vello-side work is ~3/4 of encode and the walk ~1/4. Collapsing subtrees removes all three
(fewer nodes visited, paths and layers), so phase 1 goes ahead as planned.

```bash
cargo run --release -p fagent-engine-wasm --example paint_bench -- --frames 400 --split --runs 41
```

### Measurements — 2026-11-30 (node LOD, Task 52 phase 1)

Same bench and machine as phase 0 (`--frames 400 --split`, Fit at 2880×1800, device scale
0.0131, far below the ramp, so N applies in full), one round of 41 runs each with load
average 6–8, so absolute times are higher than in phase 0; compare within the table. Encode
only (no fine rasterization), ms:

| Fit, 405 frames | LOD off | N = 20 | N = 32 |
| --- | ---: | ---: | ---: |
| Nodes visited | 56,069 | 2,805 | 405 |
| Drawn in full / stand-ins | 56,069 / 0 | 400 / 2,405 | 0 / 405 |
| Layers / greeked bars | 27,633 / 38,444 | 0 / 0 | 0 / 0 |
| Paths asked | 23,634 | 400 | 0 |
| Walk p50 | 7.51 | 0.07 | 0.02 |
| **Full encode p50 (p95)** | **30.19 (42.42)** | **0.50 (0.78)** | **0.10 (0.23)** |

LOD off keeps the phase 0 image hashes (`paint_bench --frames 400`), and with LOD on the
`dpr2_frame1` (scale 2) and export hashes are unchanged. `layers` with LOD off is higher than
phase 0's 21,224 because image clips and the shadow, dash and stroke-wedge layers are now
counted (26,029 when these times were measured with image clips only; 27,633 after the review
fix that counts the other three: only the count changed, not the work). `Prepared` grows by
8.7% (424 → 461 bytes per node) for the stand-in rects, longest sides, colors and clip flags.

Browser (`npm --prefix web run test:engine-board`, Google Chrome 158 new headless, WebGPU,
1440×900 at DPR 2, Layers closed; the 12-frame / 4,944-node board at Fit, device scale 0.189,
so the ramp halves N; `?lodPx=` pinned; encode/submit from `lastRender` over a 60-step pan,
48–58 distinct draws; load average ~6), ms p50 / p95:

| Fit, 12 frames | `lodPx=0` | `lodPx=20` | `lodPx=32` (default here) |
| --- | ---: | ---: | ---: |
| Visited / stand-ins | 4,944 / 0 | 4,944 / 0 | 4,944 / 960 |
| Layers | 1,572 | 1,560 | 1,560 |
| Encode | 20.5 / 24.9 | 17.2 / 20.1 | 15.1 / 18.1 |
| Submit | 4.4 / 7.2 | 3.5 / 4.8 | 4.0 / 6.4 |

An earlier run of the same harness gave encode 11.1 / 17.6, 11.9 / 14.5 and 11.6 / 13.0 ms, so
on this board the differences are within machine noise. Its subtrees are 10 px or more at Fit
(N/2 = 10 px at `lodPx=20` collapses nothing; at 32 the 960 stand-ins are leaves, so nothing
fewer is visited); only clip elision (12 layers) and the backdrop shadow skip apply. The board
that LOD targets is the 400-frame one above; its browser numbers come with phase 3
(`web/tests/engine-lod.mjs`). The harness now fails under `--strict` unless `lodPx=32` collapses
at Fit and `lodPx=0` does not.

```bash
cargo run --release -p fagent-engine-wasm --example paint_bench -- --frames 400 --split --runs 41 --lod 20
FAGENT_TEST_CHANNEL=chrome npm --prefix web run test:engine-board
```

`paint_bench` LOD flags (`crates/engine-wasm/examples/paint_bench/main.rs`):

- `--lod PX` sets the viewer's node LOD (`set_lod`) on the board views, never on the export
  views; without it LOD is off, as in the viewer default.
- `--own-fill` draws stand-ins in their own fill only, for comparison images.
- `--elide-clips-always` elides clips with LOD off too, on every view, export views included
  (an experiment: the viewer elides clips only while LOD is on).
- `--compare DIR` (phase 2, `compare.rs`) writes LOD comparison images, contact sheets,
  `summary.json` and `summary.md` into DIR; keep DIR outside the repository. Nothing else is
  written to disk.

### Measurements — 2026-11-30 (scale fixtures and child groups, Task 52 phase 3)

**Child groups (A9, `crates/paint-vello/src/groups.rs`).** A parent with more than 64
children gets groups over runs of consecutive children in paint order (at most 64 per group,
then groups of groups until a level has at most 64 entries), built once in `Prepared`. Each
group keeps the bounding box of its painting members' culling extents and the union of
their stand-in rects, with a coverage color: Σ (member stand-in area × premultiplied
stand-in color) over the group rect's area, kept as an unnormalised sum while building so a
group of groups adds its members' sums. That is exact for members side by side (a run in a
list or grid) and clamped to alpha 1 (channels scaled with it) where members overlap.
Compositing each member source-over by its area share instead treats the members as placed
at random and undercounts side-by-side runs, more at each level: on `flat_list_200k` (40 × 24
cells, 16 columns) a run covers 67.4% of its rect and a group of 64 runs 63.2%, which that
model drew at alpha 0.49 and 0.37 and the sum draws at 0.674 and 0.632 (unit test
`touching_members_keep_their_coverage_at_every_group_level`). Node stand-ins composite their
children with the same additive rule (above), so a grouped parent collapses to the color its
groups showed. The walk tests a parent's top-level groups, then opens only those it needs:

- Culling applies with LOD on and off. A group's extent contains every painting member's
  extent (hidden and zero-opacity members are left out, a member with a NaN coordinate makes
  its group always tested), and the culling test is monotone in the extent, so a culled group
  only skips members that would have been culled one by one: the draw calls are unchanged.
  LOD-off pixels stay byte-identical: `paint_bench --scale` renders each flat fixture with
  and without groups (`Prepared::from_nodes` vs `from_nodes_without_lod`) in a 480 × 300
  device at Fit, scale 0.1 and 1 centered and 0.37 at a corner, asserts equal pixels and
  prints `sha256 scale_<fixture>_groups_lod_off`; unit tests compare recorded draw calls and
  `vello_cpu` pixels against the ungrouped walk. (The `--frames 400` board has no parent with
  more than 64 children, so its unchanged hashes do not exercise groups.)
- Collapse applies with LOD on only (coverage stand-ins; the own-fill comparison variant
  collapses members one by one). A group whose stand-in's longest side × decision scale is
  below N is drawn as one `fill_rect` in its run's place. This is the node rule applied to the
  run as a node without paint of its own: the group's rect contains each member's, so a group
  collapses only when every member would have collapsed, paint order is kept at run
  granularity, and the image changes only inside a region already below N (one averaged rect
  instead of the members' rects).
- `visited` (and `EncodeStats::groups`) now counts the groups tested as well as nodes;
  `culled` and `collapsed` count groups at their root like subtrees.

**Fixtures.** `paint_bench --scale` builds four boards in memory, inserted per frame through
`Model::insert_scene` (no compute): `nested_200k` (453 landing-page frames of 442 nodes: a
1440 px clipping frame, 9 sections of 8 cards with strokes, shadows, clips, greeked text and
buttons) and `nested_1m` (2,263 such frames); `flat_list_200k` (one frame, 200k direct 40 × 24
children in 16 columns) and `flat_grid_200k` (the same in 448 columns, a square grid).

**Walk and encode.** 2880×1800 device, Fit and device scale 0.1 centered, `set_lod` pinned
(what `?lodPx=` does); encode = `draw` into `vello_cpu` (strips included, no rasterization),
21 runs. The load average was 20–30 (other jobs on the machine), so times are noisy; counts are
exact. Rerun on the flat and nested 200k fixtures after the group and child color fix
(coverage sums): every count is unchanged (colors do not decide what collapses), and the
flat list at Fit with N = 32 still encodes in 0.03 ms.

| Fixture, view | LOD px | Visited | Stand-ins | Drawn | Layers | Encode p50 (p95) ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| nested 200k, Fit 0.044 | off | 200,226 | 0 | 200,226 | 18,120 | 183.1 (288.0) |
| | 20 | 37,146 | 32,616 | 4,530 | 0 | 21.4 (38.8) |
| | 32 | 37,146 | 32,616 | 4,530 | 0 | 21.8 (31.0) |
| nested 200k, 0.1 | off | 44,782 | 0 | 43,942 | 4,026 | 49.5 (81.3) |
| | 20 | 37,642 | 28,560 | 8,242 | 3,570 | 37.4 (42.5) |
| | 32 | 9,082 | 7,140 | 1,102 | 0 | 4.5 (5.2) |
| nested 1M, Fit 0.021 | off | 1,000,246 | 0 | 1,000,246 | 90,520 | 464.9 (685.6) |
| | 20 | 185,566 | 162,936 | 22,630 | 0 | 50.9 (60.7) |
| | 32 | 22,630 | 20,367 | 2,263 | 0 | 9.6 (11.6) |
| nested 1M, 0.1 | off | 44,814 | 0 | 44,496 | 4,053 | 32.4 (34.6) |
| | 20 | 37,572 | 28,968 | 8,286 | 3,621 | 42.6 (49.9) |
| | 32 | 8,604 | 7,242 | 1,044 | 0 | 4.8 (5.9) |
| flat list 200k, Fit 0.0045 | off | 203,175 | 0 | 200,001 | 1 | 62.8 (87.7) |
| | 20 | 3,175 | 3,125 | 1 | 0 | 0.33 (0.41) |
| | 32 | 50 | 49 | 1 | 0 | 0.03 (0.03) |
| flat list 200k, 0.1 | off | 9,266 | 0 | 9,009 | 1 | 2.9 (3.6) |
| | 20 / 32 | 9,266 | 9,008 | 1 | 0 | 1.1 (1.3–1.5) |
| flat grid 200k, Fit 0.126 | off | 203,175 | 0 | 200,001 | 1 | 85.0 (89.1) |
| | 20 / 32 | 203,175 | 200,000 | 1 | 0 | 21.5–31.4 (34.2) |
| flat grid 200k, 0.1 | off | 203,175 | 0 | 200,001 | 1 | 53.9 (67.0) |
| | 20 / 32 | 203,175 | 200,000 | 1 | 0 | 23.0–23.8 (24.4–25.9) |

"Visited" with LOD off includes the 3,174 groups of the flat frame (all in view at Fit).

**The bound on `visited` (AC 5).** Below the gate every node drawn in full has a stand-in at
least N device px long at the band scale, and `visited` is the roots plus, for each node
drawn in full, the entries its child loop tests: its children, or for a grouped parent the
groups it opens and the members of the opened runs (at most 64 per open group). So `visited`
depends on how many nodes at least N px long are in view and on their child counts, not on
the board's node count:

- At scale 0.1 the viewport bounds it: 37.6k / 9.1k (N = 20 / 32) on the 200k board and
  37.6k / 8.6k on the 1M board.
- At Fit it holds where the frames' children collapse: at N = 32 the 1M board visits fewer
  nodes than the 200k board (22.6k vs 37.1k). At N = 20 it does not on these boards: the 1M
  board's 2,263 frames × 9 sections stay at least 20 px long (31 × 6.6 device px strips), so
  each of their cards is tested (185.6k, 5× the 200k board). Thin strips are the weak case of
  the longest-side rule (A1); an area- or short-side-based rule would collapse them, which is
  the user's decision.
- The target of at most 5,000 visited at Fit is met by the list (3,175 at 20, 50 at 32), not
  by the nested boards (22.6k–185.6k) or the square grid (203k).

**Known limits (A10).** Dense flat content at device scale ≥ 0.5 stays O(visible nodes) by
design: nothing collapses at or above the gate, and groups only cull. Below the gate, groups
of consecutive children bound a flat frame only where consecutive children are spatially
compact (a list, a narrow grid, an imported drawing). In a wide row-major grid a run is a
one-cell-high strip that is never below N, so the walk stays O(visible children)
(`flat_grid_200k`: 200k stand-ins at Fit, 21–31 ms). Grouping across paint order would need
proof that the children do not overlap; it is not done.

**`Prepared` cost (AC 7).** Every frame's `Prepared` built afresh (no node path built yet;
paths built by draws add the same to both, and fewer with LOD on), with and without the
level-of-detail data (stand-ins and groups; `Prepared::from_nodes_without_lod` has the same
fields as `main`'s `Prepared`), build p50 over 21 runs:

| Fixture | Nodes | Build ms without → with LOD | Heap MB without → with LOD | LOD bytes / node |
| --- | ---: | --- | --- | ---: |
| nested 200k | 200,226 | 90.9 → 124.4 (+37%) | 26.79 → 31.79 (**+18.7%**) | 25.0 |
| nested 1M | 1,000,246 | 203.5 → 238.4 (+17%) | 133.82 → 158.83 (**+18.7%**) | 25.0 |
| flat 200k (list, grid) | 200,001 | 48.4–49.3 → 71.1–76.8 (+47–56%) | 25.30 → 30.55 (**+20.8%**) | 26.3 |

Stand-in colors are kept as premultiplied RGBA8 (4 bytes per node instead of a 16-byte
`f32` color; each stored channel is within half an 8-bit step, and drawn over a background
the color and alpha errors add, so the output can be off by about one step). With `f32` colors the
flat fixture measured +30.3% (38.3 bytes per node), over the 25% limit. The other deferred
packing, `f32` culling extents, is not needed for the limit and stays deferred: rounding the
extents outward would keep culling conservative but is not guaranteed to keep LOD-off
pixels byte-identical.

```bash
cargo run --release -p fagent-engine-wasm --example paint_bench -- --scale --runs 21
cargo run --release -p fagent-engine-wasm --example paint_bench -- --scale --fixture nested_1m
```

### Measurements — 2026-11-30 (browser LOD boards, Task 52 phase 3)

`web/tests/engine-lod.mjs` on a temporary release backend, renderer=vello on WebGPU, 1440×900 at
DPR 2 (screen 1440×900, so the default N is 32 px, the same as `lodPx=32`), 60/s draw cap (the
default; measured frame interval 16.6 ms). Boards are seeded from two component masters (Card,
6 nodes; Section, a heading and 8 Card instances, 50 nodes expanded): 50k = 490 screens of 2
Sections (49,980 nodes, 1,978 operations in 4 batches, 1–3 s), 200k = 980 screens of 4 Sections
(197,960 nodes, 5,898 operations in 12 batches, 2–5 s). A 1M board cannot be seeded: the server
caps a project at 200,000 expanded nodes (`MAX_NODES`), so 1M has native numbers only. Inputs
are 16.7 ms apart: a 120-move pointer pan at Fit and 300 wheel steps from Fit (zoom 0.0147 and
0.0069) to 100%. Draw = worker `renders` time per image (encode + submit + transfer, an upper
bound of encode + submit), ms p50 / p95; images = camera updates shown exactly; latency = input
event to image arrival on the main thread, p95 ms. Machine load average 11–30 (other builds).

| Board | N | Gesture | Chrome 158: draw · images · latency | Chromium 156: draw · images · latency |
| --- | --- | --- | --- | --- |
| 50k | 32 | pan at Fit | 0.7 / 0.8 · 100% · 28 | 1.5 / 2.1 · 100% · 32.5 |
| 50k | 32 | zoom | 7.1 / 10.4 · 100% · 43.5 | 10.4 / 15.8 · 100% · 47.5 |
| 50k | default | pan at Fit | 0.7 / 0.9 · 100% · 32.8 | 0.9 / 1.3 · 100% · 31.8 |
| 50k | default | zoom | 6.7 / 10.1 · 100% · 42.8 | 8.4 / 14.5 · 100% · 45.0 |
| 50k | 0 (off) | pan at Fit | 59.9 / 62.2 · 30% · 90 | 71.8 / 75.4 · 35% · 118 |
| 50k | 0 (off) | zoom | 11.9 / 45.3 · 97% · 94 | 13.3 / 57.9 · 97% · 107 |
| 200k | 32 | pan at Fit | 1.3 / 1.7 · 100% · 37 | 1.0 / 1.2 · 100% · 33.1 |
| 200k | 32 | zoom | 3.3 / 14.3 · 100% · 46.7 | 2.9 / 10.7 · 100% · 44.2 |
| 200k | default | pan at Fit | 1.3 / 1.9 · 100% · 33.4 | 1.0 / 1.5 · 100% · 33.4 |
| 200k | default | zoom | 2.7 / 12.5 · 100% · 45.8 | 2.7 / 14.8 · 100% · 46.5 |
| 200k | 0 (off) | pan at Fit | 234 / 256 · 8% · 323 | 214 / 241 · 10% · 390 |
| 200k | 0 (off) | zoom | 2.6 / 63.4 · 87% · 127 | 2.3 / 78.6 · 84% · 127 |

At Fit every screen is one stand-in (visited = collapsed = frames: 490 and 980, no layers) and
a pan draws in 1–2 ms. AC 6 passes on both runs above. The pan at Fit has wide margins; the
zoom does not: its p95 draw is 10–16 ms (over the ~12 ms internal target in most rows) and its
latency p95 43–48 ms. An earlier Chromium run at load average 16–30 missed AC 6 on the 200k zoom
(`lodPx=32` draw p95 21.8 ms and latency p95 56.5 ms; default latency p95 51.6 ms). The slowest
zoom draws (17–35 ms) sit just above device scales 0.031 and 0.125 (powers of two, so band
edges), plus single ones near the 0.5 gate on the 50k board.

The first load of the 200k board in a fresh context (cold scene cache, 11–13 s) fell back to
WebGL2 in four of five runs (Chrome and Chromium): `WebGPU unavailable: renderer probe timed out` (the 3 s probe in
`workerRuntime.ts`). The harness reports that load separately and measures warm loads.

The harness does not rebuild its native inputs: build the release server and the engine wasm
from the checkout under test first (it falls back to the debug server when there is no release
one). `summary.json` records the sha256 of the server binary and of the engine wasm it ran. Every
row but `lodPx=0` is judged; a row also fails when the engine reports a threshold other than the
requested one, a gesture's last camera is never drawn, or the worker's draw history (only
its newest draws) no longer reaches back before a gesture, and `--strict` fails a run that
judged no row.

```bash
cargo build --release --locked -p fagent-server
npm run build:engine-wasm
FAGENT_TEST_CHANNEL=chrome npm --prefix web run test:engine-lod -- --strict   # fails on AC 6
npm --prefix web run test:engine-lod -- --boards 50k --lod 32
```

### Tests

- `npm --prefix web test` includes `engine-runtime.test.ts` (renderer choice, the WebGPU → WebGL2 →
  vello_cpu → Canvas2D chain, probe rejection, device loss rebuild-once; paced draws with a fake
  clock: first frame at once, later ones per gap, the last
  always before `synced`, held `frame` messages posted before their `drawn`; a camera or layout
  during a load drawn unpaced without releasing held frames; a failed last draw holds its frames
  and `synced` until the next backend draws them, and a reused frame waiting for that image
  waits with it; `progressGap` bounds; GPU waits poll on
  `pollTask`, never on the frame yield), `engine-client.test.ts` (page side: a fresh canvas per
  fallback step, the snapshot sent once per revision and again with a new ETag, image placement,
  hidden layouts, overscan) and `engine-frames.test.ts` (frame loader: order, reuse,
  missing font/asset, supersede, a yield after a font fetch before compute), and
  `engine-cache.test.ts` (scene cache with an in-memory store: a reload imports every frame
  without `frame_keys` or `compute`, an edited frame recomputes alone, another build misses, a
  damaged record or font list computes and is replaced, read timeout and write quota fall back
  to compute, Retry bypasses, a newer sync aborts the older read, nothing is read before a sync
  carries an answered snapshot, a held sync with a new ETag neither reads nor files digests
  under it, a sync superseded during its manifest read runs no `frame_keys`, a damaged manifest
  is a miss, a manifest hit is written again, an oversized record is counted apart, a font
  failure of a superseded sync or of a font only a record lists is not remembered; LRU
  eviction, restored-frame pacing (the first computed frame after restored ones goes at once),
  the font cache with its byte bound, a retried open and a put over quota). Task 52 adds
  `draw-cap.test.ts` (simulated 60/90/100/120/144/165 Hz frames: draw rates, immediate first draw,
  trailing draw, urgent draws, `maxDrawHz` parsing), `lod-setting.test.ts` (formula, clamp,
  presets, the 120/s factor, `?lodPx=`, storage with a throwing `localStorage`) and worker and
  client cases for the cap and the `lod` message.
- `npm --prefix web run test:engine-cache` (`engine-cache-browser.mjs`, real Chromium IndexedDB;
  `FAGENT_TEST_CHANNEL=chrome` for Chrome): one read transaction, misses and damaged records or
  manifests, LRU with touched records (also touched and added in one batch at capacity, with no
  usage row left without its record), manifests, removal, an aborted read, another build's
  first write removing the old rows, and once per worker only.
- `cargo test -p fagent-text` covers the shape plan cache (`crates/text/src/plans.rs`): reuse only
  for the same script and features, clones share, fonts never share, cached plans shape exactly
  like fresh ones.
- `npm --prefix web run test:engine-load` (`web/tests/engine-load.mjs`) measures the cold load of
  a large synthetic project (see the 2026-11-26 and 2026-11-27 measurements for options). Commit →
  `drawn` runs from the worker's `commit` call to the page's receipt of the image of the first
  draw after it; with `--interact` it checks that no frame computation starts between a camera's
  `set_camera` and its draw (`cameraOrder`). `--frames`, `--pages`, `--runs` and `--latency` must
  be integers (`--pages` ≤ `--frames`). `--warm` (Task 42) uses one persistent profile per scope
  in a temporary directory: a cold navigation fills the cache, the runner waits for its writes,
  then `--runs` reloads are measured; `--edit <k>` retitles k screens through MCP before each
  reload (the page is away meanwhile, so no live update computes them first), `--edit-shared`
  changes the token every root frame paints with. Each run also reports `synced − backend`, engine
  call counts (`frame_keys`, `compute`, `import_record`, …), the worker's cache counters and the
  font window (first font request to the last `load_font`). Routing the glue (for the engine
  timers) turns the browser HTTP cache off, cold and warm alike.
- `cargo test -p fagent-engine-wasm`: compute summary equals the JSON scene path, staging,
  hit test (clip ancestors, revision, board offsets), reuse, layout release, drawing with backdrop,
  culling and LOD through `vello_cpu`; frame records: an imported frame equals the computed one
  in summary (but revision), hit tests, bounds and `vello_cpu` pixels of a board draw (byte
  identical), the record's scene equals the JSON path's, records of another format, project,
  frame, viewport or digest are refused, a missing font is an error, floats read back bit for bit
  (200,000 sampled `f32` patterns).
- `npm --prefix web run test:engine` (real Chromium): WebGPU paint, hit test and Inspector equal to
  Canvas2D, screenshot diff, overscan (the test fulfils `/api/v1/viewer` with `overscan: 0.1`; a pan
  within the margin while camera messages are held shows frame pixels in the exposed strip, equal
  to the redrawn image), long tasks, device loss → rebuild → WebGL2, forced WebGL2/vello_cpu, no
  GPU → vello_cpu, module failure → Canvas2D. `npm --prefix web run test:engine-board` measures the
  board (fails on a > 50 ms canvas-path long task). `FAGENT_TEST_RENDERER=vello node
  web/tests/node-actions-smoke.mjs` runs the export/copy/context-menu smoke on the engine.
  Without the pinned browsers in `.runtime/browsers`, `FAGENT_TEST_CHANNEL=chrome` runs these
  (GPU and GPU-less cases) on an installed Google Chrome.

**Open (outside P1):** tile cache so Fit composites instead of re-encoding (Task 31); Safari 26 and
slower machines before any default change; image mipmaps at very small zoom; glyph-atlas eviction
under stress. Missing font bytes make a frame unavailable in this mode (the Canvas2D path can fall
back to a server scene with placeholders).

## Verification — 2026-10-28

Commands actually run from the workspace:

```sh
npm --prefix web run typecheck
npm --prefix web test
npm --prefix web run build
node web/tests/smoke.mjs
```

- TypeScript check passed. Production Vite build passed; its approximately 574 kB JavaScript bundle currently emits the normal 500 kB chunk-size warning.
- Four state tests passed: numeric layer sorting, valid/deleted selection reconciliation, SSE duplicate/gap decisions, and rejection of old/mislabeled jobs and viewport/source-key races.
- Playwright Chromium 156.0.8078.4 smoke passed: GET-only requests; selection persistence over reload; zoom and keyboard fit; late job R after R+1; SSE gap/reset/reconnect; missing font and missing asset; failed worker state; deleted layer fallback; and no horizontal overflow at 390 px. The original pending assertion hid the old canvas; the continuity regression now checks a retained canvas with an explicit old-revision label instead. No browser page errors occurred.
- Actual UI screenshots and machine-readable evidence are under `artifacts/viewer/`: `desktop.png`, `narrow.png`, `missing-resources.png`, `evidence.json`. Screenshots use an explicitly named in-memory **Viewer test fixture**, never a real user project. Its temporary API server uses a random localhost port and shuts down after the test. Port 3847 remains free for the backend.

The smoke test verifies the frontend HTTP contract against a temporary fixture; it does not prove live Rust/MCP integration, persistence, or PNG equality. Those require the backend integration acceptance run. No claim is made here that M1/M2 are complete end to end.

All hand-written viewer source and test files were split by responsibility and are below 250 lines after normal formatting. `package-lock.json` is generated. No separate design-system project was created.

## Live backend acceptance — resumed run

The later production E2E closes the live-integration gap described above. The
worker ran `npm run test:e2e`; root independently rebuilt the final backend and
ran `node spikes/e2e/run.mjs` successfully on 2026-10-28. Actual MCP calls created
the temporary SQLite project and resources; the production viewer received the
same computed scene/line list/provenance as strict PNG. Decoded RGBA differences
were zero at 640×480 for revisions 2/3 and after process restart, and at 390×844.
The browser updated through production SSE after a token mutation without manual
refresh. Restart/reload preserved IDs, contents, resource references and selection.
Selection, keyboard pan, zoom, Fit, narrow layout and GET-only viewer API traffic
were checked. Root inspected actual desktop/mobile screenshots. All temporary
data and harness processes were cleaned up; no project used `~/.fagent`.

See `artifacts/e2e/evidence.json`, `spikes/e2e/README.md` and `docs/ACCEPTANCE.md`
for exact evidence and limits. The earlier fixture checks remain evidence for
controlled stale-job/reconnect/failure UI scenarios; the live run does not claim
cross-browser pixel equality or replace backend/storage failure suites.

## Motion preview

`/preview?project=<projectId>&frame=<frameId>[&width=&height=]` plays a frame's declared
`props.animations`, `props.states` and `props.links` in the browser. The header's **Preview**
button opens it for the selected frame in a new tab; the server's SPA fallback serves it, and
`web/src/main.tsx` picks `PreviewApp` for paths under `/preview`. It is a DOM preview, not a
time-sampled render (P07c/P07d stay out of scope), and it sends only GET requests.

**Data.** The authored snapshot gives animations, links, states, tokens/styles and the root
frame picker. The default-state scene (`state=default`, default theme) gives bounds, fill,
opacity, radius, stroke, shadow, text lines, fonts and assets. For each state declared in the frame
(including masters of its instances) the scene is also fetched with `state=<name>`; per-node
differences against the default scene become the state visuals, so the server keeps owning
theme/token resolution. Where several states match, the last one counts (**States** below). Scene jobs share `fetchSceneJob` (`web/src/sceneJob.ts`) with
`useScene`. Width/height default to the authored frame size (800×600 fallback).

**DOM.** One absolutely positioned element per scene node (`.oc-node` → `.oc-box` for fill,
radius, outer `box-shadow`, clip and children, with an `.oc-inset` overlay for inset shadow
layers, then `.oc-stroke`, a border overlay outside the node's own clip,
sized like `renderer/stroke.ts`). `cornerSmoothing` is `corner-shape: superellipse(k)` with a
`border-radius` of its own where the browser has it, plain round corners elsewhere
(`web/src/preview/cornerShape.ts`): at a radius of 24 px the outline is within 0.2 px of the board's.
The inner edge of a 6 px border and a shadow with 8 px of spread, which the browser makes from it, are
up to 0.5 px off at 0.6 and 1.7 px at 1 (`npm run test:corners`). A vector is an inline `<svg>` in its `.oc-box`
(`web/src/preview/vectorContent.ts`): the view box contained and centered in the node's box with
its overflow visible, one `<path class="oc-part-<k>">` per entry. The `<svg>` carries the node's
fill and a path inherits it unless its entry has its own; strokes are merged per path; a gradient or
an image is placed in the node's box, on a stroke in all of that (`vectorServer.ts`). A `shadow` is an SVG filter (`shadowFilter.ts`,
as for texts) over black copies of the paths, `.oc-cast` under them, which are there only when some
state has one. Entries with an `op` are one box with the vector's fills, seen through a `<mask>` that they are drawn into
(`joined.ts`). It is around the shape and no larger, for its size is what a repaint costs; the page measures the
paths for that, all shapes of a frame in one go (`shapeAreas`). A stroke that tapers is its outline, which comes from the
server with the pictures below: one path for each that some state has. The fills of a box are CSS backgrounds
(`fillStyle.ts`), with an SVG picture for what CSS lacks, a turned ellipse and a diamond
(`gradientPicture.ts`). Noise, patterns and
meshes are pictures from the server (`GET /jobs/:jobId/pictures`, `made.ts`), which only a scene with one of them asks for;
so are nodes with a `halftone` or a `dither`: an element `.oc-picture` is shown in place of all others in the node, which
stay there for the pointer. When these pictures cannot be read the rest is shown, and tapers as even strokes, with a
diagnostic. A `texture` is an SVG filter with the noise of the board; a browser takes the nearest
pixel where Vello blends, so its edges are harder. Fills with blend modes over an
opaque one are `background-blend-mode`. One that meets what is behind the box, `plus-lighter` and an image with
an `opacity` are elements of their own (`.oc-layer-<k>` in the box, `boxLayers.ts`), and so are shadows with a
mode or `showBehind` (`.oc-below-<k>`, `.oc-above-<k>`). `.oc-scene` is `isolation: isolate`. Unlike on the board, a
`backdrop-filter` makes its box a group in CSS: what blends in a glass bar meets the bar alone. In a node with
`opacity`, `mask`, `blendMode` or an effect of its own it is on the `.oc-node`, since nothing in a group sees what is
behind that: a blur that grows is an even one then, and with a `blendMode` what is sharp behind the node does not show
through the blur, as it does on the board. A stroke with a paint, or with more than one pair of
dashes, a cap or an offset, is a path in an SVG over the box, one per stroke that some state has
(`strokeRing.ts`): dashes along the middle of the ring, cut from its outline. A text with a paint, an outline or a shadow keeps its `<text>`s, which are
read, measured and selected as before; copies of them (`<use>`) draw the outline and, through a filter,
the shadows (`textLook.ts`). A text in one color has none of it. A text along a path is a `<textPath>` (`textPath.ts`). Features and axes are CSS of the `<svg>`; underlines are rects and paths
as the engine draws them (`decoration.ts`), because `text-decoration` takes the color of an SVG text and skips
ink unasked. Elements are created with `createElementNS`, never parsed, and only literal
hex colors reach a style (`vectorPaint.ts`), so a path or a color cannot add markup, a CSS rule or
a URL. Text is SVG `<text>` at the scene's baseline positions, so the browser never re-wraps;
images use the shared `placeImage` with crop. A `mask` is CSS
`mask-image`. What is seen through a sibling is in an `.oc-masked` in the place of that, as large as it can let
through, behind an SVG `<mask>` (`masks.ts`, `maskContent.ts`): browsers draw no HTML in one, so the boxes of a mask are
paths there, and its texts and vectors the SVGs they are anyway. It lacks inset shadows, and a stroke with a color for
each side has the first of them. The element of the mask itself is not in the document, so neither its states nor its animations play. A turned node has CSS
`rotate` and `scale` (`turns.ts`), to which its animations add; its text stays text. Every copy of a repeated node is an
`.oc-copy` in its element, which the pointer and queries do not find. A state of the node itself shows in all of
them, those of what is in it and its animations only in the node. A copy that is turned is a group in CSS, so what blends in it
does not meet the copies before it, as it does on the board. An adjusted
image is the original behind an SVG filter (`adjust.ts`), one for each way that some state has it, within 2/255 of the
board. The 1:1 frame is scaled
down to fit the window. At rest it differs from the server's PNG in under 1% of pixels (text
antialiasing) on the smoke fixture.

**Motion semantics** (`web/src/preview/keyframes.ts`, unit tested):

- `fillMode` defaults to `both`; times are milliseconds; `"infinite"` iterations map to
  `Infinity`. The effect is linear and each keyframe carries `easing ?? animation.easing ?? ease`
  for the segment starting at it, as in CSS.
- Offsets spread like WAAPI (lone keyframe without offset = 1). Every animated property missing
  at offset 0 or 1 gets an explicit keyframe with the node's resting scene value.
- `translateX/Y`, `scale`, `rotate` map to the CSS `translate`, `scale`, `rotate` properties
  (around the bounds center), one CSS property per validator channel, so two animations on one
  node animating different channels never clobber a shared `transform`.
- `fill` animates `background-color` of shapes, `color` of text (SVG text uses
  `currentColor`) and the CSS `fill` of a vector's `<svg>`: entries with their own fill keep
  it, and one that only strokes starts from transparent. `{tokenId}`/`{styleId}` resolve
  at the default theme from the snapshot; an unresolvable reference skips that property and is
  listed under the stage as a warning.
- `load` plays when the frame mounts; **Replay** resets every animation and restarts the load
  ones. `hover` plays forward on `pointerenter` and reverses from its current time on
  `pointerleave`. By default the animated node receives these events. Set
  `triggerNodeId` to an ancestor group or frame in the same root frame to make its hover
  area drive one or more descendants' animations. Moving between descendants or across gaps
  inside the source keeps those animations active. Explicit triggers ignore touch pointer
  events. A missing source produces a warning and skips its animation. `click` restarts on
  every click.
- **Reduced motion** starts from `prefers-reduced-motion` and can be toggled: triggers jump to
  their end state (`finish()`), an infinite animation stays at rest, hover leave returns to rest.

**States.** Rules are generated per declared state with `!important` on `:hover`, `:active`
(pressed), `:focus-visible` (focus; such nodes get `tabindex=0`) and `[data-oc-disabled]`
(the **Disabled state** toggle, shown only when declared). They therefore beat the resting
inline styles. Animations own `translate`/`scale`/`rotate`; for `opacity` and `fill`, an active
state that declares the property wins over the animated value, and the animation shows again
when the state ends. A state stroke replaces the whole stroke overlay; on a vector the server has
merged it over the resting stroke, and only the declarations that differ are written, on the `<svg>`
(fill) or on single paths. Where several states match, as `:hover` while a node is pressed, the last one that
changes a property has all of it, with every element that shows it (`stateStyles.ts`): corners and strokes count
as one property there, and so do shadows and effects. What it leaves at rest stays that of the other state.
Scenes do not say which keys a state sets, so one that sets just what the node has at rest leaves the look of
`:hover`, unlike a PNG of that state. A state shadow
replaces the `box-shadow` of `.oc-box` (outer layers) and of `.oc-inset` (inset layers); a
node gets the inset overlay when its default scene or any state scene has an inset layer.

**Links.** A click link `navigate` pushes `?frame=<to>` and shows that frame; `back` goes back
through preview history (a toast when there is none). `overlay`/`close` show a "not supported in
preview" toast; hover (overlay) links are listed as warnings.

**Instances (P24).** Scene IDs of instance children are virtual (`<instanceId>/<masterChildId>`).
State visuals come from the per-state scenes, so expanded master states work without ID
mapping. Component subtrees and instances cannot author animations or links (storage rejects
them), so there is nothing else to map.

**Known limitations.** Default design theme only; no overlay/close navigation; states are
plain CSS pseudo-classes (hovering a child also hovers its ancestors, focus needs keyboard
focus); the preview loads one snapshot and does not follow live SSE commits (use Reload); a
`width`/`height` in the URL is kept across link navigation.

Tests: `npm --prefix web test` (keyframes, model, state-style and vector paint units),
`npm --prefix web run test:vector` (Playwright with hand-built scenes, no Rust server: 14 icons and
the paint rules against plain SVG and CSS at 1x and 2x, hover, pressed, theme and `fill` animation,
hostile input, and the viewer's vector notice on Canvas2D; `VERBOSE=1` prints every area),
`npm --prefix web run test:paints` (fills of boxes and icons, looks of texts, strokes, shapes and
shadows of vectors, at rest, hovered and pressed: a temporary server's PNG against its SVG file and the preview; needs `target/debug/fagent-server` and
`web/dist`) and
`npm --prefix web run test:preview`, a Playwright smoke against a temporary server
(`target/debug/fagent-server` and `web/dist` must be built, for a `chromium` build also `layout-step`
and `renderer/dist`) with a temporary data root,
which creates its fixture through MCP and removes everything afterwards.
