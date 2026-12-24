# Visual effects gap — what FAgent lacks and what is worth adding

**Date:** 2026-11-30. **Base:** `main` at `bc4a15a`. **Kind:** research only; no product code changed, no experiment run.
Every capability claim below was read from the repository or from the crate sources of `vello_gpu` 0.4.0,
`vello_cpu` 0.4.0, `vello_common` 0.4.0, `vello_gpu_shaders` 0.4.0, `glifo` 0.5.0, `peniko` 0.6.1 and `kurbo` 0.13.1 in
the local cargo registry. Crate paths are written relative to the registry source root (for example
`vello_gpu-0.4.0/src/scene.rs:851`); repository paths are relative to the repository root. Line numbers are those of the
versions above and of `bc4a15a`.

The question: which visual effects FAgent is still missing and should add, and which advanced effects are worth adding.
Features are described generically, as mainstream design tools and CSS/SVG expose them.

## 1. Summary

FAgent's paint model is deliberately small: one `fill` (solid, linear or radial gradient), group `opacity`, `clip`,
`radius`, box `stroke` (per-side, aligned, dashed), up to 8 CSS-like `shadow` layers, image `fit`/`crop`, and
`animations`/`states` that only the DOM preview plays (`crates/scene-input/src/props_catalog.rs:134-147`). The props
document tells agents that blur, conic gradients and gradient or shadow on text are not supported
(`crates/server/src/props_doc.rs:65`). The GPU research of 2026-11 avoided blends, masks and filters on purpose because
that is where `vello_gpu` 0.4 panics (`docs/VELLO-GPU-RENDERER-RESEARCH.md:15-16,78`).

That choice no longer blocks most effects: `vello_gpu` 0.4 renders blend **layers** (all separable and non-separable
mix modes), Gaussian blur filter layers, sweep gradients (behind a feature flag), gradient and stroked glyph runs and
variable-font coordinates, with the same API in `vello_cpu`. What it still cannot do is mask layers, per-draw
destructive blends, colour-matrix filters, turbulence, displacement and backdrop sampling.

**Top 5 missing basics (ranked):**

| # | Effect | Effort | Why first |
| --- | --- | --- | --- |
| 1 | Layer blend modes (`blend` on any node: multiply, screen, overlay, … 16 modes) | S–M | Native `push_blend_layer` on both Vello backends; unlocks tint, overlay and grain recipes. |
| 2 | Layer blur (`blur` on any node) | M | Native Gaussian filter layer, already used for shadows; the most asked-for missing effect. |
| 3 | Backdrop blur (`backdrop` on box kinds) = Task 40 phase 1 | M–L | Frosted panels, sheets and nav bars are standard UI; needs a re-encode or intermediate-target strategy. |
| 4 | Conic (angular) gradient fill | S | Native once the `gradient_sweep` feature is on; rings, pie charts, colour wheels. |
| 5 | Text paint: gradient fill, text shadow, text stroke | M | Native glyph-run paint and stroke; today text is solid only and agents are told to wrap text in a frame. |

**Top 3 advanced effects worth it:**

| # | Effect | Effort | Notes |
| --- | --- | --- | --- |
| 1 | Liquid glass / refraction (`glass`) = Task 40 phases 2–3 | L | Needs a custom shader pass outside Vello and a CPU mirror; depends on #3 above. |
| 2 | Gradient alpha masks (fade-out edges, image masks) | M | No mask layer on the GPU; a `DestIn` compose layer gives the same result; needs a spike to confirm. |
| 3 | Noise / grain texture fill | M | No turbulence filter; a generated tile drawn as a repeating image under a blend layer; after #1 and image fills. |

**Cross-cutting decisions proposed (section 6):** new effects render on the Vello paths only and report an explicit
diagnostic elsewhere (the frozen Chromium/Canvas2D export worker, SVG); layer-level blends only (never per-draw
destructive modes on the GPU); a per-frame budget for blur/blend layers with a graceful fallback; every new prop pays its
discovery bytes against the existing caps; blur widens culling extents and LOD stand-ins drop it.

## 2. Render paths and how to read this report

| Path | What it is | Status for new effects |
| --- | --- | --- |
| **GPU** | Vello viewer: `crates/engine-wasm` (WebGPU, WebGL2 fallback) calling the shared encoder `crates/paint-vello/src/encode.rs` | Main target. |
| **CPU** | `vello_cpu` PNG export through the same encoder with fixed options (`crates/paint-vello/src/export.rs:4,19-23`) | Main target; parity reference for GPU. |
| **C2D** | Canvas2D painter in `renderer/`, used by the viewer fallback (`?renderer=canvas2d`, `web/src/engine/flag.ts`) and by the Chromium/Playwright export worker (`worker/`, `crates/server/src/backend.rs:5-9`) | Still the **default export backend**, but frozen: "do not extend it with new features" (`docs/REJECTED-APPROACHES.md`, "Still in use, being phased out"). |
| **SVG** | Rust SVG exporter (`crates/server/src/svg/`, `crates/server/src/jobs/export_svg.rs`) | Already omits shadow and stroke with diagnostics (`export_svg.rs:96-108`). |
| **DOM** | HTML prototype preview (`web/src/preview/`) | The only path that plays animations and states; maps paint to CSS. |
| **Design context** | CSS mapping given to agents implementing a frame (`props_doc.rs:64`) | Every new prop needs a CSS mapping or a "no CSS equivalent" advisory. |

Marks: **S** supported, **P** partial, **U** unsupported. Unsupported keys are rejected at validation with a "did you
mean" hint, never silently ignored (`crates/scene-input/src/validate/prop_keys.rs:25-37`); effect-like names are catalog
aliases that only steer that hint to an existing key, not accepted synonyms (`effects`/`dropShadow`/`innerShadow` → `shadow`, `gradient`/`backgroundImage` → `fill`,
`clipsContent` → `clip`; `props_catalog.rs:134,136,139`). Node kinds are page, frame, group, rectangle, text, image and
instance (`props_catalog.rs:174-182`): there are no vector, ellipse or path nodes.

## 3. Inventory: what exists today

### 3.1 Fills

| Effect | Model | GPU / CPU | C2D | SVG | DOM |
| --- | --- | --- | --- | --- | --- |
| Solid | hex, `transparent`, colour token, fill style (`props_catalog.rs:134`; `crates/layout/src/model/fill.rs:42-46`) | S (`crates/paint-vello/src/color.rs:13-32`) | S (`renderer/fill.ts:41`) | S (`svg/markup.rs:34-46`) | S (`web/src/preview/paintStyle.ts:20-27`) |
| Linear gradient | `{type:"linear", angle?, stops}`, 2..16 stops (`fill.rs:49-54,106-110`) | S, premultiplied interpolation (`color.rs:1-2,107-120`) | S (`fill.ts:10-28,45`) | S (`svg/paint.rs:25`) | S (`paintStyle.ts:29-31`) |
| Radial gradient | `{type:"radial", center?, radius?}` (`fill.rs:55-61`) | S (`color.rs:121-150`) | S (`fill.ts:35-37`) | S (`svg/paint.rs:39`) | S (`paintStyle.ts:32-34`) |
| Conic / angular, diamond | none | U (`props_doc.rs:65`) | U | U | U |
| Image fill on a box | none; images are `image` nodes only | U | U | U | U |
| Multiple fills | one `Paint` per node (`fill.rs:7-10`) | U | U | U | U |
| Fill opacity | colour alpha only | S | S | S | S |
| Gradient on text | rejected (`fill.rs:31`) | U | U | U | U |

### 3.2 Strokes (box borders on box kinds only)

| Effect | Model | GPU / CPU | C2D | SVG | DOM |
| --- | --- | --- | --- | --- | --- |
| Width, per-side widths/colours | 1–4 values, CSS shorthand (`crates/layout/src/model/stroke.rs:36-70`) | S, filled ring; one wedge clip per side when side colours differ (`crates/paint-vello/src/stroke.rs:21-62,141-192`) | S (`renderer/stroke.ts`, `stroke-sides.ts`) | U, `SVG_STROKE_NOT_EXPORTED` (`export_svg.rs:96-100`) | S (`paintStyle.ts:54-80`) |
| Align inside/center/outside | `align`, default inside (`model/stroke.rs:105-116`) | S | S | U | S |
| Dash `[on, off]` (Task 49, done) | one width and colour (`model/stroke.rs:45-52`) | S (`crates/paint-vello/src/dash.rs:1-16`) | drawn solid (`crates/server/src/capabilities.rs:42`) | U | P, CSS `dashed` |
| Gradient stroke, multiple strokes | solid colours only (`model/stroke.rs:115`) | U | U | U | U |
| Text stroke | rejected (`props_catalog.rs:68`) | U | U | U | U |

### 3.3 Shadows, blur, opacity, blend

| Effect | Model | GPU | CPU | C2D | SVG | DOM |
| --- | --- | --- | --- | --- | --- | --- |
| Drop shadow, spread, ≤ 8 layers | `shadow` (`crates/layout/src/model/shadow.rs:5-30`) | S: Gaussian filter layer (σ = blur/2); analytic blurred rect below device scale 0.5 when all corners share one radius (`crates/paint-vello/src/shadow.rs:51-125`; `crates/engine-wasm/src/draw.rs:26-28`) | S, always filter layer (`export.rs:19-20`) | S (`renderer/shadow.ts:16-53`) | U, `SVG_SHADOW_NOT_EXPORTED` (`export_svg.rs:101-108`) | S, `box-shadow` |
| Inset shadow | `inset: true` | S, clip + blur layer (`shadow.rs:127-173`) | S | S (`shadow.ts:54-72`) | U | S |
| Text shadow | rejected (`prop_keys.rs:40-41`) | U | U | U | U | U |
| Layer blur | none | U | U | U | U | U |
| Backdrop blur | none; planned as Task 40 phase 1 (`tasks/40-liquid-glass-shader.md`) | U | U | U | U | U |
| Node opacity (group) | `opacity` (`props_catalog.rs:135`) | S, isolated layer only when parts overlap (`encode.rs:213-222,283-299`) | S | P, over a pixel budget alpha is folded into children (`renderer/layers.ts:9-10,48-53`) | S (`svg/mod.rs:159-172`) | S |
| Blend modes | none; the `Painter` trait has no blend call (`crates/paint-vello/src/painter.rs:27-50`) | U | U | U | U | U |

### 3.4 Clips, masks, corners, filters, images

| Effect | Status |
| --- | --- |
| `clip` (rounded content clip) | S on every path (`encode.rs:350-365`; `svg/mod.rs:202-208`). |
| Alpha / luminance / vector masks, boolean ops | U: no mask props, no vector nodes. |
| Corner radius (1–4 values, CSS overlap reduction) | S on every path (`crates/paint-vello/src/geometry.rs:1-49`). |
| Corner smoothing (squircle) | U. |
| CSS-like filters (brightness, contrast, saturate, hue-rotate, grayscale, invert, sepia) | U. |
| Image `fit` (`fit`/`contain`/`cover`) and `crop` | S on every path (`crates/scene-input/src/image_fit.rs:9-23`; `encode.rs:439-494`). |
| Image tiling, adjustments, filters | U. |

### 3.5 Text, transforms, motion, states

| Effect | Status |
| --- | --- |
| Text fill | Solid only (`props_catalog.rs:134`). |
| Decoration | `underline`/`line-through`, continuous, drawn as rects (`crates/paint-vello/src/text.rs:58-68`). |
| Variable font axes | Not authorable: faces load at default axis values (`crates/text/src/font.rs:51-55`); only `opsz` follows font size (`crates/text/src/optical.rs:8-19`). The GPU glyph-run path already passes `normalized_coords` (`crates/paint-vello/src/gpu.rs:85-90`). |
| OpenType features | Not authorable; kerning on, `liga`/`clig` off when letter spacing ≠ 0 (`crates/text/src/shaping.rs:28,52-55`). |
| Text on a path | U. |
| Colour glyphs (COLR, bitmap emoji) | Default GPU and CPU text mode fills glyph **outlines** (`gpu.rs:11-20`; `crates/engine-wasm/src/web/mod.rs:97,197-205`; `export.rs:4`), so colour layers are not drawn. See 5.13. |
| Static transforms (rotate, scale, skew, flip, 3D) | U: `SceneNode` carries bounds only (`crates/layout/src/model.rs:140-174`). |
| `animations` | Model: ≤ 8 per node; opacity, translate, uniform scale, rotate, solid fill; load/hover/click triggers (`crates/scene-input/src/animation_catalog.rs:25-62`). Only the DOM preview plays them (WAAPI, `web/src/preview/motion.ts`); every render path draws the resting state (`capabilities.rs:46,70`). |
| `states` (hover/pressed/focus/disabled) | Model: flat overrides of fill, opacity, radius, stroke, shadow (`docs/INTERACTION-STATES.md:3-11`). Server renders take `state=…` (`crates/server/src/jobs/states.rs:1-11`); DOM preview uses CSS rules; the Vello viewer always renders `default` (`crates/engine-wasm/src/model.rs:108`). |
| Noise, grain, texture, liquid glass | U; glass exists only as the Task 40 plan. |

### 3.6 How effects are encoded and what they cost today

- Per-node paint order: outer shadows → fill → text or image → inset shadows → children (clipped) → stroke
  (`encode.rs:301-366`). C2D follows the same order (`renderer/paint.ts:55-86`).
- Each blurred shadow layer is one filter layer, plus a cut-out clip layer when the fill is not opaque
  (`shadow.rs:99-120`); nothing is precomputed. The analytic blurred rect is about 2–14 ms cheaper per board
  (`draw.rs:26-28`).
- On the 400-frame benchmark (`vello_cpu` encode at Fit), clip layers are 26–29 % of encode time (`docs/VIEWER.md:1085-1093`). Layers are the
  dominant effect cost on the GPU path, so every effect below is judged by how many layers it adds.
- Culling grows a node's extent by spread + 1.5 × blur + 1 (`crates/paint-vello/src/cull.rs:8-17`); LOD stand-ins
  ignore shadows (`crates/paint-vello/src/lod.rs:6-20`).

## 4. Engine capability matrix

`vello_gpu::Scene` and `vello_cpu::RenderContext` expose almost the same API; paint encoding, strokes, gradients, filter
planning and the command recorder live in `vello_common`. The crate itself lists the GPU limits: mask layers, complex
filter graphs and some non-isolated blend modes panic (`vello_gpu-0.4.0/src/lib.rs:74-77`).

| Capability | vello_gpu 0.4 | vello_cpu 0.4 | glifo 0.5 | Reference |
| --- | --- | --- | --- | --- |
| Blend **layer**, all 16 `Mix` × 14 `Compose` | Native | Native | — | `push_blend_layer`: `vello_gpu-0.4.0/src/scene.rs:813-815`, `vello_cpu-0.4.0/src/render.rs:591`; modes `peniko-0.6.1/src/blend.rs:11,97`; destructive layers scheduled in `vello_gpu-0.4.0/src/schedule/mod.rs:519-523` |
| Blend **per draw** | Partial: destructive composes panic; others wrap the draw in a one-draw layer | Native | — | `vello_gpu-0.4.0/src/scene.rs:845-856,944-960`; `peniko-0.6.1/src/blend.rs:179-187` |
| Opacity layer | Native | Native | — | `scene.rs:818-820`; `render.rs:596` |
| Clip layer / non-isolated clip path | Native | Native | — | `scene.rs:809-811`; `render.rs:586` |
| Mask layer (alpha / luminance) | **No — always panics** | Native (`Mask::new_alpha`, `new_luminance`) | — | `scene.rs:822-829`; `vello_common-0.4.0/src/mask.rs:24-41`; CPU mask must match context size (`render.rs:532-549`) |
| Linear, radial, two-point conical gradients | Native | Native | via COLR | `peniko-0.6.1/src/gradient.rs:269,369`; interpolation colour space and hue direction `gradient.rs:312-320` |
| Sweep (conic) gradient | Native **only with `gradient_sweep`**, else assert | Native | via COLR | `peniko-0.6.1/src/gradient.rs:393`; `vello_gpu-0.4.0/src/scene.rs:1067-1073` |
| Diamond gradient | No (4 clipped linear gradients reproduce it exactly) | No | — | no such `GradientKind` |
| Extend pad / repeat / reflect | Native | Native | — | `peniko-0.6.1/src/brush.rs:159` |
| Gradient / image paint on strokes | Native | Native | — | `stroke_path` uses the current paint (`scene.rs:435`, `render.rs:291`) |
| Image brush with repeat, quality, opacity, tint | Native, external textures only | Native, `Pixmap` only | — | `peniko-0.6.1/src/image.rs:50,95-103`; GPU panics on `ImageSource::Pixmap` (`vello_gpu-0.4.0/src/paint.rs:231`); CPU panics on external textures (`vello_cpu-0.4.0/src/fine/mod.rs:1087`) |
| Analytic blurred rounded rect, incl. inverted (inset) | Native (`blurred_rounded_rect` feature) | Native | — | `scene.rs:587,640-665`; `render.rs:400,459` |
| Gaussian blur filter layer / per draw | Native | Native | — | `scene.rs:832-835,935`; `render.rs:619,756`; pyramid + ≤ 13-tap kernel `vello_common-0.4.0/src/filter/gaussian_blur.rs:102,183` |
| Drop shadow, flood, offset primitives | Native | Native | — | `vello_common-0.4.0/src/filter_effects.rs:363-450` |
| Filter graphs (more than one primitive) | No (panic) | No (panic) | — | `vello_common-0.4.0/src/filter/mod.rs:44,104` |
| Colour matrix, brightness, contrast, saturate, hue-rotate, grayscale, invert, sepia | No (declared, `unimplemented!`) | No | — | `filter_effects.rs:253-320,435` |
| Turbulence (noise) | No | No | — | `filter_effects.rs:489` |
| Displacement map, lighting, convolution | No | No | — | `filter_effects.rs:481-560` |
| Backdrop as filter input | No (`FilterSource::BackgroundImage` declared, graphs unimplemented) | No | — | `filter_effects.rs:765` |
| Stroke dash, caps, joins, miter | Native | Native | outlines | `kurbo-0.13.1/src/stroke.rs:48-63`; `vello_common-0.4.0/src/flatten.rs:250-256` |
| Glyph run filled with any paint (gradient text) | Native | Native | Native | `glifo-0.5.0/src/glyph.rs:972-987,1067` |
| Glyph run stroked (outlined text) | Native | Native | Native | `glyph.rs:1079`; `vello_gpu-0.4.0/src/text.rs:281-296` |
| Variable font coordinates | Native | Native | Native | `glyph.rs:1018` |
| Shaping / OpenType features | — | — | No: takes positioned glyphs | `glyph.rs:48-58` (FAgent shapes with HarfRust in `crates/text`) |
| Synthetic bold / italic | Native | Native | Native | `font_embolden` `glyph.rs:996`; skew `glyph.rs:1003` |
| COLR v0/v1 colour glyphs | Native (v1 sweeps need `gradient_sweep`) | Native | Native | `glifo-0.5.0/src/colr.rs:441,496,551`; order COLR → bitmap → outline `glyph.rs:429` |
| Bitmap emoji (sbix/CBDT) | Needs glifo `png`; uncached path paints a `Pixmap` (GPU panic), atlas path does not (inferred) | Needs `png` | Needs `png` | `glyph.rs:97-104,624-641`; `glifo-0.5.0/src/renderer.rs:233-252` |
| Public scene recording / replay / append | No | No | — | `vello_common-0.4.0/src/record.rs:4-31` (shared recording stage; `Scene`/`RenderContext` expose no replay or append) |

**Cost model** (from `vello_common-0.4.0/src/record.rs:4-31` and `vello_gpu-0.4.0/src/scene.rs:157-215`): the GPU
renders every layer into an intermediate texture (0 textures without layers, 1 for single-child layers, about 4 once
blends or filters are involved, more with nesting; textures default to at least 512², grow to fit and do not shrink). The
CPU inlines clip, opacity, blend and mask layers but renders each filter layer as a full pixmap, expanded by the blur
reach. CPU filters panic under the `multithreading` dispatcher (`vello_cpu-0.4.0/src/dispatch/multi_threaded.rs:540-544`);
FAgent does not enable it (`crates/paint-vello/Cargo.toml:26`).

**Feature flags FAgent builds with:** `vello_gpu` with `blurred_rounded_rect`, `full_image_support`, `text`
(`crates/paint-vello/Cargo.toml:27`) and `wgpu`, `webgl`, `probe` (`crates/engine-wasm/Cargo.toml:22`); `glifo` with
`std` only (`crates/paint-vello/Cargo.toml:28`). **`gradient_sweep` is not enabled anywhere**, and glifo has no `png`.

**How images reach the engines:** the viewer uploads decoded images as textures and passes
`ImageSource::external_texture` (`crates/engine-wasm/src/web/webgpu.rs:157-192`, `crates/engine-wasm/src/web/backend.rs:333`);
export decodes to `ImageSource::Pixmap` (`crates/paint-vello/src/resources.rs:206`). Any effect that needs a generated
image (noise tile, baked mesh gradient, backdrop copy) needs both paths: a texture upload in the viewer and a pixmap in
export.

## 5. Gap analysis

Each entry: **value** for agent-authored UI; **engines** (native / workaround / no); **viewer cost**; **export
parity**; **model/MCP surface**; **effort**; **dependencies**; **REJECTED-APPROACHES** conflict. "Vello paths" means GPU
and CPU together. Unless stated, C2D (viewer fallback and Chromium export worker) is frozen and gets no new feature;
see section 6.1 for how that is reported.

### 5.1 Blend modes

- **Value:** high. Tints over photos, multiply shadows, screen glows, overlay textures, colour-dodge highlights; agents
  translating CSS `mix-blend-mode` have nowhere to put it today. Also the building block for grain (5.23) and the
  colour-filter approximations (5.11).
- **Engines:** native as a layer on both backends (`push_blend_layer`, table 4). Use **layer blends only**; per-draw
  `set_blend_mode` panics on destructive composes on the GPU and costs a layer anyway (`scene.rs:845-856,944-960`).
  All 16 mix modes with `Compose::SrcOver` are non-destructive.
- **Viewer cost:** one isolated layer per blended node (an intermediate texture on the GPU). Comparable to today's group
  opacity layer. A node that also has `opacity` can fold both into one `push_layer(None, blend, opacity, …)` call.
- **Export parity:** Vello paths share the encoder; parity risk low. CSS `mix-blend-mode` matches the W3C separable and
  non-separable formulas that peniko follows, so the DOM preview and design context map 1:1. SVG: `mix-blend-mode` style
  on `<g>` is widely supported; emit it, or omit with `SVG_BLEND_NOT_EXPORTED` if parity tests disagree. C2D: frozen;
  `globalCompositeOperation` could do it but the rule says no — report `BLEND_NOT_RENDERED` (6.1).
- **Model/MCP:** `blend: "normal" | "multiply" | "screen" | "overlay" | "darken" | "lighten" | "color-dodge" |
  "color-burn" | "hard-light" | "soft-light" | "difference" | "exclusion" | "hue" | "saturation" | "color" |
  "luminosity"` on any node (CSS names). Allowed in `states`? No at first (avoids re-layering on hover). Not animatable.
  About 300 B in `props.md`.
- **Effort:** S–M (model, encoder hook in `Painter`, parity fixtures for 16 modes).
- **Dependencies:** none. **Rejected?** No. The 2026-11 note "not used: masks, blend modes" was scoping, not a rejection
  (`docs/VELLO-GPU-RENDERER-RESEARCH.md:78`).

### 5.2 Layer blur

- **Value:** high. Blurred decorative blobs behind hero sections, de-emphasised content under modals, soft glows.
- **Engines:** native: `push_filter_layer(GaussianBlur{σx, σy, edge_mode})` wrapping the node and its subtree, the same
  primitive shadows use. Axis-aligned only (no transforms exist anyway).
- **Viewer cost:** one filter layer per blurred node; the GPU blur is a downsampling pyramid with ≤ 13 taps, so cost
  grows with area, not σ. Large full-frame blurs on 400-frame boards are the risk: cap σ (CSS-like, e.g. 0..250 px) and
  count per frame (6.3). Culling and tile margins must grow by about 3σ (6.5).
- **Export parity:** CPU renders the whole layer pixmap through the SIMD blur: slower on big nodes but fine for export.
  `shadow` uses σ = blur/2 (CSS box-shadow blur radius), while CSS `filter: blur()` takes σ directly, so reusing the
  shadow convention would not match CSS — decide one convention per prop and document it (see 9, question 2). SVG: `<filter><feGaussianBlur>`
  is native SVG; emitting it is cheap. DOM/CSS: `filter: blur(σpx)`.
- **Model/MCP:** `blur: number | dimension token` (σ in px, CSS `filter: blur()` semantics) on any node; maybe in `states`
  later. Alias `layerBlur`, `filter` (with a hint). ~200 B.
- **Effort:** M. **Dependencies:** none. **Rejected?** No.

### 5.3 Backdrop blur (frosted glass) — Task 40 phase 1

- **Value:** high. Translucent nav bars, sheets, menus and cards are a default of modern platform UI; CSS
  `backdrop-filter: blur()` is common in agent-written front-ends, so agents will ask for it.
- **Engines:** no native support (filter graphs with `BackgroundImage` are unimplemented). Two workarounds, both on the
  Vello API:
  - **A — re-encode:** inside `push_clip_layer(shape)` + `push_filter_layer(blur)`, re-encode the already-painted nodes
    that intersect the shape's bounds plus 3σ, then pop and paint the node. Single pass, works the same on GPU and CPU,
    no custom shader. Cost: re-drawing the backdrop subset per glass node.
  - **B — intermediate target:** render the backdrop region to an offscreen target (GPU texture via the renderer's
    render target, CPU `Pixmap`), then draw it as an image inside a blur layer clipped to the shape. Needs texture
    lifetime and cache-key work (`tasks/40-liquid-glass-shader.md`, phase 0 questions).
  Task 40 phase 0 asks to measure segmented rendering against re-encoding a culled prefix scene, both into an offscreen
  target for its shader pass; A is a variant of the latter without the offscreen target and is not in Task 40 yet. A is
  the cheap way to ship phase 1 if the counts stay bounded.
- **Viewer cost:** A doubles encode work for the backdrop subset per glass node; B costs one extra render and one texture
  per node. Both interact with culling (the backdrop must not be culled by the glass node's extent) and with LOD
  (stand-ins under glass should still blur — or glass itself drops to a flat tint below an LOD threshold).
- **Export parity:** A is identical code on both Vello backends; B needs two implementations. SVG: no faithful
  equivalent; either raster `<image>` (Task 40 proposal) or omit with a diagnostic. DOM/CSS: `backdrop-filter`.
- **Model/MCP:** `backdrop: {blur, saturate?, brightness?}` as Task 40 proposes; `saturate`/`brightness` need colour
  filters, which Vello lacks (5.11) — ship `blur` first and either drop the others or approximate them with blend layers.
  Caps on count and nesting per root frame (Task 40 suggests 32 and 2). ~400 B.
- **Effort:** M–L. **Dependencies:** layer blur (5.2) shares the encoder plumbing; Task 31 tile margins if 31 lands
  first. **Rejected?** No (Task 40 confirms no entry about custom passes).

### 5.4 Conic (angular) gradient

- **Value:** medium-high. Progress rings, pie/donut charts, colour wheels, "shine" borders; CSS `conic-gradient` is
  common.
- **Engines:** native sweep gradient on both backends; the GPU asserts without the `gradient_sweep` feature
  (`vello_gpu-0.4.0/src/scene.rs:1067-1073`), which FAgent does not enable. Enabling it is a one-line feature change
  plus shader size.
- **Viewer cost:** a per-pixel atan; no layers. Shader/bundle size growth must be measured against the WASM size gate.
- **Export parity:** CPU native. SVG has no conic gradient: rasterise or omit with `SVG_GRADIENT_NOT_EXPORTED`.
  DOM/CSS: `conic-gradient(from <angle> at <x> <y>, …)` maps 1:1.
- **Model/MCP:** extend `fill` with `{type:"conic", angle?, center?, stops}` (CSS `from`/`at`). Remove "conic gradients"
  from the "Not supported" line (net bytes ~+100).
- **Effort:** S. **Dependencies:** none. **Rejected?** No.

### 5.5 Diamond gradient

- **Value:** low; rare outside one tool family, no CSS equivalent.
- **Engines:** no kind; exact workaround is four linear gradients, each clipped to a quadrant (4 clip layers).
- **Recommendation:** not now. Low value, 4× clip cost, no CSS mapping for the implementing agent.

### 5.6 Mesh / freeform gradients

- **Value:** medium for marketing visuals, low for UI. No CSS equivalent (implementers fall back to images).
- **Engines:** no API. Bake to an image (needs the generated-image path of 5.23) or tessellate into patches.
- **Recommendation:** not now; the image-fill path plus layer blur on a few radial blobs covers most "aurora" looks.

### 5.7 Text paint: gradient fill, text shadow, text stroke

- **Value:** high for headings, hero text and badges; CSS `background-clip: text`, `text-shadow`,
  `-webkit-text-stroke` are common in generated landing pages. Today the props doc tells agents to wrap text in a frame,
  which cannot express any of these.
- **Engines:** native. `glyph_run(...).fill_glyphs` uses the current paint (gradient or image), `stroke_glyphs` uses the
  current `Stroke` (`glifo-0.5.0/src/glyph.rs:972-987,1067,1079`). In FAgent's default **outline** mode the encoder
  already fills glyph outline paths (`crates/paint-vello/src/text.rs:1,43-55`), so gradient fill is the same `fill_path`
  call with a different paint, and a stroke is the outline expanded with kurbo and filled the same way (the `Painter`
  trait has no `stroke_path`; `dash.rs` already expands strokes like this) — no glifo change needed. Text shadow = the existing shadow
  filter layer wrapping the glyph paths (blur + offset), or a `DropShadow` filter primitive.
- **Viewer cost:** gradient fill: none extra. Stroke: kurbo stroke expansion per glyph (cache by glyph and width like
  outlines in `crates/paint-vello/src/resources.rs:20-21`). Shadow: one filter layer per text node — text nodes are
  numerous, so a per-frame cap and LOD drop (greeked text skips shadow) are required. Glyph cost already dominates the
  0.35–0.5 zoom band (Task 53), so stroke and shadow must respect the greeking threshold.
- **Export parity:** Vello paths share outlines. SVG exports `<text>` elements, not outlines (`crates/server/src/svg/mod.rs:1-4`);
  a gradient `fill` and a `stroke` on `<text>` are native SVG, a shadow needs a `<filter>` (or a diagnostic like
  `SVG_SHADOW_NOT_EXPORTED`). DOM/CSS: direct mapping. C2D: frozen → diagnostic.
- **Model/MCP:** relax `fill` on text to accept linear/radial (later conic) gradients, with the gradient box = the text
  node box (CSS `background-clip: text` semantics); add `textShadow` (array ≤ 4 `{x, y, blur, color}`) and
  `textStroke` (`{width, color, align?: "outside"|"center"}`; CSS strokes are centred, painted under the fill when
  `paint-order: stroke`). Text kinds currently reject `shadow`/`stroke` with hints (`prop_keys.rs:40-41`,
  `props_catalog.rs:68`); those hints change. ~500 B.
- **Effort:** M. **Dependencies:** none; coordinate with Task 53 (glyph cost). **Rejected?** No.

### 5.8 Multiple fills

- **Value:** medium. Gradient over solid, tint over image, stacked gradients — CSS expresses them as multiple
  `background` layers. Agents can nest frames instead, at the cost of extra nodes.
- **Engines:** trivially native (draw each fill in order; per-fill blend needs a layer each).
- **Viewer cost:** one fill draw per entry; a layer only for entries with opacity < 1 under overlap or a blend mode.
- **Export parity:** CSS maps to a `background` list; SVG emits several shapes.
- **Model/MCP:** `fill` accepts an array (first on top, like `shadow`), each with optional `opacity`/`blend`. Touches
  states/overrides/tokens/styles resolution (`fill` styles are single paints today). Wide model change.
- **Effort:** M–L. **Dependencies:** blend modes (5.1) for per-fill blend. **Rejected?** No.

### 5.9 Multiple strokes and gradient strokes (FB-44 rest, Task 46)

- **Value:** medium. Border + focus ring, double borders, gradient borders (popular "glow" cards).
- **Engines:** native: rings are filled paths, so a gradient paint is a drop-in (`stroke.rs` fills rings); multiple
  strokes are multiple rings. Dashed gradient strokes already have the geometry (`dash.rs`).
- **Viewer cost:** strokes with per-side colours already cost one wedge clip layer per side (`stroke.rs:141-192`); multiplied by
  stroke count. Gradient on uniform strokes costs nothing extra.
- **Export parity:** CSS: one border plus `outline`/`box-shadow` rings; gradient borders need
  `border-image`/mask tricks — the design-context mapping is the hard part. SVG strokes are not exported at all today.
- **Model/MCP:** gradient: allow a gradient `color` when the stroke has one width and one colour; multiple strokes:
  FB-44 in `tasks/46-feedback-phase4-feature-backlog.md` already tracks it as L.
- **Effort:** gradient stroke S–M; multiple strokes L (existing FB-44). **Rejected?** No.

### 5.10 Image fills and tiling

- **Value:** medium-high. Background photos on frames (CSS `background-image` with `cover`), patterns, textures,
  avatars in shapes. Today an extra `image` node is needed and agents are told `backgroundImage` means `fill`.
- **Engines:** native image brush with `Extend::Repeat`/`Reflect`, quality and opacity on both backends
  (`peniko-0.6.1/src/image.rs:50,95-103`), with the existing split: external textures on GPU, pixmaps on CPU
  (`webgpu.rs:157-192`, `resources.rs:206`). The `fit`/`crop` code (`encode.rs:439-494`) generalises.
- **Viewer cost:** same as an image node; tiling is free in the sampler.
- **Export parity:** CSS `background-image`/`background-size`/`background-repeat`; SVG `<pattern>`. Low risk.
- **Model/MCP:** `fill: {type:"image", assetId, fit?, crop?, tile?: {scale}, opacity?}`; asset reference tracking in
  storage (asset GC and export bundles must count fill references, `docs/BACKUP.md`). ~300 B.
- **Effort:** M. **Dependencies:** multiple fills (5.8) makes it far more useful but is not required.
  **Rejected?** No.

### 5.11 Image adjustments and CSS-like filters

- **Value:** medium (photo grading, disabled/greyscale states, dimmed overlays). CSS `filter:` is common.
- **Engines:** no colour-matrix filter in Vello 0.4 (`filter_effects.rs:253-320,435`). Approximations with blend layers
  over isolated content: grayscale ≈ gray `Mix::Saturation`; invert ≈ white `Mix::Difference`; brightness ≈
  `Multiply`/`Screen` with gray, with `Compose::SrcAtop` to keep alpha. Hue-rotate, contrast and exact saturate need a
  custom pass (GPU shader + CPU code) or CPU baking of image assets only.
- **Viewer cost:** one layer per approximated filter; a custom pass shares Task 40's offscreen plumbing.
- **Export parity:** approximations differ from CSS `filter` numerically (CSS uses specific matrices); parity with the
  DOM preview would be "close", not exact. SVG `feColorMatrix` is exact.
- **Model/MCP:** `filter: {grayscale?, brightness?, saturate?, …}`; only worth it once the Task 40 custom pass exists.
- **Effort:** subset via blends M; exact set L (custom pass). **Recommendation:** not now; revisit after Task 40 phase 2,
  which builds the colour matrix pass for `glass` anyway (`saturate`, `brightness`, `tint`).

### 5.12 Masks: alpha, luminance, gradient fade

- **Value:** medium-high for fades (scroll edges, image fade-to-transparent, text fade); medium for shape masks (no vector
  nodes, so shape masks reduce to rounded boxes and images).
- **Engines:** GPU mask layers always panic (`vello_gpu-0.4.0/src/scene.rs:822-829`); CPU has them. A portable
  workaround uses only layer blends: `push_layer` (isolate) → content → `push_blend_layer(Mix::Normal, Compose::DestIn)`
  → draw the mask paint (gradient, image or shape) → pop both. Destructive compose **layers** are scheduled by the GPU
  (`schedule/mod.rs:519-523`), unlike per-draw destructive modes. Luminance masks need a precomputed alpha image on the
  GPU (no luma-to-alpha path). **Not run** — needs a spike.
- **Viewer cost:** two layers per masked node.
- **Export parity:** same encoder on CPU. CSS `mask-image: linear-gradient(…)` maps 1:1 for gradient fades; SVG `<mask>`.
- **Model/MCP:** start with `mask: {type:"linear"|"radial", angle?, stops:[[pos, alpha]]}` (a gradient fade on any
  node); image masks later (`mask: {type:"image", assetId}`). Alias `fade`, `maskImage`. ~300 B.
- **Effort:** M (after a spike that proves `DestIn` layers on WebGPU and WebGL2). **Rejected?** No.

### 5.13 Colour glyphs and the `gradient_sweep` risk

- **Fact:** the default text mode on both Vello paths fills glyph outlines from the shared shaping run
  (`crates/paint-vello/src/gpu.rs:11-20`; `crates/engine-wasm/src/web/mod.rs:97`), so COLR layers are never painted;
  colour emoji fonts render their outline glyphs (or nothing if the base glyph has no outline). Export fails text whose
  inked glyphs have no outline (`crates/paint-vello/src/export.rs:91`).
- **Latent risk (not verified):** the developer text mode `atlas` (`web/src/engine/flag.ts:11`,
  `set_text_mode`) routes glyphs through glifo (as would the `GlyphRun` variant of `gpu.rs:16-17`, which nothing
  selects today), which paints COLRv1 sweep gradients; without
  `gradient_sweep` that path would hit the GPU assert. Enabling `gradient_sweep` for conic fills (5.4) removes this risk.
  Real colour emoji support is a separate, larger text task (font fallback, bitmap `png` feature, export parity) and is
  out of scope here.

### 5.14 Corner smoothing (squircle)

- **Value:** medium. Platform-style app icons and cards; designers notice the difference at large radii. No CSS
  equivalent (implementers ignore it or use SVG clip paths), so the agent implementation gap grows.
- **Engines:** pure geometry: a smoothed rounded-rect path (`crates/paint-vello/src/geometry.rs`) used for fill, clip,
  stroke ring and shadow. The analytic blurred-rect shadow only supports circular corners: smoothed nodes must use the
  filter-layer shadow (more expensive) or accept a small mismatch.
- **Export parity:** CPU same path; SVG exports paths already (`docs/SERVER.md:451`); CSS needs a `clip-path: path()`
  or an advisory.
- **Model/MCP:** `cornerSmoothing: 0..1` on box kinds. ~150 B.
- **Effort:** M (geometry plus every consumer of the rounded rect: stroke rings, dash, inset shadow clip, hit testing).
  **Rejected?** No.

### 5.15 Static transforms: rotation, flip, skew

- **Value:** medium. Rotated badges, tilted cards, flipped icons. CSS `transform`. Animations already rotate in the DOM
  preview only.
- **Engines:** native affine transforms everywhere; the cost is in FAgent's model: layout bounds, hit testing, culling,
  clip layers become non-axis-aligned, blur stays axis-aligned under rotation (`vello_common-0.4.0/src/filter/gaussian_blur.rs`
  header), and the analytic shadow rect does not rotate.
- **Model/MCP:** `rotation` (deg) and `flip` on any node, applied after layout about the centre (CSS semantics, no effect
  on layout). Touches `SceneNode` (`crates/layout/src/model.rs:140-174`), hit testing, selection overlays, export.
- **Effort:** L (rotation and flip); skew and 3D not worth it. **Rejected?** No.

### 5.16 Variable font axes

- **Value:** medium. Variable fonts are common; weight is already chosen by face, but width, slant, grade and custom axes
  cannot be set.
- **Engines:** native (`normalized_coords`, passed already in `gpu.rs:85-90`); outline mode reads outlines per
  coordinates through skrifa in `crates/text`. Shaping must apply the same coordinates (HarfRust variations).
- **Model/MCP:** `fontVariations: {"wdth": 87.5, "slnt": -10}` on text (CSS `font-variation-settings`); validation
  against the face's axes. Text measurement must include them (layout cache keys).
- **Effort:** M. **Rejected?** No.

### 5.17 OpenType features

- **Value:** medium-high for UI: tabular numbers in tables and counters (`tnum`), small caps, stylistic sets, slashed
  zero, disabling ligatures in code. CSS `font-feature-settings`/`font-variant-numeric`.
- **Engines:** shaping happens in `crates/text` with HarfRust (`shaping.rs:28,52-55` already toggles `liga`/`clig`);
  glifo does not shape. Renderer-neutral: no Vello change.
- **Model/MCP:** `fontFeatures: {"tnum": 1, "ss01": 1}` (or a CSS string) on text; shaping cache key change. ~150 B.
- **Effort:** S–M. **Rejected?** No.

### 5.18 Text on a path

- **Value:** low for UI. No path nodes exist; CSS has no equivalent (SVG `<textPath>` only).
- **Engines:** per-glyph transforms (one run per glyph) would work, but the model has nowhere to put a path.
- **Recommendation:** not worth it.

### 5.19 Boolean operations and vector nodes

- Out of scope: FAgent has no vector, ellipse or path nodes (`props_catalog.rs:174-182`). Shape masks, boolean ops and
  arbitrary strokes (caps/joins) all depend on a vector node type, which is a product decision, not an effect.

### 5.20 3D transforms and perspective

- Not worth it: no use in agent-authored UI screens beyond prototypes; non-affine transforms are not expressible in
  Vello's affine paint model.

### 5.21 Motion in the Vello viewer

- **Value:** medium. Animations play only in the DOM preview; the canvas shows the resting state (`capabilities.rs:46,70`).
  A designer reviewing on the canvas cannot see motion, but the preview covers the need.
- **Engines:** the engine would re-encode per animation frame with interpolated props (opacity, translate, scale, rotate,
  fill); affine transforms are native. Continuous re-encode of animated subtrees conflicts with the encode budget work
  (Tasks 52/53).
- **Recommendation:** not now; keep the DOM preview as the motion surface. Revisit after transforms (5.15).

### 5.22 Interaction states in the Vello viewer (state picker)

- **Value:** medium-high and cheap. Server renders and the DOM preview already apply states; the canvas always shows
  `default` (`crates/engine-wasm/src/model.rs:108`, `docs/INTERACTION-STATES.md:82-84`). A picker lets a reviewer see
  hover/pressed/focus/disabled on the canvas without the preview.
- **Engines:** no new effect; reuse the server's overlay rule (`crates/server/src/jobs/states.rs:1-11`) in the engine
  model and re-encode.
- **Effort:** S–M. **Rejected?** No. (Not a paint effect; listed because it is the cheapest visible gain.)

### 5.23 Noise, grain, texture

- **Value:** medium. Grain overlays on gradients and glass are a current visual trend and reduce gradient banding.
- **Engines:** no turbulence (`filter_effects.rs:489`). Workaround: a generated noise tile (deterministic seed) drawn as an
  image brush with `Extend::Repeat`, inside an `Overlay`/`SoftLight` blend layer with opacity. GPU needs the tile as an
  uploaded external texture; CPU as a pixmap — the same split as image assets, but generated, not imported.
- **Viewer cost:** one blend layer plus a cheap textured fill; tile uploaded once per seed/size.
- **Export parity:** deterministic generator shared by both paths (pixel-identical tile). CSS has no noise; design
  context would export the tile as an asset (`background-image` + `mix-blend-mode`). SVG `feTurbulence` differs; embed
  the tile.
- **Model/MCP:** `noise: {amount: 0..1, size?: px, blend?: "overlay"|"soft-light", monochrome?: bool}` on box kinds, or
  a fill type `{type:"noise", …}` once multiple fills exist. ~250 B.
- **Effort:** M. **Dependencies:** blend modes (5.1); image-fill plumbing (5.10) for generated textures.

### 5.24 Liquid glass / refraction — Task 40 phases 2–3

- **Value:** high visibility, current platform look; also a differentiator. Agents implementing it in CSS can only
  approximate (`backdrop-filter` + SVG displacement in some browsers).
- **Engines:** no displacement, lighting or colour matrix in Vello (`filter_effects.rs:481-560`). Requires Task 40's
  custom WGSL pass over an offscreen backdrop, bound back with `ImageSource::external_texture`, a GLSL port or a reduced
  effect on WebGL2, and a Rust CPU mirror sharing the profile math. This is strategy B of 5.3, so backdrop blur should be
  built in a way phase 2 can reuse (or phase 1 picks B directly if phase 0 shows A cannot feed a shader).
- **Viewer cost:** one offscreen render + shader pass per glass node; Task 40 proposes caps (32 per root frame, nesting
  2).
- **Export parity:** hardest of all: two implementations (WGSL and Rust) of the same math, parity fixtures per group;
  SVG as raster or omitted; CSS has no equivalent (advisory).
- **Effort:** L. **Dependencies:** 5.3; Task 31 tile margins. **Rejected?** No.

## 6. Cross-cutting decisions

### 6.1 Export parity while Chromium is the default export backend

The Chromium/Canvas2D worker is still the default PNG export backend and must not get new features
(`docs/REJECTED-APPROACHES.md`). Three options:

1. **Vello-only effects with diagnostics (recommended).** New props render on GPU and CPU; the Chromium worker draws the
   node without the effect and the job reports a warning per effect (`BLEND_NOT_RENDERED`, `BLUR_NOT_RENDERED`, …),
   mirroring `SVG_SHADOW_NOT_EXPORTED`. `fagent://capabilities` lists per backend which effects render
   (`crates/server/src/capabilities.rs:40-47,64-86`). Agents see the gap instead of a silent mismatch.
2. **Gate effects on Task 34 phase 4** (making `vello_cpu` the default export backend). Cleanest parity, but blocks every
   effect on an unrelated migration.
3. **Port effects to Canvas2D.** Rejected by the freeze.

Recommendation: option 1 now, and make "every effect renders on the default export backend" one reason to finish Task 34
phase 4.

### 6.2 GPU-safe blend subset

Only layer blends (`push_blend_layer`/`push_layer` with a blend). Never call per-draw `set_blend_mode` with a destructive
compose on the GPU (`vello_gpu-0.4.0/src/scene.rs:845-856`); never call `push_mask_layer` on the GPU (`scene.rs:822-829`).
Add these as asserts in the `Painter` implementation (`crates/paint-vello/src/painter.rs`) so a future encoder change
cannot reach a panic, and a test that encodes every new effect through `GpuPainter`.

### 6.3 Intermediate-texture and layer budget

Each blend, blur, mask and backdrop adds GPU layers and intermediate textures that grow and never shrink
(`vello_gpu-0.4.0/src/scene.rs:157-215`). Clip layers alone already cost 26–29 % of encode on the large benchmark
(`docs/VIEWER.md:1085-1093`). Proposal: count effect layers per frame in `DrawStats`, set a per-frame cap per effect
(blurs and backdrops first), and degrade over the cap (draw without the effect, advisory in validation), the same
pattern Task 40 proposes for glass.

### 6.4 Discovery byte caps

New props add text to `skill://fagent/props.md` (generated from `PROPS`, `props_catalog.rs:1-3`), which counts toward the
discovery workflow total checked at `< 105_000` B (`crates/server/tests/discovery_workflow.rs:76`, 1–5 B left as of this
writing), and possibly to `tools/list` (`crates/server/tests/tools_budget.rs:18,20`: 32 KiB total, 8 KiB per tool).
Effect props touch only `props.md` if they reuse existing write tools. Estimated cost of the top five basics:
~1.5 KB. Each effect task must trim equal wording elsewhere or ask to raise the cap as a reviewed decision.

### 6.5 Culling, tiles and LOD for blur-like effects

Blur reach (≈ 3σ) must widen the cull extent (`crates/paint-vello/src/cull.rs:8-17` already does 1.5 × blur for shadows)
and future tile margins (Task 31). Backdrop effects additionally prevent culling of whatever lies under them. LOD
stand-ins (`crates/paint-vello/src/lod.rs`) should drop blur, text shadow, text stroke and noise, keep blend and fill
changes, and replace glass with a flat tint.

### 6.6 Design-context mapping

Every effect needs a CSS mapping or an explicit "no CSS equivalent" advisory for implementing agents (Task 23
conformance). Mappable: blend → `mix-blend-mode`; blur → `filter: blur()`; backdrop → `backdrop-filter`; conic →
`conic-gradient`; text gradient → `background-clip: text`; text shadow/stroke → `text-shadow`/`-webkit-text-stroke`;
gradient mask → `mask-image`; image fill → `background-image`; OpenType/variable → `font-feature-settings`/
`font-variation-settings`. No CSS equivalent: corner smoothing, refraction, noise.

## 7. Ranked recommendation

### (a) Missing basics, in order

1. **Layer blend modes** — S–M. No dependencies; unlocks 5.11, 5.12, 5.23.
2. **Layer blur** — M. Shares filter-layer and culling code with shadows.
3. **Backdrop blur** (Task 40 phase 0 spike, then phase 1, blur only) — M–L. After layer blur.
4. **Conic gradient** — S. Enable `gradient_sweep`, measure WASM size; removes the latent COLR sweep panic.
5. **Text paint** (gradient fill, `textShadow`, `textStroke`) — M. Coordinate with Task 53 glyph cost.

Next basics after the top five, in order: OpenType features (S–M), interaction-state picker in the viewer (S–M), image
fills with tiling (M), gradient strokes (S–M), variable font axes (M), corner smoothing (M), multiple fills (M–L),
rotation and flip (L), multiple strokes (FB-44, L).

### (b) Advanced effects worth adding

1. **Liquid glass / refraction** — L. Task 40 phases 2–3, after backdrop blur.
2. **Gradient alpha masks (fades)** — M. After blend modes; spike the `DestIn` layer on WebGPU and WebGL2 first.
3. **Noise / grain** — M. After blend modes and image-fill plumbing.

### (c) Not worth it now, or rejected

- Mesh gradients, diamond gradients — low value, no CSS mapping; workarounds exist (image, four clipped linears).
- Full CSS filter set (hue-rotate, exact contrast/saturate) — needs a custom pass; revisit after Task 40 phase 2.
- Text on a path, boolean ops, shape masks — need vector nodes, which do not exist.
- 3D transforms, perspective, skew — no UI value, not affine-friendly.
- Motion on the Vello canvas — DOM preview covers it; encode budget conflicts.
- Any effect in the Canvas2D viewer fallback or the Chromium export worker — frozen (`docs/REJECTED-APPROACHES.md`).
- `vello_gpu` for native export to reach effect parity — rejected 2026-11-17 (`docs/REJECTED-APPROACHES.md`).

### Ordered plan

```text
54 blend ──┬──> 58 gradient masks
           ├──> 59 noise/grain (also needs image-fill plumbing, 5.10; no task file yet)
55 blur ───┴──> 40 phase 0 ──> 40 phase 1 (backdrop) ──> 40 phases 2–3 (glass)
56 conic (independent)
57 text paint (independent; after or alongside 53)
then: OpenType, state picker, image fills, gradient strokes, variable axes, smoothing, multiple fills, rotation, FB-44
```

## 8. Proposed task files (not created)

None of these files exist; the user schedules them. Each follows the `tasks/` handoff format (goal, owned scope, branch,
AC, verify, outputs, authority) and reads this report and `docs/REJECTED-APPROACHES.md` first.

| File | Goal | Owned scope | AC sketch | Effort |
| --- | --- | --- | --- | --- |
| `tasks/54-blend-modes.md` | `blend` prop on any node, 16 CSS mix modes as Vello blend layers | `scene-input` (catalog, validation), `layout` model, `paint-vello` (`Painter` blend layer, encode), `server` (capabilities, design context, SVG `mix-blend-mode` or diagnostic, Chromium diagnostic), docs | GPU vs CPU parity per mode (Task 29 rule); nodes without `blend` bit-identical; DOM preview uses `mix-blend-mode`; no per-draw destructive blend reachable (assert + test); discovery caps respected | S–M |
| `tasks/55-layer-blur.md` | `blur` prop (σ px) on any node | same as 54 plus `cull.rs`, LOD | Parity fixtures (small, large, nested, clipped); cull extent grows by 3σ; per-frame cap with degrade advisory; SVG `feGaussianBlur`; CSS `filter: blur()` | M |
| `tasks/40-liquid-glass-shader.md` (existing) | Phase 0 spike adds strategy A (re-encode backdrop in clip + blur layer) next to the offscreen pass; phase 1 ships `backdrop.blur` | as Task 40 | as Task 40; add: phase 1 may ship blur only if `saturate`/`brightness` need the phase 2 pass | M–L |
| `tasks/56-conic-gradient.md` | `fill: {type:"conic"}`; enable `gradient_sweep` | `scene-input`, `layout` fill model, `paint-vello/color.rs`, both `Cargo.toml`, SVG diagnostic, design context | WASM size delta reported against the gate; parity fixtures; CSS `conic-gradient` mapping; "conic" removed from the not-supported line | S |
| `tasks/57-text-paint.md` | Gradient text fill, `textShadow`, `textStroke` | `scene-input`, `layout`, `paint-vello/text.rs` (outline mode), `resources.rs` (stroked-outline cache), SVG, design context | Parity fixtures; greeked text skips shadow/stroke; Task 53 band cost not worse for nodes without the new props; CSS mappings | M |
| `tasks/58-gradient-masks.md` | `mask` gradient fade on any node via isolated `DestIn` layer | `paint-vello`, model, SVG `<mask>`, CSS `mask-image` | Phase 0 spike proves `DestIn` layers on WebGPU and WebGL2 without panic; parity fixtures; two layers per masked node counted in `DrawStats` | M |
| `tasks/59-noise-grain.md` | Deterministic noise texture under a blend layer | `paint-vello` (generator shared by GPU and CPU), `engine-wasm` (texture upload), model, design context (tile as asset) | Pixel-identical tile on both paths; one upload per seed/size; blend layer parity | M |

Items in "next basics" (OpenType features, state picker, image fills, gradient strokes, variable axes, corner smoothing,
multiple fills, rotation/flip) would get task files when scheduled; multiple strokes stays FB-44 in
`tasks/46-feedback-phase4-feature-backlog.md`. Task 49 (dashed strokes) is done and needs nothing here.

## 9. Open questions and limits

**For the user:**

1. Export parity policy: accept "Vello paths only + diagnostics on the Chromium worker" (6.1), or gate effects on Task 34
   phase 4?
2. Blur convention: σ (CSS `filter: blur()`) for `blur`/`backdrop`, while `shadow.blur` keeps the CSS box-shadow radius
   (σ = blur/2)? Two conventions in one model, each matching its CSS counterpart.
3. Task 40 ordering: pull phase 0/1 (backdrop blur) forward into the basics, ahead of the 36/37/31 performance order?
4. Discovery budget: allow ~1.5 KB more for the top five basics, or require equal trims each time?

**Could not determine / not done:**

- No experiment was run. The `DestIn` mask workaround, the re-encode backdrop strategy and the `gradient_sweep` WASM size
  cost are unmeasured.
- GPU vs CPU pixel parity for blend modes, blur filter layers and sweep gradients was not compared; they share encoding,
  which makes large differences unlikely but not proven.
- The COLR sweep panic in the `atlas` text mode is inferred from code (`vello_gpu-0.4.0/src/scene.rs:1067-1073`,
  glifo COLR painter), not reproduced. The uncached bitmap-glyph GPU panic is also inferred.
- Known consequence, not an unknown: while the Chromium worker stays the default export backend, its PNGs will differ
  from the viewer for every node that uses a new effect, until Task 34 phase 4 switches the default.
- How each SVG exporter path treats text paint was not traced in detail; 5.7 lists only what SVG can express natively.
