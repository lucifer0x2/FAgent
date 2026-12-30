# Task 65 — The visual effects that Figma has and FAgent lacks

**Status:** Design approved on 2026-12-28, groundwork (part 6) built and moved onto `main` with the vector node on 2026-12-29. Built: P1 to P11 and P13, 28 of the 32 rows. Corners, dashes, tapers and joined shapes, the setting of text with text along a path, and the renderer's forks are in pull requests of their own; everything else is here. P12 (rows 22, 25, 26, 28) waits for the owner; part 7 has the advice. Until 2026-12-29 this was Task 63, a number that another task has on `main`; older commit messages use it.
**Source:** the 32 rows of [the list](../docs/research/figma-effects-list.md); reasons and engine limits in [the gap report](../docs/research/visual-effects-gap.md). Replaces [Task 40](40-liquid-glass-shader.md) (rows 4, 20, 21). Row 9 is [Task 61](61-vector-node.md), which is merged; row 15 and what vectors still lack stay here.
**Workspace:** branch `feat/effects` from `main`; one worktree per package under `.claude/worktrees/`, merged in the order given.
**Authority:** code, tests and docs on the branch; temporary data roots only; no new dependency, no cap raised, no feature in the frozen paths (`docs/REJECTED-APPROACHES.md`). `vendor/` and `crates/desktop/src/render` belong to another work until it is merged.

## 1. Decisions

Open to revision by the owner.

| # | Chosen | Instead of |
| --- | --- | --- |
| 1 | One `Paint` type for fills, strokes, text and masks. `fill` takes a paint or a list, bottom first like `stroke` | A key per kind of fill; first on top like CSS `background` |
| 2 | One list `effects` for what is done to a layer or to what is behind it. `shadow` stays as it is | A key per effect (each costs bytes in every document and list of keys) |
| 3 | A blur's `radius` is CSS `blur()` px, the standard deviation. Figma shows twice that, `shadow.blur` too; the document says so | Figma's number: agents know CSS, and code is written from it |
| 4 | What Vello cannot do, and every blur, is **a picture made once on the CPU** and drawn as an image by both backends (part 3) | wgpu passes with a twin for WebGL2 and another for exports |
| 5 | `rotate` and `flip` change paint only, like CSS: layout and bounds stay | Figma's auto layout, which uses the box around the turned layer |
| 6 | Two mask keys: `mask` is a paint the layer is seen through (CSS), `isMask` makes a layer the mask of its later siblings (Figma) | One key with two meanings |
| 7 | The `vector` of Task 61 is the only one (the owner, 2026-12-28). Shapes, arrowheads and joined shapes are path data an agent writes | A second kind; keys for shapes |
| 8 | No scene or renderer version bump: every scene field is optional and absent by default (Task 49, decision 6) | `scene-4`/`web-5` |
| 9 | One diagnostic for the frozen paths, `CANVAS_NOT_DRAWN {property, count, nodeIds}` | One code per effect |

## 2. What the experiments showed

`crates/paint-vello/tests/backends` draws the same calls with `vello_cpu` and with `vello_gpu` on the GPU
(Apple M3 Pro, Metal) and compares them: at most 1 ‰ of the pixels may be more than 8 of 255 off (Task 29
allows 5 ‰). They stay in the repository as tests, except those marked *, which were tried once.

| Assumption | Result |
| --- | --- |
| A mask is a `DestIn` blend layer | **Holds.** At most 2/255 apart. A mask smaller than its content removes the rest |
| 16 blend modes and `plus-lighter` as layers | **Hold.** At most 3/255; `color-burn` 7; `hue` and `saturation` up to 19 on 0.3 ‰ of the pixels |
| A blended child of a frame meets what is below | **Only with a clip path.** A clip *layer* starts empty, and frames clip by default, so multiply did nothing in one. `push_clip_path` gives the pixels of no clip, also around a filter |
| The backdrop drawn again in a blurred layer * | **Works, and costs too much.** 4/255 apart, but 32 panels of 420 × 120 px on a 4K board of 12,600 paths add 18 ms GPU and 25 ms CPU to *every* frame |
| A blurred picture can be made small | **Holds.** 4 px per standard deviation, made once, drawn at zoom 0.5–4: at most 8/255 from the filter at that zoom, where the blur is 2 device px or more. One such panel took 0.35 ms on the CPU natively, once |
| Edge modes of the blur * | **Do not exist.** `Duplicate` and `Mirror` draw as `None` on both; at the frame's edge a bar is half transparent. Drawing the backdrop mirrored as well cures it |
| `gradient_sweep` | **Holds**, 1/255. Engine WASM + 216 B brotli (1,306,351 → 1,306,567), + 2.8 KB raw |
| A blur that grows, in steps through gradient masks * | **Holds**, 6/255. By eye five steps show no bands, three do |
| Bending a backdrop at a rounded edge on the CPU * | 0.9 ms for 420 × 120 px, natively |
| Blur layers and computed blurs turn | **Hold** at 0, 30, 45 and 90°, 4/255 |
| A tile as a repeating image paint | **Holds** with `Medium` sampling at any scale and angle, 2/255. With `Low` the backends pick other texels below scale 1 (67/255): do not use it |
| A diamond gradient is 4 clipped linear ones | **Leaves a seam** when its center is between pixels. Added up with `Compose::Plus` layers there is none |
| Shapes joined by layers | **Hold**: `SrcOver`, `DestOut`, `DestIn`, `Xor`, then `SrcIn` with the paint |

WebGL2 and WebGPU in a browser, and the time a picture takes in WASM: see P2 in part 9.

## 3. How it is drawn

**Order.** Per node, everything under its `rotate`/`flip`: outer shadows → backdrop picture → fills → text or
image → inset shadows → children → strokes. If the node is a *group* (it has a `blendMode`, a mask, a layer
effect, or opacity over parts that overlap) all that is one layer; then, as in CSS: layer effects → mask →
opacity → blend. Groups are in `crates/paint-vello/src/encode/group.rs`.

**Blending ends at a group, and always at the root frame**, so that a board's sheet never shows in it and an
export looks like the board. Between a blended node and that end every clip has to be a clip path (the `cut`
machinery of `encode/cuts.rs`, also without `direct`). `Prepared` finds these clips once.

**Made pictures** (P2, `crates/paint-vello/src/made.rs`):

- `Prepared` lists what has to be made: a node, a recipe (blur, backdrop, glass, texture, noise tile) and an area.
  `Prepared::make(nodes, resources, shelf, view, budget)` draws them with `vello_cpu` through the same
  encoder and hands premultiplied RGBA to the backend's `Shelf::put`. `vello_cpu` is in the WASM and the desktop app today.
- A blur is made at 3 px per standard deviation (P2 found 3 as good as 4 once the blur that drawing an image adds is taken off), so one picture serves every zoom, pan patch, export band and
  layer limit. Sharp recipes are made at 2 px per px, at most 1 Mpx each; beyond 200 % they get softer. All of a frame share
  32 Mpx, whatever they are of: the largest get coarser first. So do those of all frames in view on a board.
- They belong to one `Prepared`, are made again when a font or an image arrives (`Missing::key`), and their textures are
  freed with it, or once those of the next revision have taken their place. A board makes the visible ones within 4 ms per frame and asks for another frame; until then the
  effect is left out. An export makes all of them first.
- Images inside a picture need pixels on the CPU: backends keep a copy with a longest side of 512 px of those
  images only.
- **Behind** a node is what its group painted before it, taken by the encoder stopping at that node; beyond the
  root frame it goes on mirrored. Pictures in pictures are exact at any depth: each is made once, after those it shows.
  More than 32 backdrop effects in a root frame: the rest are drawn as their fills with `EFFECT_LIMIT`.

## 4. Rules for every property below

A row says only what differs from this.

- **Authored:** a row in `props_catalog.rs`; checked in `validate/look.rs` if it only paints. Unknown keys fail at
  `<prop>.<key>`, in a state at `props.states.<s>.<prop>.<key>`.
- **Tokens and themes:** colors take color tokens and solid fill styles, lengths dimension tokens, plain numbers number
  tokens, resolved in the node's theme. Geometry inside a gradient or a shape is literal, as today.
- **Scene:** an optional field with the authored name unless the row gives another, absent when unset or without effect; `Props` skips it too, so designs without it keep
  their scene bytes and `sourceSceneKey`.
- **States** replace the whole value, and only of `fill`, `stroke`, `shadow`, `opacity`, `radius`, `effects`, `blendMode`.
- **Instances:** the new paint keys join `OVERRIDE_KEYS` and `INSTANCE_KEYS`; lists replace whole. **Merge writes:** an object with
  a `type` is a value and replaces; `stroke`, `adjust` and `textDecoration` merge by key.
- **Breakpoints** (`responsive`) and **animations** take none of them. A `fill` keyframe still needs one solid resting fill.
- **OCD:** JSON values and lists work as written (`fill=#fff,$veil`, `effects=[{…}]`); `ocd.md` is at its cap and stays.
- **Bounds** are the layout box, always. Culling extents (`cull::own`) grow by what an effect paints outside it. **Hit
  tests** use the box, under the turns around it (row 12).
- **Level of detail:** a stand-in is the mean color: blur, noise and blend modes are ignored, a mask counts with its
  mean alpha. `direct` plans treat a group as one part in a layer.
- **Vello board, web engine and `vello_cpu` export** draw everything through the one encoder.
- **HTML preview:** the CSS named in the row, with `extraStrokes`-style overlays where CSS has no property.
- **SVG export:** the markup named in the row, or a code in `jobs/undrawn.rs`.
- **Chromium export, `?renderer=canvas2d`, `?scene=server`:** draw the field they know; a row in
  `scene_diagnostics/undrawn.rs` reports the rest.
- **Design context** returns the authored value. The CSS for an implementer is in `effects.md` (`implement-frame.md` is at its cap).

## 5. The properties

### Paints (rows 1, 2, 5, 7, 10, 18, 19, 24)

A paint is a solid (hex, `{"tokenId"}`, `{"styleId"}`) or an object with a `type`. All objects take `opacity?` 0..1 and,
in a list, `blendMode?`. A fill style may be any of them.

| `type` | Keys | Row | Vello | Preview | SVG |
| --- | --- | --- | --- | --- | --- |
| `solid` | `color` (only needed for `opacity` or `blendMode`) | 10 | fill | color | fill |
| `linear` | `angle?` or `from`,`to` `[x,y]` in parts of the box; `stops` | 19 | as today | `linear-gradient`; with handles its stops are moved along the line | gradient |
| `radial` | `center?`, `radius?`, `angle?` turns the ellipse; `stops` | 19 | paint transform | as today; turned: SVG background | `gradientTransform` |
| `conic` | `angle?`:0 is up, `center?`, `stops` | 5 | sweep gradient | `conic-gradient(from …)` | `SVG_PAINT_APPROXIMATED`: 64 wedges |
| `diamond` | `center?`, `radius?`, `angle?`, `stops` | 19 | 2 mirrored linear gradients, each in two opposite quarters, added up | SVG background | `<pattern>` with the same 2 |
| `image` | `assetId`, `fit?`: `cover` (default), `contain`, `fit`, `tile`; `crop?`, not for tiles; `scale?` 0.01..100 for tiles; `adjust?` | 2 | image paint, `Extend::Repeat` for tiles, `Medium` | `background-image/-size/-repeat` | `<pattern>` with the `<image>` |
| `noise` | `size?` 0.5..100 px:1, `density?` 0..1:0.5, `colors?` 1..3, `seed?` | 18 | a tile of 64 to 256 grains from a fixed generator; below half a device pixel per grain its mean color | tile as data URI | `<pattern>` |
| `pattern` | `nodeId`, `scale?`, `gap?`, `offset?`: `row`, `column` | 24 | a tile made of that node, without its own opacity | tile as data URI | `<pattern>` with its elements |
| `mesh` | `points`: 3..16 `[x, y, color]` | 27 | a made 256 px picture, stretched | data URI | `<pattern>` with the picture |

- **`fill`** (10): a paint or a list of 0..8. Scene: `fill` is the bottom one, `extraFills` the others (built, drawn by Vello
  and SVG). `[]` is transparent. A state fill replaces all. Canvas draws the bottom one. A bottom one it does not know stands in
  `extraFills` over a transparent `fill`, because Canvas would fail on it or draw it as a radial gradient; a list of 8 then has 9.
- **Text** (1): the same `fill`, over the node's box (CSS `background-clip: text`). Scene: `fill`; the preview's and SVG's
  text takes the same `url(#…)`. A text fill that is a gradient or an image is not one color, so greeked bars use its mean.
- **`assetId`** inside a paint is found by the reference walkers of storage and the server; these look at the node only
  and P1 changes them: `scene-input/src/input.rs`, `node-memory/src/ops/references.rs`, `jobs/export_scope.rs`, `jobs/export_svg.rs`,
  `paint-core/src/{resources,svg_resources}.rs`, `paint-vello/src/missing.rs`. A missing image fails strict exports as for image nodes.
- **`nodeId`** of a pattern: a visible node in the same root frame, not itself or an ancestor, checked like `triggerNodeId`.

### Strokes (rows 1, 7, 15, 31)

`{color, width?, align?, dash?, dashOffset?, cap?, join?, miterLimit?, taper?}`.

- **`color`** (7) also takes one paint, for all sides, over the node's box; an image and a mesh over all of the stroke. Scene: `stroke.paint`, with `stroke.color` its mean, which
  Canvas draws. Preview: a path in an SVG over the box.
- **On text** (1): one width, one paint, no dash. `align` defaults to `outside`, drawn under the glyphs; `center` and `inside` as
  named. Outlines grow by kurbo once per glyph and width. Extent grows by 4 widths, the miter limit. Scene: `textStroke`. Preview and SVG:
  `stroke`, under or over the glyphs, with masks.
- **`dash`** (15): 2, 4, 6 or 8 lengths. Scene: `dash` stays the first pair, `dashes` has all. **`cap`** `butt` (default), `round`, `square`,
  inside the ring as dashes are now. The preview draws longer patterns, caps and offsets as a path.
- **`miterLimit`**: vectors only. **`taper: [start, end]`** 0..1 (31): vectors only, the shares of the width at both ends of each subpath, as a polygon; not with `dash`.
- SVG still omits box strokes (`SVG_STROKE_NOT_EXPORTED`); text and vector strokes are drawn.

### Shadows (rows 1, 16)

- **On text** (1): `shadow` without `spread` and `inset` (rejected with a reason), 0..4. Drawn from the glyphs through the filter,
  computed beyond `widest_blur`; not cut under the text, as in CSS. Greeked text has none. Scene: `textShadow`. Preview: a filter.
- **`blendMode?`** and **`showBehind?: true`** (16), which leaves out the cut under a translucent box. Preview: the first as an
  overlay, the second `filter: drop-shadow`.

### Effects (rows 3, 4, 20, 21, 27, 29)

`effects: [{type, …}]`, at most one of each type, on every kind but page. Scene: `effects`, as authored with literals.
States and overrides replace the list, `[]` clears it.

| `type` | Keys | Row | Drawn as | Preview | SVG |
| --- | --- | --- | --- | --- | --- |
| `blur` | `radius` 0..250, or `[start, end]` along `angle?`:180 | 3, 20 | made picture of the subtree; extent + 3 `radius`. In steps: 5 pictures, each through a gradient mask | `filter: blur()`; steps: masked copies | `<filter>`; steps: `SVG_EFFECT_NOT_EXPORTED` |
| `backdrop-blur` | as `blur`; boxes only | 4, 20 | made picture of what is behind, in the node's shape, under its fills | `backdrop-filter`, masked for steps | `SVG_EFFECT_NOT_EXPORTED` |
| `glass` | `radius` (frost) 0..250, `refraction`, `dispersion`, `splay`, `lightIntensity` 0..1, `depth` 0..200 px, `lightAngle`; boxes only | 21 | made picture: backdrop blurred, bent along the distance to the rounded edge, light on the rim | `backdrop-filter: blur()` and an inset highlight | `SVG_EFFECT_NOT_EXPORTED` |
| `texture` | `size` 0.5..100, `radius` 0..50 | 29 | made picture of the subtree, moved by noise | `feTurbulence` + `feDisplacementMap` | same filter |
| `halftone`, `dither` | `size`, `colors?` | 27 | made picture of the subtree | data URI | `SVG_EFFECT_NOT_EXPORTED` |

`backdrop-blur` and `glass` exclude each other. A box shows them only where its fills let something through; a commit does
not check that, `get_design_context` says `EFFECT_HIDDEN`.

### Blend modes (row 6)

`blendMode` on any layer, on a paint in a list and on a shadow: the 16 CSS names (`normal` … `luminosity`) and `plus-lighter`.
Figma's "plus darker" has no mode in Vello and none in Chrome: the error suggests `color-burn`. Scene `blendMode`.
Preview and SVG `mix-blend-mode`, with `isolation: isolate` on the root and on groups.

### Masks (row 11)

- **`mask`**: a paint (not `noise`, `pattern` or `mesh`); its alpha over the node's box. Scene `mask`. Vello `DestIn`. CSS `mask-image`, SVG `<mask>`.
- **`isMask`**: `true` or `"alpha"`, `"luminance"`. The node is not drawn; its later siblings, up to the next mask, are one group seen
  through it. It is laid out like any node, which only makes sense in `free` layouts (advisory in others). Luminance goes through a
  made picture. Extents of masked siblings are cut by the mask's. A parent with a mask uses no child groups.

### Turns (rows 12, 13, 32)

- **`rotate`** -360..360 degrees clockwise about the box's center, **`flip`** `x`, `y`, `xy`; any kind but page and root frames. Scene: both. The
  encoder's camera turns for the subtree. `Prepared` extents, stand-ins and child groups of a turned node are the boxes around it in its parent's
  space; `direct` keeps layers inside it. Hit tests go back through the turns; `NodeBounds` and the web inspector get `quad` when turned,
  and outlines are drawn along it. An animation's `rotate` adds to it. CSS `rotate`, `scale`; SVG `transform`.
- **`cornerSmoothing`** 0..1 (13), a number or number token, boxes: Figma's curve (0.6 is its iOS preset) in `geometry.rs`, for fill, clip, ring, dashes, placeholder and shadows alike.
  A corner uses `radius × (1 + smoothing)` of its edges, less where an edge is too short; `cull::Shape` follows. Their shadows use the filter but where part 9 says otherwise. States may set it.
  CSS `corner-shape: superellipse(…)`, fitted and measured, where a browser has it, else plain corners; SVG path.
- **`repeat`** (32) on a frame or group: `{type:"linear", count: 2..100, offset:[x,y]}` or `{type:"radial", count, center?, angle?}`. The subtree is
  painted again under another transform; copies are no nodes, take no space and are not hit.

### Images (row 17)

`adjust: {exposure, contrast, saturation, temperature, tint, highlights, shadows}`, -1..1 each, on image nodes and `image` paints. One curve
per channel and one 3 × 3 matrix, applied to the decoded pixels once per asset and value, so boards and exports agree exactly. Preview and SVG:
the same as `feComponentTransfer` and `feColorMatrix`.

### Vectors (rows 15, 23, 30)

The node kind, its paths, solid and gradient fills, one stroke with `cap`, `join` and `dash`, components and SVG files are built ([Task 61](61-vector-node.md)). It lacks:

- **Paints**: `fill` takes every paint of a box (built in P1), `stroke.color` one paint over the node's box (P5). Entries of `path` stay solid.
- **`shadow`** without `spread` and `inset`, and **`effects`**, which follow the outline (P5, P2).
- **`stroke.dash`** with more than one pair and **`stroke.miterLimit`** (P5), in view box units.
- Its diagnostic is `VECTOR_NOT_DRAWN`; a vector's paint is never also a `CANVAS_NOT_DRAWN`.
- **Booleans** (23): `op` on an entry of `path`: `union` (default), `subtract`, `intersect`, `exclude` with what the entries before it cover. One that is set makes all entries one shape. Joined by layers, then painted with
  the node's fill. No stroke on the result (rejected). SVG: `<mask>`.
- **`textPath`** (30) on text: `{path, viewBox?, start?}`. One line, glyphs placed along the arc length and turned; needs a fixed box. Without `viewBox` the path is in px of the box; `start` is a share of its length, `textAlign` places the text on the rest. SVG `<textPath>`.

### Text (rows 8, 14)

- **`fontFeatures`** `{"tnum":1,"ss01":1,"liga":0}`, at most 16 tags with 0..255; **`fontVariations`** `{"wdth":85}`, at most 8 axes of the face; not `wght`, `ital` (own keys) or `opsz`.
  They change widths, so `MeasureRequest` and shaping carry them (absent by default: keys unchanged). The Chromium measurer cannot:
  `TEXT_FEATURES_UNAVAILABLE`, as for ellipses. An axis the face lacks: `FONT_AXIS_MISSING` on commit. CSS and SVG `font-feature-settings`, `font-variation-settings`.
- **`textDecoration`** also `{line, style?, thickness?, offset?, color?, skipInk?}`, styles `solid`, `double`, `dotted`, `dashed`, `wavy`. Scene: optional fields
  in `decoration`, whose offset and thickness exist, and `gaps` in the lines. Preview and SVG draw rects and paths, as Vello does.

## 6. Groundwork (built on this branch)

Nothing an author can write changed. 60 random designs drawn 12 ways each have the same scene bytes, `sourceSceneKey`s, pixels and draw
statistics as before.

| Where | What it is for |
| --- | --- |
| `layout/src/model/paint.rs`, `paint/gradient.rs` | The paint type; a kind of paint is a variant and a file. `SceneNode::fills`, `extraFills` |
| `scene-input/src/paint_catalog.rs`, `validate/paint.rs`, `paint/` | The table of paint kinds for validator and document; errors name the property a paint is for |
| `scene-input/src/validate/look.rs` | One row per paint property: resolve, check, states. It replaces three lists |
| `paint-core/src/validation/paint.rs` | Limits of a scene's paints |
| `paint-vello/src/paint.rs`, `paint/gradient.rs` | Everything that depends on the kind of a paint: brush, mean color, opacity. Colors of every fill in `Prepared` |
| `paint-vello/src/encode/group.rs` | Where opacity, blend, mask and layer effects of a node become one layer |
| `Painter::push_blend_layer` | Blend and compose layers |
| `paint-vello/tests/backends` | Pictures on both backends: `means.rs` (part 2), `soft.rs` (made small), `fills.rs` as an example for an effect |
| `scene-input/src/scene_diagnostics/undrawn.rs`, `server/src/jobs/undrawn.rs` | What Canvas2D and SVG leave out, one row each |
| `skill://fagent/effects.md` (`props_doc/effects.rs`) | Read when a design needs it; gradients and shadow limits moved there from `props.md` |

### Bytes

| | Before | Now | Cap |
| --- | --- | --- | --- |
| Connect text | 4,079 | 4,085 | 4,096 |
| `tools/list` | 32,160 | 32,160 | 32,768 |
| `props.md` | 8,133 | 7,888 | 9,000 |
| `capabilities` | 6,440 | 6,440 | 7,000 |
| Discovery workflow | 86,944 | 86,808 | 87,048 |
| `effects.md` (new, not part of the workflow) | – | 740 | 6,000, new |

Engine WASM (brotli q11): 1,306,351 → 1,313,114 B, + 6.8 KB for several fills per node; a package reports what it adds.
These numbers are from before `main` with the vector node was merged in. On the new base the engine WASM has 1,376,264 B (6,160,017 raw): compare with that.

Rules for packages: a new property has its row and details in `effects.md`, or in `shape.md` when it is about an outline or a turn; `props.md` only names it; `implement-frame.md` stays as it is. `capabilities`
publishes each key once, below the kinds that take it, and the exceptions by consumer (`capabilityVersion` 3, 2026-12-29): 6,925 → 5,124 B, workflow
87,026 → 85,225 B, which pays for the keys to come. The caps of `effects.md` (6,000 B) and, since 2026-12-29, `type.md` (3,000 B:
looks and setting of text) and `shape.md` (4,000 B: corners, dashes, and room for turns and what vectors lack) are new budgets, for documents
that only designs with such looks read; no existing cap moves. On 2026-12-29 `effects.md` has 4,853 B,
`shape.md` 1,268, `type.md` 1,949, `props.md` 8,785 of 9,000 and `instances.md` 3,907 of 4,000. What is left in `effects.md` is for P11, in `shape.md` for P8 and P9.
`props.md` only names a key.

## 7. Rows that need the owner, or are not worth it

| Row | Advice | Smallest useful version | Cost |
| --- | --- | --- | --- |
| 22 motion on the canvas | **Not now.** The boards draw nothing at rest, which is what keeps them at 0 % CPU; the preview plays every animation | Desktop: play one selected frame on demand, after row 12 | L |
| 23 booleans | **Layers, no outline.** Strokes on a result need a path library (`i_overlay` or `linesweeper`): a new dependency for a rare wish | As in part 5 | M |
| 25 Display P3 | **No.** Tokens, Vello's 8-bit sRGB pipeline, PNG profiles and four backends would all change | None that is honest | XL |
| 26 3D | **No.** A picture that is warped is soft, and CSS code from it is another layout | `tilt:{x,y,perspective}` through a made picture, preview exact | M |
| 27 shaders | **Presets, no code of others.** Own WGSL needs a sandbox, a WebGL2 port and a CPU twin per shader | `halftone`, `dither`, a `mesh` paint; bloom is `blur` + `screen` | M |
| 28 video | **No.** Uploads per frame, no export, large assets | GIF and animated WebP as their first picture: `image` with its `gif` feature, a new dependency | S / XL |
| 31 brushes | **No** hand-drawn ones; Figma's are vectors with random parts | `taper` | S |
| 6 "plus darker" | **Leave out**: neither Vello nor Chrome has it | – | – |

Rows 24, 29 and 32 are rare in interfaces. They are cheap after P2 and P8 and come last.

Two costs of the whole: designs with new keys restore only on this version or later (as with dashes); and made pictures hold memory, about 35 KB
for a blurred bar, at most 4 MB for a sharp one.

## 8. Packages

At most three at once. In a wave a package owns its files; in **shared** files it only adds a row, a field or an arm. Merge in the
order listed. Shared: `props_catalog.rs`, `validate/look.rs`, `instances.rs` (key lists), `layout/src/model.rs`, `scene_builder.rs`, `capabilities.rs`,
`props_doc/effects.rs`, both `undrawn.rs`, `renderer/types.ts`, `web/src/preview/paintStyle.ts`, `desktop/src/ui/inspector/value.rs`, `docs/CONTRACT.md`; in
wave 1 also `paint-vello/src/{encode,prepared,cull,lod,resources}.rs` and `direct/plan.rs`.

**AC of every package:** each property in its forms, limits and errors (scene-input); token and theme resolution; states, override and merge
write; absent field → scene bytes unchanged; a scene per property in `tests/backends/<package>.rs` within 1 ‰ on both backends, with asserted
pixels; the same scene in one pass and in export bands; culled against not culled; a preview unit test; the SVG markup or code; the Canvas
diagnostic; capabilities facts; budgets.

**Verify, every package** (plus its own tests):

```
cargo test -p fagent-layout -p fagent-scene-input -p fagent-paint-core
FAGENT_REQUIRE_GPU=1 cargo test -p fagent-paint-vello --features "export gpu" --test backends
cargo test --release -p fagent-paint-vello --features "export gpu"
cargo test -p fagent-server --lib ; cargo test -p fagent-server --test tools_budget --test discovery_workflow --test props_reference --test text_discovery --test skill_layer
cargo clippy --no-deps -p <touched crates> --all-targets -- -D warnings ; cargo fmt --all --check
npm --prefix web test ; npm --prefix web run typecheck ; npm run check:renderer ; scripts/check-public-content.sh
```

### Wave 1

**P1 Paint kinds** (rows 2, 5, 19). Image fills with tiles, conic, handles, turned radial, diamond. Owns: `model/paint*`, `paint_catalog.rs`, `validate/paint*`,
`validation/paint.rs`, `paint-vello/src/{paint*,image.rs,missing.rs}`, `svg/{paint,stops}.rs`, the asset walkers of part 5. Turns `gradient_sweep` on in `paint-vello`'s
feature `gpu`. AC: an image fill equals an image node of the same `fit`; a tile's seams; an asset used only in a fill reaches scene manifest,
export scope, page guards and strict readiness; WASM size recorded.

**P3 Text and stroke paints** (rows 1, 7). Owns: `paint-vello/src/{text,stroke,dash,shaped}.rs`, `model/stroke.rs`, `validate/{stroke,shadow}.rs`, `web/src/preview/textContent.ts`,
`svg/text.rs`. Uses `Parsed::brush`, so P1's kinds work when both are merged; lifts the three refusals of a gradient on text (scene-input, layout, paint-core). AC: `fill` of text accepts what a box does; a stroke never thins a glyph; one
greeked and one culled text with a shadow; 23,500 glyphs with solid fills take no longer than before (`paint_bench`).

**P2 Made pictures and blur** (rows 3, 4). Owns: new `paint-vello/src/{made.rs,effects*}`, `encode/backdrop.rs`, `model/effects.rs`, `validate/effects.rs`, `validation/effects.rs`,
`paint-vello/src/export*.rs`, `engine-wasm/src/web/`, `engine-wasm/src/draw.rs`, `desktop/src/render/` (after the other work there is merged) and `desktop/src/covers/`. First: time
and look in a browser on WebGPU and WebGL2 with one hard-coded panel; stop and report if a 390 × 90 bar takes over 5 ms. AC: a panned board equals a
fresh one; bars at the frame's edge do not fade; a glass bar over text, over an image that arrives late, inside a half-transparent group; 32 of them on a 4K
board cost under 1 ms per frame once made; textures are freed with their frame.

**P13 Corner smoothing** (row 13; asked for by the owner on 2026-12-29, before wave 3). Independent of the others. Owns: `paint-vello/src/geometry.rs`, `svg/geometry.rs`, the corners in `web/src/preview`. Adds to
`stroke.rs`, `dash.rs`, `shadow.rs` and `cull.rs` only the use of the shape. AC: 0 and absent give the pixels of before; 0.6 and 1 against Figma's construction, on one corner, on four different ones and where
edges are too short; fill, clip, image, strokes of the three `align`s, dashes and both kinds of shadow follow one curve without a gap; the boxes that `vello_gpu` draws as rectangles stay right; preview within what the
report states of the board; as token, state, override and in a component.

### Wave 2

**P4 Blend and lists** (rows 6, 10, 16). Needs P1, P2, P3. Owns: `encode/{group,cuts}.rs`, `encode.rs`, `direct/plan.rs`, `shadow.rs`, `web/src/preview/{sceneDom,stateStyles}.ts`. AC: every mode; a blended
child in two nested clipping frames, `direct` on and off; nothing of the board's sheet in a root frame; a list as style, state and override.

**P5 What vectors and dashes lack** (row 15, paints and shadows of vectors). Needs P2, P3. Owns: `model/{vector,stroke}.rs`, `validate/vector.rs`, `crates/vector`, `paint-vello/src/{vector,lines,dash}.rs`,
`svg/vector.rs`, the preview of vectors. AC: dashes of 4, 6 and 8 lengths and caps on a box and on a path; a shadow with the outline of an icon, not of its box; an icon with a gradient stroke, as a
component whose color an instance changes; 200 equal icons still share one outline.

**P6 Type** (rows 8, 14). Needs P3. Owns: `crates/text`, `layout/src/{measurement,text_lines,tree}.rs`, `model/text.rs`, `validate/{text_props,font_face}.rs`, `paint-vello/src/{resources,decoration}.rs`. AC:
digits of equal width with `tnum`, in layout, drawing and SVG; measured width = drawn width per axis; measure keys without features unchanged.

### Wave 3

**P7 Masks and image adjustments** (rows 11, 17). Needs P2, P4. Owns: `paint-vello/src/{mask,adjust}.rs`, `validate/{mask,adjust}.rs`, the upload path of the backends. AC: a fade over
text; a mask smaller and larger than its content; luminance; adjusted pixels equal in board, export and (within 2/255) preview.

**P8 Turns** (rows 12, 32). Needs P4. Owns: `paint-vello/src/{geometry,cull,groups,lod}.rs`, `encode/turn.rs`, `engine-wasm/src/frame.rs`, `web/src/canvasHitTest.ts`, `desktop/src/{tab.rs,ui/canvas*}` outlines. AC:
random turned trees: drawn = drawn without culling, hit = pixel under the pointer; stand-ins inside the turned box; text sharp at 90°.

**P9 After vectors** (rows 23, 30, 31 as `taper`). Needs P5, P4. Owns: `paint-vello/src/vector/{boolean,taper}.rs`, `text_path.rs`.

### Wave 4

**P10 Made textures** (rows 18, 24, 29, 27 as presets). Needs P2, P4. **P11 Glass and growing blur** (rows 20, 21). Needs P2, P7. Owns: `effects/{glass,steps}.rs`. AC: flat glass (all 0) = the
backdrop; steps without visible bands at 5 pictures. **P12**: rows 22, 25, 26, 28 as the owner decides.

## 9. Results

These are the results of all packages together; corners, dashes, tapers and joined shapes (P13, parts of P5 and P9), the setting of text with text along a path (P6, part of P9), and the
renderer's forks are in pull requests of their own, and so are their files and tests.

### P1 Paint kinds (rows 2, 5, 19)

Built as in part 5 for boxes and for the `fill` of vectors: `conic`, `diamond` and `image` paints, `from` and `to` of `linear`, `angle` of `radial`; as value,
style, state and override. `Gradient::run` in `layout` has the geometry for Vello and SVG.

- **For paints elsewhere** (top of `paint-vello/src/paint.rs`): `Parsed::brushes(box, alpha, images)` and `Brushes::paint(painter, fill)`, which calls
  `fill` once per brush, in place of `Parsed::brush`. SVG: `Writer::fill`. Preview: `backgroundDeclarations`, `serverMarkup`.
- **Left the contract:** the scene field of a box's paint (part 5, `fill`), a diamond in 2 parts and 2 layers instead of 4 and 5, handles in CSS without a picture, no
  `crop` with `tile`. A PNG of a Chromium server says `CANVAS_NOT_DRAWN` in the file and in the warnings of a preview, as for vectors.
- **Measured.** An image fill is an image node of the same `fit` within 1/255, but for a line of 1 px at box edges that lie between pixels, where a node cuts twice.
  `vello_cpu` and `vello_gpu` within 1 ‰; in Chromium WebGL2 draws what WebGPU does, to the bit. Tiles have no seam at scales 0.31 to 3.3 and across export bands.
  8,000 random designs with and without `direct`: no pixel over 8/255. `npm --prefix web run test:paints` holds a server's PNG against its SVG file and the preview: at
  most 0.8 % of a node's pixels over 16/255, tiles up to 9 %, because Vello blends the first and last pixels of neighboring tiles and a browser ends each one.
- **Limits.** Past a hard stop at exactly 1 the color before it goes on (both backends, also before); an image larger than a texture can be has smaller tiles on the desktop
  than in an export; `contain` with `crop` shows the rest of the image beside it in the preview of boxes, as for image nodes.
- **Bytes.** Engine WASM (brotli q11) 1,376,264 → 1,383,422 B, + 7.2 KB; raw 6,160,017 → 6,157,818 B. A derived reader of the enum of paints cost another 8 KB, so
  `model/paint/written.rs` reads all kinds as one record; a new kind adds its keys there. `effects.md` 740 → 1,706 B,
  `props.md` + 36 B; `capabilities` only points to `effects.md` for paints now and is 25 B smaller, 6,868 of 7,000.

### P3 Text and stroke paints (2026-12-29)

Rows 1 and 7: any paint on text and on the strokes of boxes, outlines and shadows of text; at rest, in states, overrides and text styles.
The keys and limits are in `docs/CONTRACT.md`, "Outlines and shadows of text".

- **Scene fields of their own**, `textStroke` and `textShadow`: Canvas2D would draw `stroke` and `shadow` of a text around its box. The mean of a painted
  stroke is in `stroke.color`, which Canvas2D draws; all it leaves out it says (`CANVAS_NOT_DRAWN`).
- **Outlines** (`paint-vello/src/contour.rs`). The glyphs of variable fonts overlap themselves, and kurbo strokes every contour: the line follows the boundary
  of what a glyph covers, found once per glyph, size and width. Tight curves become lines first, or the offset turns back and leaves holes. Miter limit 4, as in SVG,
  so an extent grows by 4 widths, not by one.
- **Under a fill that is seen through** an outside outline is cut out and the two add up (`Plus`), so nothing of the ground shows between them. A line that lets
  something through, or has a paint, is drawn as one path.
- **Shadows** are as strong as their color, whatever the fill; glyphs, outline and underline cast one. Wider than the largest filter (400 device px on the desktop) they are
  computed row by row (`text/wide.rs`), not a made picture: within 2 of 255 of a Gaussian. The rules of a text come from one function, `text::rules`.
- **Strokes of boxes**: `stroke::Ink` is a color or a paint over the node's box, for rings and dashes, along smoothed corners as well.
- **SVG**: `paint-order` for one line under an opaque fill, else passes, a mask or a clip path. **Preview**: the `<text>`s stay what is read, measured and
  selected; `<use>` copies draw the outline and, through a filter, the shadows (not `text-shadow`, which cannot take in an outline). A stroke with a paint is a path.
  A text in one color has the DOM it had.
- **Measured.** `vello_cpu` and `vello_gpu` within 1 ‰; in Chromium WebGPU and WebGL2 alike to the bit, `vello_cpu` within 4 of 255. 3,000 random designs with dressed texts,
  with and without `direct`, within 5 of 255. A layer blur over outline, shadow and painted strokes is within 4 of a Gaussian.
  `npm --prefix web run test:paints` holds the PNG against the SVG file and the preview: rings at most 0.8 % of pixels over 16/255, texts up to 9.3 %, where plain text has 3.6 %,
  because Chromium's glyphs differ at their edges and an outline has two of them.
- **Speed**, measured in turns against the base before P2 was merged, load 3 to 12. 23,500 glyphs in one color take as long as before (`pan_bench` at 16 %: 10.7 ms to
  record at best, both), and every picture of `paint_bench` is the same to the bit. It took boxing the new fields and no list per text in the layer plan: before that a
  scene node was 30 % larger and texts 2 to 4 % slower. Whole frames of a pinch over `pan_bench --sheet text` at 100 %, 3 threads, when all its texts have the look: 5.0 ms
  plain, 5.1 with a hard shadow, 6.4 with a gradient, 9.9 with an outline of 1.5 px, 11.7 with a soft shadow, 14.3 with an outline around a translucent fill. Wide outlines
  cost most to record: 3 px around glyphs of 24 px take about 10 times as long as the glyphs alone.
- **Limits.** A text has one outline; an underline has none. Greeked text has neither outline nor shadow. SVG files leave out shadows, and strokes of boxes as before.
- **Bytes.** Engine WASM (brotli q11) 1,409,332 → 1,442,945 B, + 33.6 KB; raw 6,270,542 → 6,414,284 B. `effects.md` 3,756 → 4,487 B of 6,000,
  `capabilities` 5,160 → 5,142 of 7,000, workflow 85,311 → 85,256 of 87,048.

### P13 Corner smoothing (2026-12-29)

`cornerSmoothing` 0..1 or a number token on frames, groups, rectangles, images and instances, at rest, in states and
overrides. The scene has it only when it is above 0 and a corner has a radius, so designs without it, or with 0, keep their
bytes and `sourceSceneKey`.

- **One curve**: `fagent_vector::Corners`, used by `paint-vello`, the SVG export and the desktop app's outlines. It gives the
  numbers of Figma's own export for a radius of 24 at 60 %. The tangent is continuous everywhere, the curvature only at the
  edges: at the arc Figma's curve bends 1.3 to 1.6 times as much as the arc.
- **Short edges**: the edge with the least room decides for its two corners first; what one of them cannot use, the other gets.
- **Outlines at a distance** (rings, dashes, spread) keep the angles and the easing, with the radius changed by the distance. At
  a tenth of the radius they are 0.0002 of it from a true offset at 0.6 and 0.0007 at 1; at a whole radius outside 0.003 and
  0.012, at 0.95 of it inside 0.01 and 0.025.
- **Shadows** go through the filter in exports, in the web viewer and in layered drawing. Two exceptions, against part 5: below
  50 %, where round boxes are computed as well, and in the desktop board's plans, smoothed corners count as round ones and what
  that is off by counts against the 4 of 255 that a computed blur may be off. Without it every card with a soft shadow would
  need its filter: 1,000 of them take 5 ms to record instead of 2, and 30 ms more on the GPU.
- **Speed**, 1,000 boxes on a 4K board, recorded by `vello_gpu`: fills 1.3 ms round and 1.9 smoothed, with a stroke 3.9 and 5.8,
  with a soft shadow 1.5 and 2.1; the GPU takes as long. A smoothed box is strips as a whole, a round one a rectangle where it
  is straight. Round boxes take as long as before and are the same to the bit.
- **Preview**: `corner-shape: superellipse(k)` with a radius × (1 + s²/3 + 2s⁶/3), and `k` so that the diagonal agrees. In
  Chromium at a radius of 24 the outline is 0.15 px off at 0.6 and 0.08 px at 1. The inner edge of a border and a shadow's
  spread are made by the browser with the same `k`: for a 6 px border 0.4 and 1.2 px off, for 8 px of spread 0.4 and 1.7.
- **Placeholder** of a missing image: in the smoothed shape. Without smoothing it stays a square box, as before.
- **Bytes**: a key costs 20 B per kind in `capabilities`. Phrases that repeat other documents were taken out there and in
  `props.md`, and the note on Chromium is in `effects.md`: 6,925 of 7,000, workflow 87,026 of 87,048. The next key needs the
  scopes of wave 2 first. Engine WASM (brotli q11) 1,383,422 → 1,384,467 B, + 1.0 KB; raw + 8.4 KB.

### P2 Made pictures and blur (rows 3, 4; 2026-12-29)

`effects:[{"type":"blur","radius":4}]` on every layer, vectors too, and `{"type":"backdrop-blur","radius":20}` on boxes; as
value, token, state, override and in components. A growing `[start, end]` radius is refused until P11.

- **For later recipes.** `paint-vello/src/effects.rs` lists the pictures of a scene: a recipe is a variant of `Recipe` there
  (how far it reaches) and an arm in `made/make.rs` (how it is drawn). `Shelf::put` takes premultiplied RGBA8 of any kind.
  `Encoder::under` is what a node paints below its children, also for a picture of what is behind one. An effect type is a row in
  `scene-input/src/effect_catalog.rs`, a variant in `layout/src/model/effects.rs` and its keys in `Written` there.
- **Left the contract.** 3 px per standard deviation, not 4: drawing an image adds 0.25 px² of variance, which is taken off the
  filter. Pictures in pictures are exact at any depth. The solid fills of a bar are in its picture, because two parts that end
  together at a frame's edge would need a layer as large as the frame: 32 such bars cost 2.5 to 3 ms per whole redraw before, and
  nothing measurable now. A bar with a gradient or an image as its fill still needs that layer where it ends at the edge. A backdrop
  ends at the root frame, also when that does not clip. Until its picture is there, a blurred layer is sharp. A backdrop under an opaque
  fill has no picture.
- **Accuracy.** Against a Gaussian by definition, at scales 1 to 3 and radii 2 to 60: at most 8/255; `vello_cpu` and `vello_gpu` within
  1 ‰. 6,000 random designs with effects, with and without `direct`: at most 5/255. Export bands: 2/255 in up to 16 pixels. Images
  in pictures come from halved copies: without them fine tiles were up to 21/255 off. In Chromium WebGPU, WebGL2 and `vello_cpu`
  draw the same within 3/255, also after a pan and back and with a new WebGPU device (`npm --prefix web run test:engine-effects`).
- **Speed** (M3 Pro). `pan_bench --screens 32 --bars plain|blur`, 4K, five rounds in turns, load 5 to 9: panning takes 2.3 ms per frame
  at best with blurred bars, plain ones or none; a whole redraw at fit 5.2, 5.4 and 4.8, at 100 % 2.3, 3.2 and 2.3. Rounds differ by up
  to 2 ms. A 390 × 90 bar took 0.4 (radius 40) to 2.3 ms (radius 4) once in WASM, the first picture of a page 7 to 8; measured
  at 4 px per deviation, so 3 px should be quicker.
- **Differs in the HTML preview:** a bar inside a bar shows what is behind both on the board, as in Figma, and in CSS only what its
  parent painted. The preview has no limit of 32.
- **Bytes.** Engine WASM (brotli q11) 1,384,467 → 1,409,332 B, + 24.9 KB; raw 6,166,191 → 6,270,542 B. The encoder is
  compiled once per backend now (`Painter::encode`) and effects are read as one record, which saved 11 KB. `effects.md` 3,756 B of 6,000,
  `capabilities` 5,124 → 5,160, workflow 85,225 → 85,311 of 87,048.

### P6 Type (rows 8, 14)

Built as in part 5: `fontFeatures`, `fontVariations` and `textDecoration` as an object, on text nodes, in text styles and as overrides. Text without
them keeps its measure keys, scene bytes and `sourceSceneKey`.

- **One font for everything**: `Font::typed` in `crates/text` is the face with features and axes set, for shaping, metrics, ink and outlines alike. The
  caches of shaped lines and outlines are keyed by `Setting` (`paint-vello/src/typeface.rs`); features alone share outlines.
- **Limits**: a feature takes 0..255, not 65535: a shaper keeps eight bits, so 256 would be 0. A value beyond an axis is refused with its range, not
  clamped, so that the design says what is drawn. Imports record the axes of a font; fonts imported before get them when a project is read, as
  sizes of images do. `FONT_AXIS_MISSING` is the refusal, and a diagnostic of the scene where the axes are not known.
- **Overrides** take both keys, like `letterSpacing`. What chooses the font stays with the master.
- **`skipInk`**: the measurer finds the ink in the way and lines carry it as `gaps`, so every painter draws the same without outlines of its own. They
  cost 78 KB of WASM (brotli); the scene module that only Canvas2D uses is built without (feature `gaps` of `crates/text`).
- **Left the contract**: the preview draws rects and paths instead of `text-decoration`, which on SVG text takes the color of the text and skips ink
  unasked. `offset` and `skipInk: true` are refused on a strike-through, where CSS ignores them.
- **Against Chromium's CSS** (`decoration.rs` has its numbers): with a set thickness solid, double and square dots are the same pixels, dashes,
  round dots and waves within 4 to 13 % of their ink, which is antialiasing. A wave of 1 px has 36 % more ink, because Skia draws it as a hairline. Not
  the same: a set thickness is not rounded to whole px; with the automatic one at 16 px (1.6 px) the second of a double line lies 1 px higher and dots
  and dashes are 2 px thick; waves end across their line, not upright.
- **Exports above scale 1**: `decoration::marks` gets the top of a line from the `Placement` of its glyphs, so every style moves with them.
- **Pictures**: `npm --prefix web run test:type` holds a server's PNG against its SVG file and the preview for 37 texts, some with paints, outlines and
  shadows: at most 6.6 % of a node's pixels over 16/255, plain text has 3.6 %. Lines are as wide in Chromium as measured, within 0.1 px, for each axis
  and feature.
- **Speed**: `paint_bench` in 10 turns at a load of 4 to 8: the same pixels, medians up to 1 % above the base (layout of 57 frames 264.5 → 267.1 ms), as
  where nothing changed (rasterizing, 0.7 %), and reading and resolving a project 0.03 and 0.02 ms (3 %). The rare fields of a scene node are boxed: it
  has 664 bytes, 8 less than before.
- **Bytes.** Engine WASM (brotli q11) 1,442,116 → 1,470,162 B, + 28.0 KB; raw 6,416,508 → 6,584,222 B. Scene module 737,781 → 749,920 B. `effects.md`
  4,487 → 5,640 B of 6,000: the next package has to make room. A context leaves out the `axes` of its fonts, `list_fonts` has them.

### P4 Blend and lists (rows 6, 10, 16; 2026-12-29)

`"blendMode":"multiply"` on every layer; `"fill":["#ffffff",{"type":"linear","stops":[…],"opacity":0.4,"blendMode":"screen"}]` on boxes
and vectors; `{"y":6,"blur":12,"color":"#0008","blendMode":"multiply","showBehind":true}` in `shadow`. As value, style (lists), state,
override and in components. Names in other spellings and Figma's own (`Plus darker`, `Pass through`) are refused with what to write.

- **Groups.** `paint-vello/src/blend.rs::isolates` is the one answer to "is this node a group": a mode, an opacity below 1, a layer blur. The
  root is always one, a frame that only clips never. The pictures of backdrops ask it too. An effect, mask or turn that makes a node one
  picture belongs in there.
- **More than the design asked.** A box that clips and has a fill which hides everything keeps its one layer, with its fills in it: what
  blends in it meets those and nothing around has to know. So a white frame needs no layer of its own size for a card that blends. In a frame
  that has to stay open, what does not blend is cut together, from one blending node to the next, for clean edges.
- **`direct`.** A mode can turn a difference of 2/255 into any other, so the plan draws what is below, or in, something that blends exactly
  as the layers do (`direct/exact.rs`), and saves layers in the rest of the scene.
- **Left the contract.** A text keeps **one** paint: its glyphs would be filled once per paint, its outside outline is cut by one alpha, and
  greeked text, preview and SVG each need the same; a list is refused with that reason. A list is refused in a list, in a stroke and in a
  `fill` animation. `showBehind` is refused on inset shadows and on text. In the preview it is an element of its own with `filter: blur()`,
  because `drop-shadow` has no spread and follows the content.
- **Accuracy.** Every mode against the CSS formulas on colors with alpha: at most 3.2/255, `vello_cpu` and `vello_gpu` within 3/255 there and
  8/255 on a sheet of everything. 14,000 random designs with modes, `direct` against layered: at most 7/255. Export bands: 2/255 in up to 16 pixels. PNG, SVG file and preview in
  Chromium, 34 cells with every mode, lists, shadows and states: at most 0.32 % of a cell's pixels differ by more than 16/255, 3.5 and
  6.8 % for two texts, at their edges (`web/tests/blend-smoke.mjs`).
- **Without the new keys** 600 random designs, four ways each, give the same calls to Vello, the same counts and the same pixels as before,
  and 400 layouts the same scene bytes and `sourceSceneKey`.
- **Differs in the HTML preview:** what blends in a bar with `backdrop-blur` meets that bar alone, on the board also the blurred picture
  behind it, since a `backdrop-filter` makes a group in CSS. SVG files have no shadows of boxes, so none that blend.
- **Speed** (M3 Pro). `paint_bench` without blend modes: the same pixels, no time more than 1.1 % above the base, but for preparing
  1,980 vectors or texts, 0.07 and 0.01 ms more, once. `pan_bench --screens 200 --bars plain|blend|badge`, 4K, best of three rounds at a load of 5: panning takes 3 ms per
  frame with 200 blended nodes or with none. A whole redraw takes 6.8 ms at fit and 5.0 at 100 %; with a bar in every screen that blends
  with all below it 8.0 and 8.9, of which 3 ms are the GPU's, as the screen is one layer; with a badge that blends with a card 6.7 and 7.5.
- **Bytes.** Engine WASM (brotli q11) 1,470,162 → 1,495,211 B, + 25.0 KB; raw 6,584,222 → 6,714,270 B. Scene module 749,920 → 756,132 B.
  `effects.md` 3,950 → 4,386 B of 6,000, `props.md` 8,544 → 8,655 of 9,000, `tools/list` 32,225 of 32,768.

### P5 What vectors and dashes lack (row 15, paints and shadows of vectors; 2026-12-29)

`"stroke":{"color":{"type":"linear","stops":[…]},"width":2,"join":"miter","miterLimit":10,"dash":[4,2,1,2],"dashOffset":3}` and
`"shadow":[{"y":2,"blur":4,"color":"#0006","blendMode":"multiply"}]` on a vector, `"stroke":{"color":"#111","dash":[12,8,0.01,8],"dashOffset":5,"cap":"round"}`
on a box; as value, state, override and in components.

- **One shadow for glyphs and paths** (`paint-vello/src/shadow/cast.rs`): whatever implements `Cast` (fill it in one color; may its parts
  overlap; its outlines) gets the filter, the rows for blurs that are too wide (`shadow/rows.rs`, before in `text/wide.rs`), the area and
  the layers. `SceneNode::cast_shadows` are the shadows of either kind; culling, plans, bands, blend modes and pictures ask only that.
- **One pattern** (`fagent_vector::Dashes`) for rings and paths: it knows the offset, the share that is covered when there is no work left for
  single dashes, and which lines share an outline. A box draws caps as discs and squares, cut by its ring.
- **Scenes**: a box has the first pair in `dash`, all lengths in `dashes`, `dashOffset`, `cap`, the last three only with a longer pattern, an
  offset or a cap; a vector, which Canvas2D does not draw, all in `dash`. `vector.stroke.color` may be a paint, `vector.shadow` never is the `shadow` of a box.
- **Left the design.** A `cap` needs a `dash` to do anything; no length may be 0, so dots are `[0.01, 6]`. `miterLimit` is 1..100. A
  square cap on a bent ring is cut along the ring, so it is a little wider outside than inside. The preview draws every such ring as a
  path, none as `dotted`. One pair of lengths is still a solid line on Canvas2D without a diagnostic, as before, so that the scenes of
  designs keep their bytes. SVG files that are read in still take two lengths and no offset ([Task 61](61-vector-node.md)).
- **Found in P4**: a box or vector whose fills blend only with one another, with a shadow that blends with what is behind it, did not have that
  drawn exactly by `direct` (`direct/exact.rs`).
- **Accuracy.** Shadows of the icons of Task 61 against a Gaussian of their alpha: within 1.0/255 at a deviation of 2 px and 1.3 at 4. Dashes against
  a walk along the line that does not use the code: every pixel that is further than an edge from a dash or a gap is right. `vello_cpu` and
  `vello_gpu` within 3/255. 4,000 random designs with all of it and 4,000 with blend modes, a third of
  them with all of it, `direct` against layered: at most 5/255.
- **Pictures** (`web/tests/stroke-looks-smoke.mjs`, 42 cells): the SVG file and the preview have at most 1.0 % of a vector's pixels
  further than 16/255 from the PNG, boxes in the preview 1.7 %. Chromium cuts a strip of a px or so off some strokes with an image, by where on
  the page they are; the same path alone elsewhere is whole.
- **Without the new keys** 2,870 random designs of the other packages have the same scene bytes, counts and pixels as before.
- **Speed**: `paint_bench` and `--sheets` in 8 turns each at a load of 6: the same pixels, the best times within 1.1 % of the base, but for
  preparing sheets of 1,980 nodes, 0.01 to 0.03 ms more. 200 equal icons have one outline, with dashes, offsets and shadows as well.
- **Bytes.** Engine WASM (brotli q11) 1,494,286 → 1,505,468 B, + 11.2 KB; raw 6,714,078 → 6,783,139 B. Scene module 756,013 → 759,447 B.
  `effects.md` 4,386 → 4,771 B of 6,000, `props.md` 8,655 → 8,710 of 9,000, `capabilities` 5,336 of 7,000.

### P10 Made textures (rows 18, 24, 29 and the presets of 27; 2026-12-29)

The paints `noise`, `pattern` and `mesh`, on boxes, vectors, texts and strokes, and the effects `texture`, `halftone` and `dither`, on
every layer; as value, style, token, state, override and in components. Keys, limits and formulas are in `docs/CONTRACT.md`, "Paints" and "Effects".

- **Where.** `paint-vello/src/effects.rs` finds the pictures, one per paint and frame however many nodes have it; `made/drawn.rs` draws noise
  and meshes, `made/texture.rs` and `made/screen.rs` the effects, each a step over the pixels of one picture. An effect is a `Step` there, a variant in
  `layout/src/model/effects.rs` and a row of the catalog. `paint::Images` is what brushes find pictures in.
- **Decided.** Several effects of a node work in the order of the list, like a CSS `filter`. `texture` is the noise that SVG prescribes for
  `feTurbulence`, so preview and SVG files have the same edges as the board. `halftone` and `dither` keep the alpha of the layer. The colors of a mesh are
  weighted by `1 / (d² + 0.04)²`. A repeated node counts without its own `opacity`: with 0 it is seen in its patterns alone.
- **Left the contract.** `visible: false` cannot be repeated: such a node has no layout, so the pattern paints nothing and says `PATTERN_EMPTY`. Noise repeats after 64 to 256
  grains instead of 128 px. Pictures with edges come with halves of themselves, or they would flicker and lose their mean color when zoomed out: a third more
  memory. All of one frame have at most 32 Mpx together. A deleted or moved node is refused while a pattern needs it, like a component with
  instances. A style with a pattern serves one root frame, so `duplicate_subtree` of a frame that uses one is refused.
- **References.** `nodeId` is the reference `node:<id>`. Which node it may be is checked per root frame with its instances expanded, only where a batch touched one and only in
  projects with a pattern. An export of one node takes the repeated ones along as roots with opacity 0.
- **Preview.** `GET /api/v1/jobs/:id/pictures` has tiles, meshes and dotted nodes as data URIs, drawn when asked for; a design without them never asks.
- **Measured.** `vello_cpu` and `vello_gpu` within 1 ‰, WebGPU and WebGL2 in Chromium alike to the bit. Tiles have no seam at scales 0.31 to 3.3 and in export bands. All pictures have the
  same bytes natively and in WASM, checked for ten of them. 574 random designs with and without `direct`: at most 4 of 255. `npm --prefix web run test:paints` holds the PNG against the
  SVG file and the preview: paints within 0.6 % of a node's pixels over 16/255 (texts up to 4.6, as with other paints), textures up to 10 %, because a browser takes the nearest pixel where Vello blends.
- **Time and memory of a picture**, once, natively and in WASM (M3 Pro, load 5 to 9): noise 2 and 2 ms at 1 px (1.4 MB), 7 and 7 at 4 px (5.3 MB); a mesh 0.7 and 0.9 (0.3 MB); a tile of 24 px 0.1 and 0.2; on 500 × 500 px
  (5.3 MB) a dither 15 and 24, a halftone 28 and 43, a texture 20 and 24 where most of the layer has one color, else 53 and 81. The web engine draws in a worker, the desktop app stands still for as long.
- **Limits.** Dots and squares as large as the device pixels they are seen in make a moiré, as in every viewer. SVG files leave out `halftone` and `dither`. In the preview a hovered child
  of a dotted node looks as at rest.
- **Without the new kinds** 1,200 random designs with every older paint, mode and blur have the same layout input and content basis as before, and the 900 of them
  without text the same scene bytes and pixels, layered and `direct`. `paint_bench`: the same nine pictures, drawing and export within 2.5 % of the base either way; preparing 1,980 nodes takes
  0.02 to 0.05 ms more, once.
- **Bytes.** Engine WASM (brotli q11) 1,495,211 → 1,523,106 B, + 27.9 KB; raw 6,714,270 → 6,870,951 B. Scene module 756,132 → 765,689 B.
  `effects.md` 4,386 → 4,879 B of 6,000, `props.md` 8,655 → 8,677 of 9,000, `tools/list` as before.

### P7 Masks and image adjustments (rows 11, 17; 2026-12-29)

`"mask":{"type":"linear","stops":[[0.8,"#000"],[1,"#0000"]]}` on every layer, `"isMask":true` or `"luminance"` on a layer that masks its
later siblings, `"adjust":{"exposure":0.25,"saturation":-1}` on image nodes and in `image` paints. As value, with tokens, as override and in components.

- **Masks.** `paint-vello/src/mask.rs` explains them. A mask and the siblings behind it are one entry of `Prepared::children`, at the index of
  the mask, so culling, stand-ins, child groups, pictures and plans need nothing of their own; `Prepared::below` and `before` say what is in a
  node, and `encode/masked.rs` has the `DestIn` layer. A node with a `mask` is in `blend::isolates`. An opaque box masks as a clip layer.
- **Luminance** without a picture where that is the same: a single fill, also a gradient, is drawn in white with its luminance as alpha, and what is white
  all over by its alpha. Other masks are made pictures of 2 pixels per px, soft along their edges beyond 200 %.
- **Decided.** A hidden mask is none, also for the mask before it; Figma's help does not say, and it could not be tried in Figma. A mask without its image is its
  placeholder's box and hides nothing there. A `mask` ends at the corners of its box, as in CSS, not only at its sides. `"none"` takes away
  the mask of a component.
- **Left the contract.** Child groups work with masks. `MASK_IN_LAYOUT` is said by `get_design_context`, beside `EFFECT_HIDDEN`. In the preview browsers
  draw no HTML in an SVG `<mask>`: the boxes of a mask are paths there, without inset shadows, and its own states and animations do not play.
- **Adjusted images** are images of their own, named by asset and sliders (`fagent_layout::image_key`), changed once after decoding. The
  engine keeps the pixels of every image in WASM already, so nothing special was needed there; values that no frame has any more are
  dropped. Formulas: `layout/src/model/adjust.rs`, their own, as Figma publishes none. `fixtures/adjust.json` holds Rust and the preview together.
- **Accuracy.** Content × mask, drawn apart: at most 2.4/255 layered and 3.1 with `direct`; `vello_cpu` and `vello_gpu` within 5/255. 6,000 random designs with masks,
  `direct` against layered: at most 5/255. Export bands: 1/255 in 2 pixels. In Chromium WebGPU and WebGL2 alike to the bit, `vello_cpu` within
  8/255. Adjusted pixels are the same to the bit in exports and as the desktop decodes them; preview and SVG files within 2/255, 3 on a few
  translucent pixels. PNG, SVG file and preview: `web/tests/mask-smoke.mjs`, `adjust-smoke.mjs`.
- **Without the new keys** 600 random designs, four ways each, give the same calls to Vello and the same counts as before, and 400 scenes the same
  bytes and `sourceSceneKey`.
- **Speed** (M3 Pro). `pan_bench --sheet cards|fade|shape|soft --zoom 1`: 200 cards that fill a 4K board, plain, fading, or each behind an opaque or a fading
  sibling. Best of six rounds in turns, load 3 to 6: panning 2.3, 2.8, 3.7 and 2.6 ms per frame, less apart than the rounds are; a whole
  redraw 4.5, 6.6, 7.2 and 7.3 ms, of which 1 to 2 more are the GPU's.
- **Bytes.** Engine WASM (brotli q11) 1,494,286 → 1,520,009 B, + 25.7 KB, half of it for masks; raw 6,714,078 → 6,847,962 B. Scene module 756,013 → 760,567 B.
  `effects.md` 4,386 → 4,782 B of 6,000, `props.md` 8,655 → 8,683 of 9,000, `instances.md` 3,917 of 4,000, `tools/list` as before.

### P5, P10 and P7 together (2026-12-29)

- **Pictures and masks.** The luminance of a mask is a picture as fine as the others, with halves of itself, and has one for each tile it is in
  (`Effects::mask`). A mask with a made paint, a shadow of its paths or an effect other than a blur needs that picture; a single color or gradient still needs none.
- **Decided.** A pattern of a node with `isMask` is refused: a mask is not drawn itself. `mask` stays a color, a gradient or an image; a noise or a
  pattern masks as the fill of a layer with `isMask`.
- **SVG.** The filter of a `texture` begins at the corner of its node, so a mask is a group around that. **Preview.** A mask draws a node with a
  `halftone` or a `dither` as its picture, and the shadows of its paths.
- **Checked.** 574 random designs with every look at once, `direct` against layered: at most 4/255. Noise, pattern, mesh, texture and an icon
  with a shadow as masks, over a pattern with a mask in it, against content × mask computed apart: 2.5/255, 4 with `direct`; `npm --prefix web run test:paints` holds the PNG against
  SVG file and preview for the same. WebGPU and WebGL2 alike to the bit, `vello_cpu` within 8/255.
- **Bytes.** Engine WASM (brotli q11) 1,559,219 B, raw 7,067,171 B: + 64.9 KB for the three.

### P11 Glass and growing blur (rows 20, 21; 2026-12-29)

`{"type":"backdrop-blur","radius":[20,0]}` and `{"type":"blur","radius":[0,12],"angle":90}` grow across the box of a node, `{"type":"glass"}` is a pane of
glass on a box; as value, token (lengths and plain numbers), state, override and in components. Keys, defaults and formulas are in `docs/CONTRACT.md`, "Effects".

- **Growing blurs** (`paint-vello/src/made/growing.rs`) are **one picture**, not 5 through gradient masks. Every pixel is mixed from the two of a few even blurs next to it,
  each twice as wide as the one before and made only where it is needed. How it is mixed matters more than how many there are: linear in the deviation is
  twice as good on text as linear in the variance, and no worse on photos. A backdrop is empty where its radius is 0, so the board itself is seen there, sharp at any zoom.
- **Glass** (`made/glass.rs`): what is behind the box, blurred, looked up further inside near the outline; five places of a spectrum where it is dispersed; a lit line
  along the round or smoothed outline. The bend has corners of at least `depth`, or a wide edge would have creases. Without frost the middle is empty and sharp.
- **Left the contract.** `splay` spreads the light, as Figma's help says, and does not bend. Defaults are ours, as Figma names none: frost 3, `refraction` 0.8, `depth` 20,
  `dispersion` 0.3, light 0.8 from the top left, `splay` 0.2. A little shade where no light falls gives a pane on white an outline. Fills lie over the light. Glass at 0 has no
  picture at all. Even radii `[r, r]` are `r` in the scene.
- **Next to Figma and Apple.** The same names and parts as Figma's, without its formulas, which are not published. Apple's glass also changes its tint and the color of what is on it
  with the ground, casts a shadow and moves; here an author adds `fill` and `shadow`.
- **Accuracy.** Against a Gaussian of changing width by definition: at most 2.4/255 on a smooth photo, with steps between lines within 1.8; on text and hard edges 11/255, and 22 where the
  radius is below 1 px. `vello_cpu` and `vello_gpu` within 4/255. 2,000 random designs, `direct` against layered: at most 5/255. Export bands 2/255 in up to 16 pixels.
  In Chromium WebGPU and WebGL2 alike to the bit, `vello_cpu` within 7/255.
- **Without the new keys** 1,200 random designs with every older look have the same scene, counts and pixels as before, layered and `direct`.
- **HTML preview** (`preview/backdrop.ts`): a growing backdrop is a stack of `backdrop-filter`s with masks, a growing layer one SVG filter; at most 6 % of a cell's pixels over 16/255, of
  which 3.6 are the glyphs of Chromium. Glass is a blur with inset shadows for the light, and what is at its edge is not bent: up to 20 % of the pixels of a cell with text. An SVG
  filter in `backdrop-filter` could bend it in Chromium, but is documented as working there alone (not tried elsewhere), so neither the preview nor the document proposes it.
- **Time of a picture**, once, natively and in WASM (M3 Pro, load 4 to 9), 390 × 90 px: glass 4.5 and 8.7 ms, a backdrop that grows from 0 to 20 4.2 and 7.5, a layer that does 8.1 and 13, as
  it is 512 × 212 px with what is around it. The largest, 1 Mpx: glass 25 and 50, growing 29 and 41: the desktop app holds up one frame for that long, where a texture takes up to 53.
  Memory 0.75 MB for a bar, 5.2 for the largest. `pan_bench --screens 32 --bars plain|blur|glass`: panning takes as long with either.
- **Bytes.** Engine WASM (brotli q11) 1,559,219 → 1,572,020 B, + 12.8 KB; raw 7,067,171 → 7,125,289 B. Scene module + 1.0 KB. `effects.md` 4,853 → 5,668 B of 6,000.

### P8 Turns and copies (rows 12, 32; 2026-12-29)

`"rotate":-12.5` and `"flip":"x"` on every layer but a page and what stands on one, `"repeat":{"type":"linear","count":5,"offset":[24,0]}` or
`{"type":"radial","count":12,"center":[0.5,2.5]}` on frames and groups. As value, with tokens, as override, on instances and in components.

- **How.** Every node keeps the coordinates of layout, and the encoder's camera takes the way to where it is seen (`paint-vello/src/turns.rs`, `encode/turn.rs`).
  What others ask of a node (extent, stand-in, child group) is the box around it in its parent. `bounds` stay those of layout; `NodeBounds.quad`
  and `engine-wasm/src/spaces.rs` have what is seen, for hits, outlines and the camera's aim.
- **With the other packages.** A turned or repeated node is one part for the clips around it and for the plans of `direct`, which keep all layers in it, and a
  group for blend modes, as in CSS. The picture of a layer effect is made upright and drawn turned, a backdrop's in the space of its bar with what is behind
  it turned back, mirrored at the edges of the root frame. A pattern repeats the upright node. Bands of an export hold a shadow wherever it is seen.
- **Decided.** First `flip`, then `rotate`, about the middle of the box, as CSS `scale` and `rotate`; quarter turns are exact. `count` counts the node itself; `angle` is the
  step from one copy to the next, 360 / `count` without it. `repeat` is one value, `"none"` takes a component's away. An export of a node is upright and once.
- **Limits.** The repeats of a root frame paint at most 2,000 nodes more than it has, repeats in repeats multiplied and components expanded; a commit
  checks it. Nothing in a repeated node may have an effect on what is behind it: every copy would need a picture of its own.
- **Left the contract.** Interaction states take none of the three. `web/src/canvasHitTest.ts` is as it was: Canvas2D draws turned nodes upright, and a hit has to be what it
  draws. `get_design_context` has no new advisory; the measured `TEXT_CLIPPED_BY_ANCESTOR` and `TEXT_CONTENT_OUTSIDE_BOX` look at a text where it is seen instead.
- **Desktop app and viewer.** The outline follows the turned sides; the measured lines go to the box around it and have its distances, the badge has the
  size that was given; "Computed bounds" stay those of layout, with the place that is seen below them.
- **Preview.** A copy is an element that neither the pointer nor a query finds; the states and animations of what is in a repeated node play in the node
  alone. A turned copy is a group in CSS, so what blends in it does not meet the copies before it, as it does on the board.
- **Measured.** `vello_cpu` and `vello_gpu` within 1 ‰. Turned bars against what is behind them, computed apart: at most 4/255; blurs 4.3/255. 7,148 random designs, turned
  ones among them, `direct` against layered: at most 4/255. A turned design against the same under a turned camera: 2/255. Text at 90° and mirrored has the pixels of the upright one.
  In Chromium a click on any pixel of a turned node finds it, on WebGPU and `vello_cpu` (`npm --prefix web run test:engine-turns`). PNG, SVG file and preview: `web/tests/turns-smoke.mjs`.
- **Without the new keys** 900 random designs, layered and `direct`, have the same pixels and counts as before, 1,500 others the same scene
  bytes and frame keys, and `paint_bench` the same nine pictures. Two builds in turns (M3 Pro,
  load 8 to 12): a board of 7,250 nodes at Fit takes 6.65 and 6.69 ms, best of 210, its walk without paints 1.11 and 1.14; sheets are drawn and 57 frames exported in the same time to 1 %, medians of ten rounds.
- **Bytes.** Engine WASM (brotli q11) 1,559,219 → 1,580,205 B, + 21.0 KB; raw 7,067,171 → 7,213,646 B. Scene module 773,939 → 778,491 B. `shape.md` 1,268 → 2,499 B of 4,000,
  `props.md` 8,813 of 9,000, `instances.md` 3,963 of 4,000, `tools/list` as before.
- **With glass and growing blurs** (P11): a pane turned by a quarter or a half or mirrored has the pixels of the upright one over the ground turned back, to 1/255, over the edges of
  the frame too; a tilted one at a corner of the frame has no hole. The light of a glass turns with it, as shadows do. A `repeat` refuses glass.

### P9 After vectors (rows 23, 30, 31; 2026-12-29)

`"path":[{"d":"M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z"},{"d":"M8 8h8v8H8z","op":"subtract"}]` and `"stroke":{"color":"#111","width":3,"taper":[1,0]}` on vectors,
`"textPath":{"path":"M0 100A100 100 0 0 1 200 100"}` on texts. As value, in components, the taper also in states, entries and overrides.

- **Joined shapes.** `fagent_vector::join::steps` finds what a fill rule covers as well: a hole in a convex outline, shapes beside or in each other, even-odd
  shapes that exclude, outlines that run the same way. That is one outline like any other, on the board and in SVG files, and needs no layer; nor do shapes that only add up
  under a fill that hides what is below. Every other shape is `paint-vello/src/vector/boolean.rs`: a layer that ends around the shape, one more for each run of the other
  operations, one for a paint. **`SrcIn` and `DestOut` cost as much as the layer around them is large**: 200 such icons on a 4K sheet took `vello_cpu`
  1.5 s in a layer as large as the sheet, and take 17 ms in one with a clip (`Painter::push_faint_clip_layer`).
- **Tapers** are one polygon for each subpath (`crates/vector/src/taper.rs`) from the lines that coarse strokes use, within the same budgets. With the same share at both ends
  it is a stroke of that width.
- **Text along a path** is turned outlines (`paint-vello/src/text_path.rs`), kept with the shaped line, so paints, outlines, shadows, clips and plans take it as any
  text. Its baseline is never rounded, at no scale. Layout finds where the line begins and the bounds of the path, for all renderers.
- **Decided.** An entry of a joined shape has no paint, the vector and its states no stroke; the first entry has no operation but `union`. `taper` is the width at the
  ends, not how far they thin out; `[0,0]` is refused, `[1,1]` is even. A `textPath` has at most 2 KiB, because reads show it whole, and no underline. It stays with the master of a component.
- **Left the contract.** The preview gets the outlines of tapers from the server (`outlines` of `/jobs/:id/pictures`) instead of a second implementation. `exclude` is
  `mix-blend-mode: difference` in the `<mask>`: masks alone would be drawn twice for each one before.
- **Accuracy.** Every operation against the coverage of its shapes, found by looking at 144 places of every pixel: at most 17/255, on few pixels over 10, which is how far Vello's outlines of
  curves are off anyway. `vello_cpu` and `vello_gpu` within 1 ‰, WebGPU and WebGL2 in Chromium alike to the bit. On a straight path a text is the same as without one within 2/255. 6,000 random designs with all of it,
  half of them with every other look, `direct` against layered: at most 5/255. PNG, SVG file and preview (`web/tests/after-vectors-smoke.mjs`, 43 cells): at most 1.0 % of
  a vector's pixels over 16/255, texts up to 4.0, as on a line.
- **Speed** (M3 Pro). `pan_bench --sheet hole|joined|taper|curve|cards --zoom 1`, 200 nodes of 88 px on every sheet, 4K, the better of two rounds in turns, others at work on the machine
  (load 9 to 20): a whole redraw while pinching at 100 % takes 3.1 ms (p95 4.9) for shapes that a fill rule makes, 4.3 (7.4) for those in layers, 3.5 (5.3) for tapers, 3.1 (4.8) for words on an arc;
  200 cards 4.0 (6.0). 200 equal ones share one outline.
- **Bytes.** Engine WASM (brotli q11) 1,559,219 → 1,588,774 B, + 29.6 KB; raw 7,067,171 → 7,219,036 B. Scene module 773,939 → 778,742 B. `shape.md` 1,268 → 2,149 B of 4,000,
  `type.md` 1,949 → 2,616 of 3,000, `props.md` 8,785 → 8,809 of 9,000, `capabilities` 5,458 of 7,000, workflow 86,204 of 87,048.
- **Limits.** An image as the fill of a text ends at the box in SVG files and in the preview, while on the board its edge goes on, which shows more often along a path. SVG files have no
  shadows of texts, as before. Where two edges lie on one another, layers leave a faint line.
- **Without the new keys** 2,870 random designs of the other packages have the same scene bytes, counts and pixels as before.

### All packages together (2026-12-29)

- **Layers end where their contents do.** On `vello_cpu` a layer that a mask or a blend mode works on costs as much as the picture is large, unless it has an end. An export of 200 cards of 170 × 190 px at 3840 × 2160 took, before
  and after they have one (`Encoder::around`), with a `mask` 1,592 and 29 ms, behind a sibling 1,397 and 22, with `multiply` 347 and 29, `hue` 824 and 57, a shadow that blends 494 and 112; plain cards take 17.
- **Checked.** Joined shapes, tapers and words on a path as masks by alpha and by luminance, over patterns, meshes and textures: as content × mask computed apart. The same, glass and growing blurs, turned by a quarter, a half and
  mirrored, in the middle and over two edges of the frame: at most 6/255 from the upright picture. 574 random designs with every look of all packages at once, `direct` against layered: at most 4/255.
- **Against `main`** (`paint_bench`, 5 runs, the better of two rounds in turns, M3 Pro): a board of older looks has the same pictures to the byte and is drawn and exported in the same time (+ 0.0 to 0.2 %). What is done once
  before that takes a little longer: frame keys 30.8 instead of 28.8 ms, all frames computed 158 instead of 154, the calls of a whole board at Fit 5.4 instead of 5.1.
- **Bytes.** Engine WASM (brotli q11) 1,376,264 B at the start of the task, 1,621,384 now, + 245 KB for everything; raw 7,422,952 B. Scene module 788,903 B. No cap was raised; `shape.md` and `type.md` are new documents.
