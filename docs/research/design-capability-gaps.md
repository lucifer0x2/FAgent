# Design capability gaps: what a design cannot express yet, and where the outputs disagree

**Date:** 2026-12-29. **Base:** `main` at `5a418af`. **Kind:** research only; no product code changed, nothing built, no
picture rendered.

**Question.** Another tool draws smooth "squircle" corners and FAgent draws circular arcs. What else of that kind is
missing (shapes, fills, strokes, effects, masks, images, text, transforms, layout, components, tokens, import and export),
and what is worth adding?

**Marks.** *Verified* = read in the code or the source at the given place. *Computed* = a small script ran the real
function. *Inferred* = follows from the code, but no output was looked at. Frequency, value and effort are judgement, not
measurement. S = days, M = one or two weeks with parity fixtures, L = more, or a model change that reaches many modules.

PNG is judged by the Vello path, because the change that makes it the default backend is about to land. Paths are relative
to the repository root.

## 1. Summary

The largest gaps are not effects. They are in **text** (one style per text node), **layout** (a child cannot leave a row or
column), **components** (no variants, no swap of a nested component) and **SVG export** (borders and shadows are left out).
Corner smoothing is a real gap of medium value.

| # | Gap | Value | Effort | Task today |
| --- | --- | --- | --- | --- |
| 1 | SVG export leaves out box borders and shadows | High: cards, inputs and buttons come out wrong | S (borders), M (shadows) | none |
| 2 | Several styles in one text node (bold word, colored link) | High: on most screens with running text | L | none; `PLAN.md:129` puts rich text out of scope |
| 3 | A stack child that leaves the flow, `alignSelf`, separate or negative gaps, grow weights | High: badges, close buttons, avatar stacks, tables | S–M | none |
| 4 | Component variants, swapping a nested component, font keys in overrides | High for design systems | S first step, L whole | none |
| 5 | Layer blur and backdrop blur | High in current UI styles | M, then M–L | backdrop: Task 40; layer blur: none |
| 6 | OpenType features (tabular figures first) | Medium–high: tables, prices, timers | S–M | none |
| 7 | Shadow styles or tokens | Medium–high: elevation is repeated in every node | S–M | none |
| 8 | Corner smoothing (squircle) | Medium: app icons, large cards | M | none |
| 9 | Gradient fill, shadow and outline on text | Medium: headings, marketing pages | M | none |
| 10 | Color emoji and a fallback font | Medium: chat, reactions, flags | M–L | none |

**Fix before adding anything:** three silent differences between outputs that look like defects (section 3, D2, D3 and D6).

**Before Vello becomes the default PNG backend:** a design that uses a color font fails PNG export there
(`UNSUPPORTED_FEATURE`), and characters the font lacks become empty boxes. Chromium drew both from its own fonts (D4, D7).

## 2. Ranked gaps

### 2.1 SVG export leaves out box borders and shadows

- **What:** an exported SVG of a card, input or button has no border and no shadow.
- **State:** partial. The SVG writer's node type has no stroke or shadow field (`crates/server/src/svg/mod.rs`, `struct
  Node`); the file reports `SVG_STROKE_NOT_EXPORTED` and `SVG_SHADOW_NOT_EXPORTED`
  (`crates/server/src/jobs/export_svg.rs:99,107`). Strokes of `vector` nodes are written
  (`crates/server/src/svg/vector.rs`). *Verified.*
- **Who has it:** [open-pencil writes effects](https://github.com/open-pencil/open-pencil/blob/3ffd51a9df43d63b250bfb4c36367ae6921fac9a/packages/core/src/io/formats/svg/effects.ts)
  and masks to SVG.
- **How often:** almost every UI component has a border or a shadow.
- **Workaround:** export PNG. There is none for a scalable file.
- **Touches:** `crates/server/src/svg/`, `capabilities.rs`. The ring geometry exists in `crates/paint-vello/src/stroke.rs`
  (`ring_path`) and would have to be shared. Shadows are `feGaussianBlur` or `feDropShadow`, cut out under translucent fills.
- **Effort:** S for borders, M for shadows. **Task:** none.

### 2.2 Several styles in one text node

- **What:** a sentence cannot hold a bold word, a colored link or a smaller unit.
- **State:** absent. `text` is a plain string (`crates/scene-input/src/props_catalog.rs:141`); capabilities say "no
  mixed-style runs" (`crates/server/src/capabilities.rs:48`). *Verified.* The survey of 2026-11-30 does not mention it.
- **Who has it:** [Figma](https://developers.figma.com/docs/plugins/api/properties/TextNode-getstyledtextsegments/);
  [Penpot](https://github.com/penpot/penpot/blob/develop/common/src/app/common/types/shape/text.cljc);
  [open-pencil](https://github.com/open-pencil/open-pencil/blob/3ffd51a9df43d63b250bfb4c36367ae6921fac9a/packages/scene-graph/src/types.ts)
  (`styleRuns`); OP Studio (`StyledTextSegment`).
- **How often:** consent lines, help text, prices with a unit, chat mentions, any paragraph with a link.
- **Workaround:** a row of text nodes, for one line only. A paragraph that wraps cannot be built, since a wrapping row
  breaks between nodes, not between words.
- **Touches:** the text model, measuring and wrapping (`crates/text`, `renderer/text-wrap.ts`), the scene contract, all
  painters, SVG, preview, overrides, OCD syntax, design context.
- **Effort:** L. **Task:** none. The plan excludes it (`PLAN.md:129`), so this needs a decision of the user first. A small
  first version is enough: runs that change fill, weight, style and decoration, but not size.

### 2.3 Layout inside a row or column

FAgent has `row`, `column` and `free`, with four `align` and four `justify` values
(`crates/scene-input/src/validate/layout_rule.rs:6-7,14`). Missing, all *verified*:

| Missing | State | Workaround | Effort |
| --- | --- | --- | --- |
| Child outside the flow (absolute) | `x`/`y` count only below a `free` parent (`crates/layout/src/tree.rs:87-91`) | A `free` frame around the stack. It needs a fixed or filling size: children of a `free` frame give it none (*inferred*), so a badge on a button that hugs its label cannot be built | S–M |
| `alignSelf` | documented as unsupported (`crates/server/src/props_doc.rs:90`) | A wrapper frame per child | S |
| Row gap and column gap apart | one `gap` (`props_catalog.rs:139`) | Nested stacks | S |
| Negative gap (avatar stacks) | `gap` is 0 or more (`layout_rule.rs`) | A `free` frame with computed `x` | S–M |
| Grow weights (2 : 1 columns) | every `fill` child grows by 1 (`tree.rs`) | Percent widths, which ignore the gap | S |
| Baseline alignment | not among the `align` values | Padding measured by hand | M |
| `space-around`, `space-evenly` | documented as unsupported | Padding | S |
| Aspect ratio | none for boxes; a `vector` keeps its own | Fixed sizes | S |
| CSS grid | only row, column, free; `PLAN.md:129` excludes "full CSS/Grid" | Rows of equal cells; columns of a table must have fixed widths | M–L |

- **Who has it:** [Figma `layoutPositioning`](https://developers.figma.com/docs/plugins/api/properties/nodes-layoutpositioning/);
  [Penpot](https://github.com/penpot/penpot/blob/develop/common/src/app/common/types/shape/layout.cljc) (absolute items,
  z-index, margins, align-self, separate gaps, grid); open-pencil (absolute, align-self, baseline, grid, aspect ratio).
- **How often:** very often. A notification badge, a close button in a corner and overlapping avatars are standard.
- **Touches:** `crates/layout` (`tree.rs`, `stack.rs`), validation, OCD, design context. The layout library (`taffy`
  0.15.1, `crates/layout/Cargo.toml:11`) covers most of these by CSS rules; grid needs a feature that is off. Whether its
  baseline support fits measured text was not checked.
- **Task:** none. Take the absolute child and `alignSelf` first.

### 2.4 Variants, component swap and font keys in overrides

- **What:** no set of variants (size × type × state) behind one component; an instance cannot replace a component nested
  in its master; an override cannot change a font size or weight.
- **State:** partial. Overrides reach text, paint, size, layout and nested instances
  (`crates/scene-input/src/instances.rs:18-46`); slots exist. `componentId` and the font keys are not override keys, and
  the document for agents says so (`crates/server/src/props_doc/instances.rs`). The four interaction states are not
  variants. *Verified.*
- **Who has it:** [Figma: VARIANT, BOOLEAN, TEXT, INSTANCE_SWAP](https://developers.figma.com/docs/plugins/api/properties/ComponentPropertiesMixin-componentpropertydefinitions/);
  open-pencil (variants, component properties, slots); Penpot (variants).
- **How often:** every design system. A button with 3 sizes and 4 types is 12 unrelated components today.
- **Workaround:** one component per combination; a slot for an exchangeable icon.
- **Effort:** S–M to allow `componentId` and the font keys in overrides; L for variant sets. **Task:** none (`PLAN.md:70`
  calls minimal variants a phase after the first release).

### 2.5 Layer blur and backdrop blur

- **What:** a node cannot be blurred, nor can it blur what lies behind it (frosted bars and sheets).
- **State:** absent (`props_doc.rs:90`). The only blur is that of shadows (`crates/paint-vello/src/shadow.rs`). *Verified.*
- **Who has it:** [Figma](https://developers.figma.com/docs/plugins/api/Effect/), Penpot, open-pencil, OP Studio.
- **How often:** backdrop blur often on mobile screens; layer blur for soft background shapes.
- **Workaround:** a large `shadow` blur on a small box gives a soft blob; a nearly opaque fill stands in for frosted glass.
- **Touches:** model, `Painter`, culling, LOD, SVG, preview (`filter`, `backdrop-filter`). The Gaussian filter layer that
  shadows use fits layer blur. Backdrop blur has no engine support and needs the spike of Task 40.
- **Effort:** M, then M–L. **Task:** [Task 40](../../tasks/40-liquid-glass-shader.md) covers backdrop blur and glass.

### 2.6 OpenType features

- **What:** tabular figures, slashed zero, small caps and stylistic sets cannot be switched on.
- **State:** absent. Shaping sets only `liga` and `clig` off when letters are spaced (`crates/text/src/shaping.rs:51-55`);
  no key exists. *Verified.*
- **Who has it:** Figma (`openTypeFeatures`), open-pencil (`fontFeatures`). Penpot's text schema has none.
- **How often:** tables, dashboards, prices, timers.
- **Workaround:** import a font whose default figures are tabular.
- **Touches:** `crates/text` (shaping and its plan cache), the measure request, SVG and preview (`font-feature-settings`).
  Painters draw glyph ids, so they do not change. **Effort:** S–M. **Task:** none.

### 2.7 Shadow styles or tokens

- **What:** an elevation level cannot be named once and used everywhere.
- **State:** absent. Styles are `fill` or `text` (`crates/scene-input/src/validate/node.rs:76`); tokens are color,
  dimension or number (`crates/scene-input/src/validate/values.rs:67-72`). A shadow can use tokens for its parts.
  *Verified.*
- **Who has it:** Figma and open-pencil (effect styles),
  [Penpot (shadow and typography tokens)](https://github.com/penpot/penpot/blob/develop/common/src/app/common/types/token.cljc).
- **How often:** every design system has three to five levels. Agents repeat the whole array in each node, which costs
  tokens and drifts.
- **Workaround:** put the shadow into a component. **Effort:** S–M: one more style kind, resolved before layout, so no
  painter changes. **Task:** none.

### 2.8 Corner smoothing (squircle)

- **What:** corners that ease into the edge instead of starting as a circular arc.
- **State:** absent. `radius` is 1–4 values (`props_catalog.rs:158`) and each corner is one cubic arc
  (`crates/paint-vello/src/geometry.rs`, `append`). *Verified.*
- **Who has it:** [Figma, with an iOS preset of 60 %](https://help.figma.com/hc/en-us/articles/360050986854-Adjust-corner-radius-and-smoothing);
  open-pencil (section 5). Not in the Penpot schema files read; there is a user request.
- **How often:** app icons, large cards, iOS-style sheets. Hard to see at a radius of 8 to 12 px.
- **Workaround:** a `vector` with the path of the shape. It keeps its proportions, clips nothing and takes no shadow.
- **CSS changed:** the old survey says there is no CSS equivalent. [caniuse](https://caniuse.com/mdn-css_properties_corner-shape_squircle)
  now lists `corner-shape: squircle` in Chrome and Edge from 139, Safari 27.3 and Firefox 165, about 73 % of users.
  Figma's curve is not a superellipse, so a mapping is an approximation;
  [open-pencil publishes a fitted table](https://github.com/open-pencil/open-pencil/blob/3ffd51a9df43d63b250bfb4c36367ae6921fac9a/packages/dom-css/src/corner-shape.ts).
- **Touches:** every user of the rounded box: fill, clip, stroke ring, dash, inset shadow, `svg/geometry.rs`, the preview,
  design context. Vello's analytic shadow knows circular corners only; smoothed boxes need the filter or a small error.
- **Effort:** M. **Task:** none.

### 2.9 Gradient fill, shadow and outline on text

- **State:** absent. Validation refuses a gradient on text (`crates/scene-input/src/validate/paint.rs`) and a shadow or
  stroke on it (`props_catalog.rs:159-160`). *Verified.*
- **Who has it:** Figma, Penpot and open-pencil (fills of any kind on text). CSS: `background-clip: text`, `text-shadow`.
- **How often:** headings of marketing pages, badges, text over photos.
- **Workaround:** none for a gradient; a gradient box behind the text for legibility.
- **Effort:** M. Text is drawn as filled outlines, so a gradient is another paint for the same call. Mind the glyph cost of
  [Task 53](../../tasks/53-zoom-band-glyph-cost.md). **Task:** none.

### 2.10 Color emoji and a fallback font

- **State:** partial, and different per output (D4, D7). A text node has one font, and there is no fallback chain
  (`docs/FONTS.md`, "Coverage diagnostics"). *Verified.*
- **Who has it:** open-pencil (system emoji font). **How often:** chat, reactions, flags, text in several scripts.
- **Workaround:** emoji as an `image` or as a `vector` with several colors; it does not flow with the text.
- **Effort:** M for color glyphs in the Vello painters, L with a fallback chain. **Task:** none.

### 2.11 The rest, in order

"All four" means Figma, Penpot, open-pencil and OP Studio. The third column names examples, not every tool.

| Gap | State (all *verified* absent unless noted) | Who has it | Need in UI | Workaround | Effort | Task |
| --- | --- | --- | --- | --- | --- | --- |
| Blend modes | `Painter` has no blend call (`painter.rs`) | Figma, Penpot, open-pencil, OP Studio | Low–medium: photo tints | Translucent fill | S–M | none |
| Conic gradient | `Gradient` is linear or radial (`crates/layout/src/model/fill.rs:49`) | Figma, open-pencil | Medium: progress rings | Ring as a dashed `vector` stroke | S | none |
| Gradient strokes | stroke color is solid (`props_catalog.rs:159`) | Figma, Penpot, open-pencil | Medium: highlighted cards | Gradient frame around an inner frame | S–M | none |
| Image as a fill, tiling | images are leaf nodes (`crates/scene-input/src/model.rs:54-56`) | all four | Medium | `free` frame with an `image` below; no tiling | M | none |
| Rotation, flip | `SceneNode` has bounds only (`crates/layout/src/model.rs:152`) | all four | Medium: tilted cards, vertical labels | Turn the path of a `vector`; text cannot turn | L | none |
| Masks, fades, any clip shape | clip is the rounded box | all four | Medium: fading edges | Gradient box in the background color | M | none |
| Several fills | one `Paint` per node | all four | Low–medium | Nested frames | M–L | none |
| Shadow that follows a `vector` | `shadow` takes box kinds only (`props_catalog.rs:160`) | Figma, open-pencil | Low–medium | Second, offset path without blur | M | none |
| Right-to-left text | shaping is always left to right (`shaping.rs:80`) | Penpot, open-pencil | None or decisive, by market | none | L | none |
| Font axes besides weight | see section 4 | Figma, open-pencil | Low–medium | Import static files | M | none |
| Paragraph spacing, lists, justified text, vertical text alignment | no keys | Figma, open-pencil | Medium | Stacks | S–M each | none |
| String and boolean tokens; two theme dimensions at once | `values.rs:67-72`; a scope has one theme name | Figma, open-pencil | Medium in large systems | Combined theme names, at most 32 | M–L | none |
| Scroll areas, sticky or fixed parts in the preview | no key; agents are told to write a note (`author-frame.md:182`) | Figma, Penpot, OP Studio | Medium for prototypes | A note | M | none |
| SVG text as outlines | live `<text>` with the font embedded (`SVG_TEXT_NOT_OUTLINED`) | Figma, open-pencil | Medium for logos | PNG | S–M | none |
| PDF, JPEG, WebP export | `png` and `svg` only (`props_catalog.rs:167`) | Penpot, open-pencil | Low–medium | Convert the PNG | S–M | none |
| Import from Figma or HTML | images, fonts and SVG icons only | open-pencil | Low while agents write the design | Redraw | L | none |
| Gradients inside imported SVG icons | refused with the line (`docs/SERVER.md`, "Refused") | Figma, Penpot, open-pencil | Low–medium: brand logos | Import a PNG | M | none |
| Image adjustments | none | Figma, open-pencil, OP Studio | Low | Edit the file first | L | none |
| Noise, liquid glass | none | Figma, open-pencil | Low; fashion | An image | M, L | glass: Task 40 |

Not worth it now: diamond and mesh gradients, text on a path, 3D transforms. Boolean operations and arrowheads can be
written into the path data of a `vector` by the agent.

**Conflicts with `docs/REJECTED-APPROACHES.md`:** none of the above was rejected. Two rules apply: no new features in the
Chromium worker or the Canvas2D fallback, and no `vello_gpu` for server export.

**Cost of a new key.** The documents for agents have fixed limits that "are never raised", and the total has 30 bytes left
(`crates/server/tests/discovery_workflow.rs`). Every new key must replace other words.

**Outside this scope:** no editor convenience stood out as mattering for agents. Contrast is not checked on the server (no
match for the word in `crates/server/src` or `crates/scene-input/src`); a lint for it would help.

## 3. Where the outputs disagree

| # | Difference | Told to the agent? | Basis | Size |
| --- | --- | --- | --- | --- |
| D1 | SVG export has no box borders or shadows; PNG, viewers and preview draw them | Yes, one code per file, without node ids | *Verified* (2.1) | S–M |
| D2 | **HTML preview shows parts of an image outside its `crop`** when `fit` is `contain` (the default) and the crop has another aspect ratio than the box | **No** | *Computed* | S |
| D3 | **Web viewer ignores color profiles of images.** PNG and desktop convert them to sRGB | **No** | *Inferred* | S |
| D4 | Color fonts: PNG fails with `UNSUPPORTED_FEATURE`; the web viewer draws plain outlines or nothing; SVG embeds the font, and preview and SVG show color in a browser | Partly | PNG *verified*, others *inferred* | M |
| D5 | Dash lengths: the preview uses CSS `dashed` and ignores `[on, off]`, while capabilities call `stroke` "supported" there | In `docs/VIEWER.md`, not in capabilities | *Verified* | S |
| D6 | **SVG export with `crop` of a photo that carries an EXIF rotation** uses the size before rotation; so do the sizes reported for assets | **No** | *Inferred* | S |
| D7 | Characters the font lacks: PNG and the Vello viewers draw an empty box; preview and SVG take a font of the system | Yes, `MISSING_GLYPH` | *Inferred* from the design of both paths | with 2.10 |
| D8 | Dashes and strokes after the first are missing on Chromium PNG and the Canvas2D fallback | In capabilities; no code in the result was found | *Verified* | none: both are frozen |
| D9 | Viewers show the resting state only; states and animations play in the preview | Yes | *Verified* (`crates/engine-wasm/src/model.rs:88`) | S–M for a state picker |

Notes:

- **D2.** `web/src/preview/sceneDom.ts:61-72` scales the whole image so that the crop has the right place, and the box cuts
  off only what leaves the box. Example: a 200×100 image, crop = left half, box 200×100. The painters fill x = 50 to 150;
  the preview fills x = 50 to 200. The values come from the real `placeImage`. A clip to the placed area fixes it.
- **D3.** `web/src/engine/engine.worker.ts:45` decodes with `colorSpaceConversion: "none"`.
  `crates/paint-core/src/images.rs:1-2` says that color management never differs between backends, which does not hold for
  the web viewer. Phone photos in Display P3 would look paler there. Needs one look at a real picture.
- **D4.** `reject_color_font` is in `crates/paint-core/src/resources.rs:194`. Only the strict export path calls it.
- **D6.** `crates/storage/src/image_size.rs:112` reads the size from the JPEG frame header, and
  `crates/server/src/svg/elements.rs:51` uses it for the `viewBox` of the crop.
- **Stale text.** `docs/SERVER.md:677` says exported SVG text has "no embedded font"; `docs/FONTS.md` and
  `export_svg.rs` embed it.

## 4. The survey of 2026-11-30, checked again

**There now, although the survey says it is not:**

| Survey | Today |
| --- | --- |
| "no vector, ellipse or path nodes" | `vector` with path data, gradient fill, caps, joins, dashes, fill rule, up to 64 parts (`props_catalog.rs:161-163`), plus SVG import (Task 61) |
| Several strokes unsupported | Lists of up to 4 (`props_catalog.rs:159`, Task 55) |
| Variable fonts load "at default axis values" | Wrong for weight: the declared weight sets the `wght` axis (`crates/text/src/font.rs:84-88`). The other axes stay at their defaults |
| Corner smoothing has no CSS equivalent | `corner-shape`, see 2.8 |
| Boolean operations and shape masks are out of scope for want of a vector node | That reason is gone. Boolean shapes can be path data; clipping by a shape is still missing |

Also new since then or not covered by it: `maxLines` with ellipsis, slots, `responsive` child props, import by URL and PNG
exports up to 64 megapixels.

**Still missing, as the survey says:** conic and diamond gradients, image fills, several fills, gradients on text or
strokes, text shadow and stroke, layer and backdrop blur, blend modes, masks, squircle, filters and image adjustments,
OpenType features, text on a path, color glyphs, static transforms, noise, glass, states and motion in the viewers.

**Still partial:** SVG without strokes and shadows, dashes in the preview, dashes on Canvas2D.

**Engine facts:** `gradient_sweep` is still off (`crates/paint-vello/Cargo.toml:27`). The copy of `vello_gpu` in `vendor/`
has blend layers and still refuses mask layers (`vendor/vello_gpu/src/scene.rs:954-956,1034`).

**Its plan was not carried out.** The proposed task files 54–59 do not exist; those numbers went to other work.
`tasks/61-vector-node.md` names a branch `feat/effects`; no such branch is in the local repository or on its remote.

**Why this ranking differs.** The survey looked at paint effects and ranked by what the engine can do cheaply, so blend modes
came first. This one ranks by how often a UI needs the thing and whether an agent can get around it. Blend modes fall to
place 11; text runs, layout, components and SVG borders, which the survey did not rank, come first.

## 5. Which OpenPencil, and is the squircle claim true?

Two unrelated open-source projects carry the name:

| Project | What it is | Read at |
| --- | --- | --- |
| [open-pencil/open-pencil](https://github.com/open-pencil/open-pencil) | Editor for `.fig`, `.pen` and `.sketch` files with an MCP server, version 0.19.0 | `3ffd51a`, 2026-12-28 |
| [ZSeven-W/op-studio](https://github.com/ZSeven-W/op-studio), formerly `openpencil` | Editor for `.op` files with an MCP server; its README says OP Studio is the new name for OpenPencil | `cf1664a`; schema in `ZSeven-W/jian` at `5b4bc35` |

**Compared: open-pencil/open-pencil.** It still has the name, and it is the only one of the two with a squircle setting. The
comparison the user read gives no link, so that it meant this project is *inferred*.

**The claim holds for it.** *Verified* in source, not rendered:

- a field on every node: `cornerSmoothing` (`packages/scene-graph/src/types.ts:913`);
- geometry after Figma's construction, per corner, reduced where an edge is too short
  ([`smooth-corners.ts`](https://github.com/open-pencil/open-pencil/blob/3ffd51a9df43d63b250bfb4c36367ae6921fac9a/packages/scene-graph/src/paths/smooth-corners.ts));
- used on the canvas, in SVG (`packages/core/src/io/formats/svg/paths.ts:131`) and in CSS, with tests;
- agents reach it through the JSX of the `render` tool (`packages/design-jsx/src/definitions.ts:180`), not through
  `set_radius`.

**For OP Studio it does not hold as a setting.** Its corner radius is one value, four values or a variable. Smoothing is
only read from Figma files and turned into a fixed path (`crates/op-figma/src/converters.rs:361-374`).

**What open-pencil can express and FAgent cannot** (its [own matrix](https://openpencil.dev/reference/figma-compatibility)
plus its types): text runs, lists, right-to-left text, OpenType features, all font axes; grid, absolute children,
align-self, baseline; variants and component properties; blend modes, layer and background blur, glass, noise; angular and
diamond gradients, image and pattern fills, several fills; masks, rotation, skew, flip; effect styles; export to PDF, JPG,
WebP and PPTX.

**What FAgent has and open-pencil lists as not supported:** prototype links with overlays, named flows. OP Studio has
rotation, flips, blend modes, masks, constraints, mesh and shader fills, blur with refraction and sticky children, but no
conic gradient and no grid in the schema files read.

## 6. Suggested order

1. Defects D2, D3 and D6, and the two texts (D5 in capabilities, `docs/SERVER.md:677`). All S. Look at a real P3 photo and
   a rotated photo first.
2. SVG borders, then SVG shadows (2.1).
3. Absolute child and `alignSelf` (2.3); `componentId` and font keys in overrides (2.4). Small, and agents gain at once.
4. OpenType features and shadow styles (2.6, 2.7). Neither touches a painter.
5. Corner smoothing (2.8) and layer blur (2.5). Backdrop blur follows through Task 40.
6. Text runs (2.2), after a decision on the scope line of the plan.

## 7. Questions for the user

1. Does the scope line of the plan ("full CSS/Grid, rich text") still hold? It blocks the second gap of the list.
2. May PNG export fail for color fonts once Vello is the default, or should it draw without color and warn?
3. Should smoothing follow Figma's curve (best for handoff from Figma) or the CSS superellipse (exact in browsers)?

## 8. Not verified

- No picture was rendered or compared. D3, D4 (viewer, preview, SVG), D6 and D7 follow from code only.
- Frequency and effort are estimates; no set of designs was counted.
- The other projects were read, not run. Penpot was read from single schema files of its `develop` branch; Figma from its
  public plugin documentation, where one long page was read only in part.
- caniuse and an [article of mid-2026](https://squircle.js.org/blog/squircles-in-css) disagree about Safari and Firefox.
  The caniuse page was fetched on 2026-12-29 and is used here.
- Whether the changes that make Vello the default PNG backend already treat color fonts differently: that branch was not
  read.
