# Task 61 — Vector node (`vector`)

**Status:** Approved by the user on 2026-12-28, all three decisions as recommended; in progress on `feat/vector-node`. Phases 1 to 5 done on 2026-12-28 (see "Results"). Numbers outside "Results" come from a throwaway prototype that is not in the repository.
**Replaces:** phase 4 of [Task 60](60-mcp-session-tokens.md).
**Depends on:** `feat/native-desktop` at `28437d1`. Phase 5 also waits for the desktop inspector work that is in progress elsewhere.
**Order:** phases 1 → 2 → 3 → 4 → 5 on one branch, pushed after each reviewed phase, and one draft PR into `feat/native-desktop` after phase 5. The change of the default PNG backend is a PR of its own under [Task 34](34-vello-cpu-export-unify.md), best before phase 2.
**Owned scope:** a new crate `crates/vector`; per phase the files listed there. Not owned: drawing code in `renderer/` and `worker/` (frozen), storage schema, `vendor/`.
**Authority:** after approval: code, tests and docs on a branch; temporary data roots and databases only. No new third-party crate: `kurbo` 0.13.1 and `roxmltree` 0.20 are in `Cargo.lock` already. No deploy, no restart of a running server.

## Decisions of the user (2026-12-28: yes to all three)

1. **Build it as described here?** Recommended: yes, phases 1–5. After phase 2 agents can draw icons; phases 3 and 4 make them cheap.
2. **Let agents hand over SVG files (phase 4)?** Recommended: yes. Writing the path of a typical icon costs about 300 tokens, naming a file in the inbox about 14.
3. **Make `vello` the default PNG backend of Docker, Compose and dev builds?** Recommended: yes, before phase 2, as its own PR. Otherwise PNGs made there have no icons, only a warning. The price: text in those PNGs changes slightly (up to about 6.6 % of the pixels, accepted for the native release on 2026-11-17).

Later on 2026-12-28, before phase 3:

4. **Phase 1 is approved as built:** vectors reach Vello as fine lines, AC 4 measures against exact
   coverage, and the ratio of AC 10 on the web at 100 % (median 1.50, single runs up to 1.52) is accepted.
5. **SVG files and the symbol of phases 4 and 5 come from Google's icons** (Material Symbols,
   Apache-2.0), not from the packages under "Token costs". The two phases below say what follows.
6. **This `vector` is the only one.** It goes into `feat/native-desktop` before the visual effects
   work (branch `feat/effects`), whose package for vectors keeps only what this task
   does not have.
7. **Delivery:** as under "Order" above, instead of one PR per phase.

After phase 5, also on 2026-12-28:

8. **Files of drawing programs are accepted** where nothing changes in the picture: a `clip-path` that
   cuts nothing (Figma), elements of other namespaces (Inkscape), a plain `<!DOCTYPE svg …>` (older files).
9. **Three two-tone icons may be over AC 1 of phase 4:** `palette-twotone`, `savings-twotone` and
   `home-twotone`. See "Decided by the user" in the results of phase 4.

## Goal

An agent draws an icon with one line, reuses and recolors it with one short line, and reads a design
without paying for path data. Everything that draws with Vello, SVG export and the HTML preview show
it. It is a drawing primitive: `PLAN.md` still excludes a path editor.

## What the user was told, checked

| Told | Result |
| --- | --- |
| SVG path data and a view box; `fill` and `stroke` accept tokens | Confirmed. |
| An icon is declared once as a component and reused | Confirmed, and simpler: the vector is itself the component. A frame around it would cost a second node per icon and hide the color behind a child ID. |
| It only displays, no editor | Confirmed. |
| Canvas2D and Chromium do not draw it and say so | Confirmed. The scene keeps the paint away from the fields they read, so they draw nothing instead of a filled box. |
| Switch the Docker/Compose/dev default to `vello` in this plan | Confirmed as a step, but as its own PR: Task 34 phase 4 step 1 describes it already, and it changes every exported text. |

## Design

### Properties

`vector` is a leaf like `rectangle`. `VECTOR_NOT_DRAWN` and other names in capitals are diagnostics.

| Key | Value | Default |
| --- | --- | --- |
| `path` (required) | SVG path data, or a list of 1–64 `{d, fill?, stroke?, fillRule?, opacity?}`, bottom first | |
| `viewBox` | `[width, height]` or `[x, y, width, height]`, literal numbers | `[24, 24]` |
| `fillRule` | `"nonzero"` or `"evenodd"` | `"nonzero"` |
| `fill` | as on boxes: color, token, fill style, linear or radial gradient (over the node's box) | see below |
| `stroke` | one `{color, width?, cap?, join?, dash?}` | none |

- **Paint.** An entry that leaves a paint out takes the node's; `"none"` paints nothing. An entry's
  `stroke` is merged over the node's key by key; an entry's `fill` is solid. An entry's `opacity`
  multiplies the alpha of its paints; it makes no group. When neither the node nor an entry has a
  paint, the fill is `#182230`, as for text.
- **Stroke.** `width` (default 1, dimension token allowed) and `dash` count in view box units, so the
  whole icon scales. `cap` and `join` default to `"round"`; `"butt"`/`"square"` and
  `"miter"`/`"bevel"` are the others; the miter limit is 4. A list, `align` and per-side values fail.
- **Placement.** The view box is drawn whole and centered in the node's box, never stretched. What
  the path has outside the view box is painted too, as text may overflow its box.
- **Size.** `width`/`height` unset or `"hug"` is the size of the view box. When one side is given,
  the other keeps the ratio (`h=20` on a `120,24` wordmark gives 100×20).
- **Other keys:** `visible`, `name`, `styleId` (a fill style), `x`…`maxHeight`, `responsive`,
  `opacity`, `slotId`, `links`, `states`, `animations`, `exportSettings`, and `component` from
  phase 3. `radius`, `clip`, `layout`, `shadow`, `theme`, text and image keys fail with `allowedKeys`.
- **Parent.** A vector directly under a page fails at `parentId`: a page shows only frames, so it
  would be invisible and could not be exported.

### Reuse and recoloring (phase 3)

`component:{name}` is allowed on a vector. An instance of it expands to **one** node of kind
`vector`, so its own `fill`, `stroke`, `opacity`, `states` and size patch the icon:

```ocd
@token ink #111827
@token pri #2563EB
page#library
  frame#icons 320x72 row p=24 gap=16
    icon#search stroke=$ink,2 path="m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0"
page#home
  frame#bar 390x56 row align=center gap=12
    use#s1 search
    use#s2 search 16x16 stroke=$pri
```

`icon` is OCD for a `vector` with `component:{name: <ID>}`, as `comp` is for a frame. `stroke` merges
key by key, so `stroke=$pri` keeps the width. Inside a Button master, `use#ic search` is recolored
from outside with `ic.stroke=$pri`. A different icon per button is a slot (Task 59), not an override:
`path`, `viewBox` and `fillRule` are not in `OVERRIDE_KEYS`, because repeating a path costs more than
a slot child. Keys a vector does not take (`layout`, `theme`, `clip`, …) fail on the instance.

### States, themes, animations

- **Themes.** References in `fill`, `stroke` and in the entries of `path` resolve per theme like any
  other. `reference_keys` finds them at any depth, so a token edit revalidates the node.
- **States.** `fill`, `opacity` and `stroke`; no `radius` or `shadow`. On a vector a state's `stroke`
  patches the resting one. On a box it replaces it with width 1 when left out, which would thin
  every hovered icon. The merge happens once, in `resolve_props`, so all readers agree.
- **Animations.** Opacity and transforms work as on boxes; `fill` animates the node's fill (entries
  with their own keep it). A stroke color cannot be animated.

### Input 1: path data

The full SVG path grammar (`MmLlHhVvCcSsQqTtAaZz`, compact arc flags, exponents). Stored as written.

`kurbo::BezPath::from_svg` is not enough for untrusted input. Tried: `M0 0L5 5#junk` and
`M0 0L5 5,,6 6` return `Ok` and drop the rest, an empty string is an empty path, and `M0 0L1e999 5`
becomes infinite. So `crates/vector` has its own strict scanner, which reports where it stopped and
builds the `BezPath` with kurbo's arc conversion (error on a circle: 0.04 px at an icon size of 400 px).

### Input 2: a whole `<svg>` (phase 4)

`svg=` on `create_node`, inline (`svg="<svg …>"`, begins with `<`) or a file in the project's inbox
(`svg=search.svg`). The server turns it into `path`, `viewBox`, `fillRule` and paint **before**
storage; the markup is never stored, served or echoed. `@set x svg=` fails and names `path`.

- **Read:** `svg`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`; `fill`,
  `stroke`, `stroke-width`, `-linecap`, `-linejoin`, `-dasharray` (up to 2 numbers), `fill-rule`,
  the opacities, `transform`, `display`, `visibility`, as attributes or in `style="…"`.
- **Skipped:** comments, `title`, `desc`, `metadata`, empty `defs`, and shapes that paint nothing
  (Tabler puts an invisible `M0 0h24v24H0z` into every file).
- **Refused, naming element and line:** any other element (`use`, `style`, `script`, `image`, `text`,
  gradients, `clipPath`, `mask`, `filter`, `foreignObject`, a nested `svg`, …), `url(…)`,
  `clip-path`, `mask`, `filter`, `marker-*`, a DTD, and an uneven scale on a stroked shape. (Decision 8
  relaxes this for three things that drawing programs write.)
- **Colors:** hex, `rgb()`, `rgba()`, CSS names (`vello_common::color::parse_color`), `none`,
  `currentColor`, `transparent`; stored as hex.
- **One color:** when all visible paint is one color (`currentColor`, none given, or one literal),
  the icon has no color of its own: `fill` or `stroke` on the line wins, else the literal, else
  `#182230`. `stroke` on the line is merged over the file's, so `stroke=$ink` keeps its width and
  caps. `fill` alone also colors a file that only strokes. Files with several colors keep them.
- **Merging:** shapes with equal paint become one path string. Each `d` starts its own coordinate
  system: a leading `m` becomes `M`, and pairs after it stay relative (`m1 1 2 2` → `M1 1l2 2`).
- Coordinates that a `transform` changes are rounded to 1/10,000 of the view box's longest side;
  all others keep their text.
- **Result:** the batch result lists what recolors the icons, up to 20 IDs: `svg:{stroke:[…], fill:[…]}`.

Files follow the rules of batch files: a regular file in the inbox, no symlinks or traversal. The
idempotency hash covers the converted operation, so a changed file under a used key is a conflict.

### Limits and errors

| Limit | Value | Why |
| --- | --- | --- |
| Path data per node, all entries | 16 KiB | 12 times the longest of 14 real icons; the slowest stroke found takes 14 ms (see the results of phase 4) |
| Commands per node | 4,096 | same |
| Entries per node | 64 | |
| Numbers and resolved coordinates | finite, ±100,000 | as `x`/`y`; relative commands add up |
| `viewBox` width and height | > 0 to 100,000 | |
| Path data per frame, instances included | 1 MiB | as text; `LAYOUT_INVALID` |
| SVG markup | 64 KiB, 1,024 elements, 32 levels, UTF-8 | read without recursion |
| Dash periods along one path | 4,096, else solid at the mean opacity | a legal path with `dash:[1,1]` would make 80 million |
| Work for strokes | 16,384 per path, 524,288 per scene, else along lines | about the pieces of an outline; an icon takes up to 250. Counted, never timed |

All input errors are `VALIDATION_FAILED` with field, node, `opIndex` and OCD line, and write nothing.
An error quotes at most 40 characters of a path, never all of it.

| Field | Message |
| --- | --- |
| `props.path` | `Path data is invalid at character 9 ('#'): expected a number or a command (M L H V C S Q T A Z)` |
| `props.path` | `Path data must start with M or m` (also for an empty string) |
| `props.path` | `A vector requires path. Tree reads leave it out: copy the node with duplicate_subtree, or read it with properties:["path"]` |
| `props.path` | `Path data has 20480 bytes; a vector takes 16384. Simplify it, or import the picture as a PNG` |
| `props.path[2].d`, `props.path[2].stroke.color` | the same messages, and those of `fill` and `stroke` |
| `props.stroke.align` | `A vector's stroke is centered on its path; use color, width, cap, join and dash` |
| `props.viewBox` | `viewBox takes [width, height] or [x, y, width, height]; width and height must be greater than 0` |
| `parentId` | `A page shows only frames; put the vector in a frame, for example frame#icons` |
| `props.svg` | `<linearGradient> on line 3 is not supported: a vector takes shapes with solid colors. Import a PNG instead` |

A path that, without its stroke, reaches outside its view box by more than 5 % of the longer side is
legal, but mostly a wrong `viewBox` (Material Symbols use `0,-960,960,960`). It gets `VECTOR_OUTSIDE_VIEW_BOX node=<id>`
with both boxes, in the scene's diagnostics and so in the warnings of a preview.

### What a read shows

Every tree read (`get_design_context`, `get_outline`, `get_subtree`, all formats) leaves `path` out
and says how much there is, unless `properties` names `path`:

```
icon#search stroke=$ink,2  // path=45B
```

A list says `path=614B/6`. JSON nodes get `pathBytes` (and `pathParts`) beside `props`. Without
`path` the line cannot create a node by mistake: a pasted one fails and says how to copy it.
`find_nodes` with `properties:["path"]` and `get_changes` with `includeOperations` return it whole.
Trap: `unexplained` in `reads/tree_ocd/resolve.rs` compares the line with the resolved props and
would print the path as `resolved={…}`; it has to skip it too.

For code, an agent exports the icon as an SVG file (`export_nodes`) and downloads it, so the path
never enters the conversation. When the exported node is a vector, the file is one `<svg>` with the
icon's own `viewBox` and no nested `<svg>`.

### Scene contract

`SceneNode` gets an optional `vector`, present exactly on nodes of kind `vector`:

```text
vector: { viewBox: [x, y, w, h], fill?, stroke?: {color, width, cap, join, dash?},
          parts: [{ d, fillRule?, fill?: "none"|color, stroke?: "none"|partial, opacity? }] }
```

On such a node `fill` stays `"transparent"`, `stroke`, `shadow` and `radius` stay empty. This matters:
every box painter, Canvas2D included, fills the bounds with `node.fill`. Inheritance is resolved when
drawing, by one helper in `crates/layout` (`SceneVector::paints`), because a state may replace the
node's paint after layout (`jobs/states.rs` writes to `vector.fill` and `vector.stroke`).

`scene-3` and `web-4` stay, as for dashes, stroke lists and slots: scenes without a vector keep their
bytes. `capabilityVersion` stays 2; its fingerprint changes. No bump of `CONTENT_BASIS_VERSION` or
`RECORD_FORMAT`: content keys cover the input, and frame records belong to one engine build.

### Consumers

| Consumer | What it does |
| --- | --- |
| Storage, node memory | A new `NodeKind`; rows, history, diffs, bundles, copies and PostgreSQL carry it like any kind. No schema change. |
| Layout | Natural size and ratio (Taffy `aspect_ratio` and the measure callback). An unset cross size counts as `hug`: otherwise a 120×24 vector in an `align=stretch` row 300 px high became 1500 px wide. |
| Hit testing | The node's box, as for every kind. No change. |
| `paint-vello` | New `vector.rs`: outlines prepared once per scene, drawn as filled paths. Also culling, group opacity, level of detail, `direct` plan, clips. Banded export and covers follow from these. |
| `paint-core` | Accepts the kind, checks `vector`, refuses it on other kinds. |
| SVG export | Paths with fill and stroke. `SVG_STROKE_NOT_EXPORTED` stays for boxes only. |
| HTML preview | An inline `<svg>` built with `createElementNS`, never `innerHTML`; states and `fill` animations set CSS on it. |
| Design context | Above. Referenced tokens and styles include those in entries. |
| Web viewer | Draws through the engine. Inspector shows the first 200 characters of a path and its length; an icon in the layers. |
| Desktop app | Draws through the engine. An inspector section and a layers icon (phase 5). |
| Preview and export warnings | Know the two new codes. |
| Notes, links, `duplicate_subtree`, `find_nodes` | No change but the `kinds` enum. |

### Drawing and speed

- `Prepared` keeps the outlines, one per distinct (`d`, stroke) in the scene, in view box units. A
  stroke is turned into a filled outline once, with a tolerance of 1/4,096 of the view box. Vello
  gets it as lines, made per step of 19 % in scale and kept for two steps (see "Results"; since the
  review for two steps per size in which the scene has the icon). The strip
  threads of the desktop app take these lines as they take glyphs, without copying them.
- Set the fill rule back to non-zero after an even-odd path, and the transform back to the camera. A
  gradient is computed in the node's box, so its paint transform needs the inverse of the placement.
- Level of detail: no rule of its own. Below a device scale of 0.5 (25 % zoom on a 2x screen) whole
  subtrees become stand-ins, and an icon adds its color weighted by how much of its box it covers.
  Sum `|area|` per part, at most the ink box: the area of a merged path can cancel out (0.02 instead
  of 0.8 for one test icon).
- `direct`: one part is `Part::solid` over its ink. Several parts (entries, or fill and stroke) are
  cut in a layer of their own when a clip's edge crosses them, as underlined text is.

Measured with the prototype on the desktop's own renderer (3840×2160, offscreen, Apple M5; one run
each, the machine was not quiet): boards of six sheets with 1,980 icons each, 14 real icons in turn.
Pinching, whole frame in ms, p50 / p95; of that the board on the UI thread:

| 1,980 per sheet | At 100 % | Board | At 50 % | Board | Over 16.7 ms |
| --- | --- | --- | --- | --- | --- |
| Vectors | 11.8 / 13.0 | 5.2 / 6.1 | 11.7 / 13.5 | 5.5 / 6.8 | 0 % |
| The same number of glyphs | 11.9 / 13.1 | 4.2 / 4.9 | 11.6 / 14.5 | 4.6 / 5.9 | 0 % |
| Rounded rectangles | 10.4 / 11.9 | 3.6 / 4.1 | 13.7 / 15.2 | 5.9 / 7.0 | 0 % |

Icons cost about 1 ms per frame more than an icon font, which is why there is no extra level of
detail. Parsing the 14 icons takes 0.04 ms, outlining their strokes 0.06 ms, once per scene. Not
measured: the web viewer (one thread) and `vello_cpu` on a sheet; phase 1 does both.

**Curves.** (For vectors decided otherwise on 2026-12-28, see "Results".) Against a 16 times supersampled picture of the 14 icons, 4.8 % of the pixels are off by
more than 8/255 at 1x (Chrome: 3.7 %) and 2.4 % at 2x (Chrome: 1.9 %), because Vello flattens curves
with a fixed tolerance of 0.25 px. Letters are drawn the same way today. Curves flattened finer
beforehand gave 0.2 % and 1.4 %, but on the sheet a frame took about 2 ms more at p95 and 3 % of
them passed 16.7 ms at 100 %. It would improve text as well and change every export, so it is left
out here and listed under "Out of scope".

### Frozen paths

| Where | What happens | Who sees it |
| --- | --- | --- |
| PNG of a `chromium` server | The Rust side adds one string after compute, in the Chromium branch of `jobs/runner.rs`: `VECTOR_NOT_DRAWN node=<first id> 12 vector nodes are missing from this PNG: this server draws with Chromium. Start it with RENDER_BACKEND=vello, or export SVG` | Agents: `diagnostics` of `render_frame` and `inspect_layout`, `warnings` of previews, and `diagnostics` of each PNG file of `export_nodes` |
| Viewer on Canvas2D (`?renderer=canvas2d`, `?scene=server`, last fallback) | The web code counts vectors in the scene and adds `VECTOR_NOT_DRAWN: 12 icons and shapes are not drawn by the Canvas2D fallback` | People: the notice bar, **also when it is switched off**, as for the engine fallback. If both apply it shows both |
| `renderer/`, `worker/` | No drawing code changes; `renderer/types.ts` gets the type | |

`RENDER_BACKEND=vello` works on every build; only `chromium` needs extra files.

### Older versions that meet a vector

| Who | What happens |
| --- | --- |
| Older server or desktop app that opens such a project or bundle | That project fails with "Invalid or unsupported JSON data"; others open. Same as slots (Task 59). `docs/BACKUP.md` says to delete the vectors before going back. |
| Older desktop app connected to a newer server | The board of that project does not load; updating helps. |
| A browser tab left open over an update | The same until it is reloaded. |

A schema bump would not help: it would lock older versions out of **every** project.

## Token costs

Counted with `o200k_base`, so other models differ a little. Fourteen icons from public packages:
Lucide 0.545.0 (ISC) `check`, `search`, `house`, `settings`; Heroicons 2.2.0 (MIT) `bell`,
`shopping-cart`, `user-circle`; Tabler 3.35.0 (MIT) `calendar-event`; Material Design Icons 0.14.15
(Apache-2.0) `home`; Bootstrap Icons 1.13.1 (MIT) `gear`; Phosphor 2.1.1 (MIT) `airplane-tilt`,
`bell-duotone`; Simple Icons 15.0.0 (CC0) `github`; Twemoji 15.0.0 (CC BY 4.0) `1f680`.

| Icon | Path, characters | Write, path | Write, inline `<svg>` | Write, file | Read |
| --- | --- | --- | --- | --- | --- |
| `check` | 15 | 29 | 69 | 13 | 19 |
| `search` | 51 | 60 | 82 | 13 | 19 |
| `house` | 143 | 147 | 192 | 14 | 19 |
| `bell` (outline) | 214 | 180 | 219 | 16 | 22 |
| `settings` | 360 | 312 | 334 | 13 | 19 |
| `1f680` (6 parts, 5 colors) | 614 | 424 | 405 | 14 | 23 |
| `gear` (Bootstrap) | 1,348 | 900 | 919 | 14 | 24 |
| **Median of all 14** | 358 | 299 | 323 | 14 | 19 |

Reuse: `use#nav-search search` 6 tokens, with `stroke=$pri` 9; with a frame around the icon the
color needs the child's ID, 11. A text node with an icon font takes 20. Twelve outline icons cost
about 1,700 tokens as paths, or about 110 as files plus 40 for one copy command. The two calls that
built the icon font cost about 10,000.

## Byte budget

No cap is raised. Checked by writing the texts of all phases into the prototype and running the
size tests:

| | Now | With all phases | Cap |
| --- | --- | --- | --- |
| `tools/list` | 32,160 B | 32,178 B | 32,768 |
| Connect text | 4,079 characters | unchanged | 4,096 |
| Discovery workflow | 86,944 B | 87,013 B | 87,048 |
| `author-frame.md` | 11,845 B | 11,844 B | 12,000 |
| `implement-frame.md` | 13,700 B | 12,802 B | 13,700 |
| `props.md` | 8,133 B | 8,648 B | 9,000 |
| `instances.md` | 3,656 B | 3,652 B | 4,000 |
| `capabilities` | 6,440 B | 6,927 B | 7,000 |
| `ocd.md` (text) | 4,096 B | 4,083 B | 4,096 |

Only 34 B stay free in the workflow, so a longer text needs another cut. What pays for it:

| Removed | Still said in |
| --- | --- |
| `author-frame.md`: send the batch directly, an invalid one leaves its key unused; do not read back what you wrote; large batches through `apply_batch_file` and inbox imports | Connect text |
| `author-frame.md`, project memory: "if you have authorized filesystem access", never claim a read or save | Connect text |
| `implement-frame.md`: most of "Design context memory" | Connect text and `author-frame.md` |
| `implement-frame.md`: the numbered steps for a viewer link, shortened to one paragraph; that a link restores the selection and grants no access | Connect text; `docs/CONTRACT.md` |
| `ocd.md`: "Big batches: `apply_batch_file`" | Connect text |
| `props.md`: "frame, group, rectangle, text, image" as the kinds of a key | "all but page" |

Take the cuts in phase 2, with the first new text. `props_doc/tests.rs` and
`crates/server/tests/props_reference.rs` parse the kinds column and have to learn "all but page", "all but vector"
and "frame, vector". The new section of `author-frame.md`, as measured (phase 2 leaves out what
phases 3 and 4 add):

```text
## Icons and shapes

Draw an icon once as `icon#search stroke=$ink,2 path="m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0"`,
a `vector` that is its own component, and place it with `use#s search`; `use#s search 16x16
stroke=$pri` resizes and recolors it. Paint outline icons with `stroke`, solid ones with
`fill`. `path` is SVG path data in a 24x24 `viewBox` unless you give another. With SVG files
at hand copy them to the inbox and write `svg=search.svg` instead of `path` and `viewBox`;
`svg="<svg viewBox='0 0 24 24'>…</svg>"` works too. Never build an icon font for this.
```

## Phases

Sizes are changed lines, tests included, estimated from the prototype and from Tasks 49, 55 and 59.

### Phase 1 — Scene and painters (L, about 2,000 lines, 35 files)

Everything that draws, fed by scene and layout fixtures. Storage and MCP still refuse the kind, so
nothing changes for users and the PR can be merged alone. Tests feed scenes and layout input
directly (`Model::insert_scene`, `scene_to_svg`, `buildSceneDom`).

- New `crates/vector` (`fagent-vector`; only `kurbo`): `scan.rs` (strict parser with position),
  `limits.rs`, `outline.rs` (stroke to outline, dash guard, ink box, covered area). Add it to
  `members` in the root `Cargo.toml`.
- `crates/layout`: `model/vector.rs` (`SceneVector`, `paints`), `model.rs`, `validation.rs`,
  `tree.rs`, `stack.rs`, `engine.rs`, `scene_builder.rs`; `VECTOR_OUTSIDE_VIEW_BOX`, one ink box per
  distinct path.
- `crates/paint-core/src/validation.rs`; `crates/paint-vello`: `vector.rs`, `prepared.rs`,
  `encode.rs` (drawing, `overlaps`), `encode/cuts.rs`, `cull.rs`, `lod.rs`, `direct/plan.rs`.
- `crates/server`: `svg/vector.rs`, `svg/mod.rs`; `jobs/{states,runner,export}.rs`;
  `text_diagnostics/shown.rs` (both codes).
- `renderer/types.ts` (type); `web/src/preview/{vectorContent,sceneDom,paintStyle,stateStyles,keyframes,motion}.ts`;
  `web/src/{hooks/useScene,hooks/usePageScenes,app/ViewerStatus}` for the notice.
- Benchmark: a sheet of 1,980 icons, of glyphs and of boxes in `paint_bench`, which takes scenes.

AC:
1. The scanner accepts every `d` of the 14 icons and equals `from_svg` on them. It refuses the four bad inputs under "Input 1" with the right position. 100,000 random strings neither panic nor give a coordinate that is not finite.
2. Sizes: unset 120×24; `h=20` 100×20; `w=60` 60×12; `w=fill` in 400 gives 400×80; unset in a stretching row of 300 stays 120×24; 30×30 stays 30×30 with the icon centered.
3. A scene without vectors serializes byte for byte as before, with the same `sourceSceneKey`.
4. Pixels of the 14 icons at 1x and 2x against exact coverage (16×16 supersampled): each icon has at most 3 % of its box off by more than 8/255 in the PNG export, and no icon is worse than Chromium's own picture; ink within 1 %. A test pins the hashes. (Changed on 2026-12-28: the limit was one against Chromium's picture, which is up to 19 % off itself.)
5. Fill plus stroke at `opacity:0.5` blends as one picture. Even-odd does not leak into the next node. A gradient fill spans the node's box.
6. `direct_random_tests` draw vectors, whole and in strips, and stay within 8/255 of the layered picture.
7. SVG export of a frame and of a single vector shows what Chromium draws for the original paths (8 % at 1x, 5 % at 2x, ink 2 %), and the PNG passes AC 4 against exact coverage of the exported file; the single one has no nested `<svg>`.
8. The preview shows resting, hover and theme colors, and a `fill` animation. A `d` cannot add markup.
9. The function that adds `VECTOR_NOT_DRAWN` reports a scene once, skips hidden vectors and is called only in the Chromium branch. `paintScene` in `renderer/` issues no drawing call for a vector. The notice shows with the notice bar off.
10. Recorded for the three sheets: draw time of the web engine, one `vello_cpu` export, and the size of the engine WASM before and after. Encoding the icon sheet takes at most 1.5 times the glyph sheet.

### Phase 2 — Authoring and reading (L, about 1,300 lines, 30 files)

The kind becomes available. Agents can already reuse an icon through a `comp` frame around it
(`g.stroke=$pri`). Update `PLAN.md` with the approved addition in this PR.

- `crates/scene-input`: `model.rs` (`NodeKind::Vector`), `props_catalog.rs` (three keys, scopes for
  `stroke`, `radius` and `clip`), new `validate/vector.rs`, `validate/{properties,prop_keys,refs,states,stroke,node}.rs`.
  `Box` must stop including the new kind, or it would accept `shadow`.
- `crates/node-memory`: `checks.rs` (parent rule); generators and parity cases in tests.
- `crates/server`: `ocd/{parser,node}.rs`, `ocd/print/node.rs`, `reads/{tree_nodes,compact}.rs`,
  `reads/tree_ocd/{facts,resolve}.rs`, `reads/find/`, `schemas.rs`, `schemas/operations.rs`,
  `capabilities.rs`, `props_doc.rs`, `skills/`.
- `web/src/components/{Icon,Inspector}.tsx`; the three sheets in `pan_bench` (`--sheet vector|text|rect`),
  which seeds a real project.
- Docs: `CONTRACT.md`, `SERVER.md`, `ARCHITECTURE.md`, `VIEWER.md`, `INTERACTION-STATES.md`, `RESOLUTION.md`, `BACKUP.md`.

AC:
1. Every row of the error table but `props.svg` (phase 4) is a test with field, node, `opIndex` and OCD line; a failed batch leaves no revision.
2. A token used only in one entry of `path`: changing its type or deleting it fails as for `fill`, and a theme switch recolors the icon.
3. A state's `stroke:{color}` keeps the resting width in `render_frame`, the preview and `resolvedStates`.
4. Vectors in the random batches of the differential tests: node memory and `Candidate` agree on results and errors. Bundles, duplicates, past revisions and PostgreSQL round-trip.
5. A tree read in each format contains no path data and gives its size; `properties:["path"]` returns it. `resolved={…}` never contains it. Existing contexts without vectors keep their bytes.
6. Every test of the byte budget passes with unchanged caps; the PR lists the numbers.
7. On a `vello` server one MCP session draws the 14 icons, looks at them with `preview`, and exports one as SVG. On a `chromium` server with its worker the same session gets `VECTOR_NOT_DRAWN` in every place the table under "Frozen paths" names.
8. Desktop, sheets with 1,980 icons in view, on a quiet machine, three runs in turn: pinching at 100 % and 50 % stays within 16.7 ms at p95 and within 1.5 ms of the sheet of glyphs.

### Phase 3 — An icon is its own component (M, about 450 lines, 18 files)

- One helper for "is a component master" in `scene-input`, used in `instances.rs`,
  `validate/{properties,lookup,override_targets,instance_checks}.rs`, `validate/delta/{facts,enclosed}.rs`
  and `node-memory/src/props.rs`, which all ask for a frame today. The expanded root takes the
  **master's** kind instead of always `frame` (`instances.rs`, `properties.rs`).
- `component` for frames and vectors; `icon` in `ocd/{parser,node}.rs` and `ocd/print/node.rs`;
  `props_doc/instances.rs`, `COMPONENTS.md`, `author-frame.md`, `ocd.md`.

AC:
1. The example under "Reuse" compiles, and `s2` is one scene node `vector` of 16×16 with width 2 in the color of `pri`, also under another theme.
2. `layout`, `theme`, `clip`, `radius` and `shadow` on such an instance fail and name the key.
3. A Button master with `use#ic search`: `ic.stroke=$pri` recolors it, and a hover state on `ic` works.
4. An instance of an icon directly under a page fails like the icon itself. Children under it fail: it has no slots.
5. Deleting a used icon gives `COMPONENT_IN_USE`; cycles, depth and `INSTANCE_LIMIT` count as before; delta and full validation agree.
6. Component frames behave and print as before; `icon` lines compile back to themselves.

### Phase 4 — SVG markup and files (M, about 900 lines, 14 files)

- `crates/server/src/vector/`: `markup.rs` (elements and inherited attributes, iterative),
  `shapes.rs` (shapes to path text), `paint.rs` (colors, the one-color rule), `mod.rs`. `roxmltree`
  moves from the development dependencies to the dependencies of the server.
- `domain/batches.rs`: after OCD and JSON operations are joined, before storage; also for `dryRun`.
- `crates/storage/src/inbox.rs` and `backend/handle/inbox.rs`: a purpose for vectors with its own limit.
- `author-frame.md`, `SERVER.md`.

AC:
1. Files of Material Symbols become vectors that pass phase 1 AC 4 against the browser's picture of the original file. They only fill, in one color, so strokes, circles, transforms, several colors and the one-color rule are tested with SVG markup written for the tests from the data in `crates/vector/fixtures/icons.json`, by the same comparison. The exact path text of six is pinned in a test. No `svg` key reaches storage.
2. One-color files take `$ink` from the line, whether they fill or stroke; the rocket of the fixtures keeps its colors and its black part.
3. Each refused construct has a test with element and line. A DTD, 33 levels, 1,025 elements and 65 KiB fail in under 50 ms. 9,000 nested `<g>` do not overflow the stack.
4. A missing file, a symlink, `../` and an absolute path outside fail with the codes of batch files, on SQLite and PostgreSQL.
5. A replay with the same file returns the stored result; with a changed file it is a conflict.
6. The result lists stroke and fill icons, at most 20, and no path data.

### Phase 5 — Desktop inspector and layers (S, about 200 lines, 6 files)

After the inspector work in progress is merged: it changes the same files.

- `ui/inspector/sheet.rs`: a "Vector" section with view box, fill rule, stroke with cap and join, and
  the path as a block that copies whole; a vector component reads "Component".
- A "shapes" symbol for the layers, from Material Symbols, drawn as an outline as the hand is
  (`src/ui/outlines.rs`), so the bundled font needs no new subset.

AC: no authored key of a vector is missing or listed twice (`sheet_tests.rs`); a list shows one row
per entry; selection, covers and PNG/SVG export of an icon work in a scripted run of the app.

### Separate PR — `vello` as the default backend (Task 34 phase 4 step 1; S, about 120 lines)

- Change: `Dockerfile` (`ARG`), `compose.yaml`, the comment in `compose.postgres.yaml`,
  `scripts/app.mjs` (two places), `scripts/native/build-release.sh`, `backend.rs` (`build_default`),
  the `--help` text, `crates/server/tests/backend_config.rs`, and the docs that say "default `chromium`".
- **Breaks otherwise:** the three probes in `deploy/kubernetes/base/app.yaml` run `node`, which the
  `vello` image does not have. Use the `bash` check of `compose.yaml` there.
- Effect: no Node or Chromium in the image, about a quarter of the memory, PNGs up to 64 Mpx, and
  dashes, stroke lists and vectors in them. Nothing is stored: job caches live in the process.
- **Compare first,** in three steps. (1) `node spikes/native-paint-parity/run.mjs --vello
  --without-inter`: no feature group is worse than in `docs/PURE-RUST-EXPORT.md`. (2) The 12 frames
  of the board in `web/tests/repaint-fixture.mjs`, rendered by a server of each kind and compared
  frame by frame with `compare` from `spikes/native-paint-parity/compare.mjs`; report the share of
  pixels off by more than 8/255 and look at the worst frame. The script for this is new and small;
  `export-bench.mjs` only compares time and memory. (3) `docker build` with both values, which Task 34
  never ran, and `docker/smoke.mjs` against each image.
- **Go back:** `FAGENT_RENDER_BACKEND=chromium docker compose build`. Setting only `RENDER_BACKEND`
  on a `vello` image stops at startup and names both variables.

## Results

### Phase 1, Rust half (2026-12-28)

Where the code differs from the plan above, or fills in what it leaves open:

| What | How it is | Why |
| --- | --- | --- |
| Default fill | Decided per entry: `#182230` when neither the node nor that entry states a `fill` or `stroke`; `"none"` is a statement. The scene does not contain it | The HTML preview reads it so, and a first stroke in a state then replaces it |
| Entry stroke without a color, on a node without a stroke | Paints nothing; layout accepts it | Same as the preview. Phase 2 may refuse it |
| A state's `stroke` | `jobs/states.rs` merges it over the resting one. Phase 2 also merges in `resolve_props`; doing it twice changes nothing | Phase 1 works by itself |
| Size | A fixed or unset side gives the other one before Taffy runs; only a side that fills or is a percentage is measured. No `aspect_ratio`. A frame in which a vector fills across a stretching stack that hugs is laid out twice: the first time says how long the stack is, the second has the side that follows (`settle`) | With it Taffy makes a 30×10 box of a square icon 30×30, although both sides are given |
| Dashes | Also at most 65,536 periods per scene, then solid. The mean opacity counts the caps | 2,048 legal paths with 4,096 periods each would take gigabytes |
| Outline tolerance | 1/4,096 of the view box, but at least a ten-thousandth of the path's own size | A path of 100,000 units in a tiny view box would be cut into any number of pieces |
| Reach | A path that ends more than 1,000,000 px away from its node's box is not drawn by Vello. `VECTOR_OUTSIDE_VIEW_BOX` reports it | The same |
| Subpaths without a length (`M5 5h0`, `M5 5z`) | A dot with round or square caps; nothing when dashed | Browsers do so, and icon sets use it. `kurbo` draws nothing |
| Covered area | Subpaths inside one another count by the fill rule, strokes by length × width; within 0.08 for all test icons | The sum of \|area\| gives 1.0 instead of 0.28 for an icon with holes |
| Diagnostics | `VECTOR_OUTSIDE_VIEW_BOX` shares the scene's limit of 20 with the glyph warnings and comes after them | One icon in 25 places would push a missing glyph off the list |
| `5.` in path data | Refused | SVG 2 and Chromium do not take it; `kurbo` does |

### Phase 1, both halves together (2026-12-28)

**Curves become lines before Vello gets them** (chosen during the work, approved by the user on
2026-12-28; only vectors, everything else keeps its pixels). `fagent_vector::flatten` draws each line as far as it stays within the tolerance, over as
many curves as that takes, and then moves the points between so that the lines enclose what the path
does. The tolerance is 0.08 device px at the large end of a 19 % step, one value for the viewer and the
export: 0.09 gives 3.7 % on one icon, and finer ones look no different (0.04: 0.7 %).

| 14 icons at 24 px | Worst icon at 1x | At 2x | Ink at most | Lines at 1x / 2x |
| --- | --- | --- | --- | --- |
| Vello's own curves (0.25 px) | 31.6 % | 16.0 % | -4.0 % | |
| Each curve cut by itself, 0.08 px, points on the curve | 12.9 % | 5.0 % | -1.2 % | 1,564 / 1,980 |
| As it is now, 0.08 px | 1.6 % | 1.4 % | -0.6 % | 1,080 / 1,434 |
| Chromium | 19.3 % | 11.5 % | -4.3 % | |

**Strokes that meet are joined.** With exact lines `bell` still had 1.4 % too much ink: four dark
pixels where three open strokes begin at one point, each with a round cap. Vello adds up what edges
cover of a pixel. Now ends that meet become one stroke, and a cap that lies inside another stroke is left out;
both cover the same area.

**Lost shapes.** Vello 0.4 loses whole shapes with a cubic that is almost straight
(linebender/vello#2104): 19 of 200,000 random shapes with one gentle curve, half of them symmetric S-curves on a grid. As
lines none is lost; the two reported shapes are pinned. Glyphs of OpenType fonts with cubics still go
to Vello as curves.

**Limits.** 1,024 lines per curve while it is followed; a scene keeps at most 1,048,576 line
elements (56 MiB), beyond that they are made for each draw; below 16 px an icon keeps the lines it has
at 16 px. Where edges of two shapes cross inside one pixel (the calendar at half a pixel), Vello
still counts it twice.

**One layout, three pictures.** `web/tests/vector-scenes.mjs` lays out a frame with 23 vectors in
Rust and compares the preview with the server's PNG (at most 2.6 % off, ink 1.0 %) and SVG (equal),
at rest, hovered and pressed. The preview drops the note of a Chromium server about its PNG. The
note and the web notice both leave out what is hidden or faded out by `opacity:0`.

**AC 10.** Encoding a sheet of 1,980 vectors (14 icons in turn) against one of 1,980 glyphs,
3840×2160, Apple M5, load average 2.7 to 4.0. Medians; the ratio is the range over the runs. The
sheets are drawn in turn, so that other work on the machine slows all of them.

| | Vectors | Glyphs | Ratio | Ratio with Vello's curves |
| --- | --- | --- | --- | --- |
| Desktop, 5 strip threads, 100 % / 50 % | 1.6 / 4.0 ms | 1.1 / 2.8 ms | 1.43 / 1.42 | 1.65 / 1.80 |
| Web, WebGPU, 100 % / 50 % | 7.2 / 4.5 ms | 4.8 / 3.1 ms | 1.47–1.52 / 1.45 | 1.69–1.73 / 1.84 |
| Web, WebGL2, 100 % / 50 % | 6.7 / 4.2 ms | | 1.47–1.49 / 1.45–1.50 | 1.69–1.71 / 1.83 |
| Web, `vello_cpu`, 100 % / 50 % | | | 1.48–1.51 / 1.48 | 1.71–1.73 / 1.90 |
| Native `vello_cpu`, 100 % / 50 % | 3.1 / 3.0 ms | 2.2 / 2.1 ms | 1.42–1.44 / 1.40–1.42 | 1.67 / 1.87 |

So the limit of 1.5 holds on the desktop and natively. On the web at 100 % it is reached:
the median is 1.50, with single runs up to 1.52, which the user accepted on 2026-12-28. A screen with 50 icons takes
about 0.2 ms for them on the web and 0.04 ms on the desktop. Making the lines takes 3.2 µs an icon:
a sheet of 1,980 different icons needs about 6 ms more in the one frame in which a zoom reaches the
next step. The sheets here do not show that, since they repeat 14 icons.

The engine WASM grew from 5,863,417 to 6,087,427 bytes (Brotli: 1,309,453 to 1,355,884). One
`vello_cpu` export of the vector sheet takes 84 ms, one of the glyph sheet 75 ms.

### Phase 2 (2026-12-28)

Where the code differs from the plan above, or fills in what it leaves open:

| What | How it is | Why |
| --- | --- | --- |
| `"none"` as the node's `fill`, and in a state | Accepted, although "as on boxes" would refuse it | Phase 1 draws it, and outline icons usually come with `fill="none"`. A `stroke` of `"none"` on the node fails: leave it out |
| A stroke without a color | Refused in an entry and in a state when the vector has none either: `Stroke requires color` | It would be invisible. Phase 1 left this open |
| Entries of `path` | Objects only. A list in the place of one (`[["M0 0h5"]]`) fails at `props.path[0]` | Layout would read it by position |
| `opacity` of an entry | Takes a number token too | As the node's |
| Order of errors | The resting `stroke` is checked before the states that take it over | Its mistake would be reported at a state |
| Fields | Everything new is named from `props.` on. An error of the node's `fill` keeps the field it has on boxes (`color`, `tokenId`) | The same checks |
| Kinds in the property docs | "all but page" and "all but vector". "frame, vector" comes with `component` in phase 3 | |
| Master definitions in reads | They leave `path` out as well, although they have every other prop whatever `properties` asks | An icon in a library is a master's child |
| An unquoted path in OCD | `path=M0,0h5` is one value, commas included; with spaces it fails, and the error repeats 40 characters at most | |
| Deleting a token (AC 2) | No operation deletes one. Tested: a type change in a commit, and a project from which the token is gone | |
| `reads/find/`, `props_doc.rs` | Unchanged: `find_nodes` compares kinds by name and returns what is asked for | |

**Byte budget.** No cap was raised. "Before" is the table above.

| | Before | Phase 2 | Cap |
| --- | --- | --- | --- |
| `tools/list` | 32,160 B | 32,178 B | 32,768 |
| Connect text | 4,079 characters | unchanged | 4,096 |
| Discovery workflow | 86,944 B | 86,942 B | 87,048 |
| `author-frame.md` | 11,845 B | 11,785 B | 12,000 |
| `implement-frame.md` | 13,700 B | 12,771 B | 13,700 |
| `props.md` | 8,133 B | 8,654 B | 9,000 |
| `instances.md` | 3,656 B | 3,632 B | 4,000 |
| `capabilities` | 6,440 B | 6,879 B | 7,000 |
| `ocd.md` (text) | 4,096 B | 4,055 B | 4,096 |

106 B are left in the workflow. All cuts of "Byte budget" are taken; the section on icons in
`author-frame.md` shows a `comp` around a `vector` until phase 3 replaces it.

**AC 7.** `node spikes/vector-parity/session.mjs vello|chromium` runs the session. The frame with
the 14 icons reads back as 1,169 B; their path data has 8 KB.

**AC 8** is met, measured on 2026-12-28 on the state after phase 5: three runs in turn, offscreen, 3840×2160, Apple M3 Pro,
load average 1.4 to 2.0. Whole frame while pinching, p50 / p95 in ms; no frame of any run took more
than 16.7 ms (the longest 15.5).

| 1,980 per sheet | At 100 % | At 50 % |
| --- | --- | --- |
| Vectors | 8.2 / 10.9, 7.9 / 10.0, 7.7 / 11.0 | 10.1 / 12.7, 10.1 / 12.5, 10.1 / 12.1 |
| Glyphs | 8.7 / 12.0, 8.2 / 10.4, 8.3 / 11.0 | 10.6 / 12.2, 9.4 / 12.6, 9.7 / 11.1 |
| Rounded rectangles | 6.6 / 9.3, 7.1 / 10.3, 7.5 / 9.2 | 9.5 / 11.6, 9.4 / 11.5, 9.4 / 12.4 |

At p95 vectors are at most 1.0 ms above the glyphs of the same run (limit 1.5). Of the frame the board takes the UI thread
4 to 6 ms, with glyphs 4 to 5. The sheets repeat 14 icons, and a real window was not measured.

```sh
for kind in vector text rect; do
  cargo run --release -p fagent-desktop --example pan_bench -- --sheet $kind   # rows "pinching at 1", "pinching at 0.5"
done
```

### Phase 3 (2026-12-28)

Where the code differs from the plan above, or fills in what it leaves open:

| What | How it is | Why |
| --- | --- | --- |
| The helper | `is_component_master(kind, props)` in `scene-input/src/props.rs`, and the same as a method of `Node`. `node-memory` uses it too | |
| Keys a vector does not take, on an instance | Checked against the kind of the master before anything is resolved: `props.radius`, "'radius' does not apply to an instance of `search`, which is a vector; put the instance in a frame for that". `allowedKeys` has the instance keys that remain | The check of the expanded node would list `path` and `viewBox`, which an instance does not take, and say that instances support `theme` |
| The same keys in an override (`ic.radius=4` from outside a button) | Fail at `props.overrides.ic.radius` with the message of a vector | Overrides are checked on the expanded node, as before |
| Children of an instance | Fail at `parentId`: "Instance `x` takes no children: its master `search` is a vector, which has no slots" | The message for a master without slots says to mark a frame `slot:true` |
| Under a page | The error of the icon itself, also when an instance is moved there or a changed `componentId` points at an icon | |
| Targets inside an icon (`use#s search lens.stroke=…`) | Refused by the compiler with line and column when the `icon` is in the same source | Nothing goes into an icon, so all its descendants are known. A `comp` without children still leaves this to storage |
| `w=fill` on an icon in a parent that hugs it | Refused at commit like any child's. A component frame is still exempt from this check, wherever it stands | An icon always has a parent. Accepted, the frame that holds all icons would fail to render (`LAYOUT_INVALID`), as it does today with a component frame in a hugging group |
| Path data of an instance | An instance inside a component definition had it in `resolvedProps` of the JSON forms. It is taken out there too; `pathBytes` stands at the icon only | Found by the test of all read forms |
| An expanded read | The instance is a line of the kind it is drawn as: `vector#s2 16x16 stroke=$pri,2 // path=45B` | |
| `componentId` in `instances.md` | "ID of a component"; the row of `component` gives the kinds "frame, vector" | Bytes |

As for component frames inside a frame, an instance takes `x` and `y` from its icon when it states
none; they only count under a `free` parent. And because an icon never sits on a page, the OCD
source of a frame that uses icons of another frame places them under `@in <that frame>`: to copy it
to another project, that frame has to be there.

**Byte budget.** No cap was raised.

| | Phase 2 | Phase 3 | Cap |
| --- | --- | --- | --- |
| `tools/list` | 32,178 B | unchanged | 32,768 |
| Connect text | 4,079 characters | unchanged | 4,096 |
| Discovery workflow | 86,942 B | 87,031 B | 87,048 |
| `author-frame.md` | 11,785 B | 11,740 B | 12,000 |
| `props.md` | 8,654 B | unchanged | 9,000 |
| `instances.md` | 3,632 B | 3,752 B | 4,000 |
| `capabilities` | 6,879 B | 6,893 B | 7,000 |
| `ocd.md` (text) | 4,055 B | 4,080 B | 4,096 |

16 B are left in the workflow, so the sentences on SVG files in phase 4 need a cut of their own size.

Checked: the tests under "Verify" for phases 2 and 3, with the same failures as the commit before
(the same 44 tests in the server, storage and node-memory crates and their dependencies, on a
machine without the Chromium worker, and `summary_matches_…` of `fagent-engine-wasm`), 59 seeds of the
random projects, both sessions of `spikes/vector-parity/session.mjs`, whose icons are components
now, and the storage test of vectors on a temporary PostgreSQL. Not measured: the
speed of a board with instances of icons, which draw as the vectors of phase 1 do.

**AC.** 1–4: `crates/scene-input/tests/vector_components.rs` and, over MCP with pictures,
`crates/server/tests/vector_components.rs`. 5: both, the counters in
`validate/delta/facts_tests.rs`, and random batches with icons in
`crates/node-memory/tests/differential.rs`, where both engines accept and refuse the same ones.
6: `ocd/print/tests.rs`, `ocd/tests_shorthands.rs` and random projects whose vectors are components.

### Phase 4 (2026-12-28)

`svg` works on `create_node` in OCD (`vector` and `icon`) and JSON, from markup and from inbox files.
The rules as an agent or client meets them are in [SERVER.md](../docs/SERVER.md#svg-markup-and-files-as-vectors).
Where the code differs from the plan above, or fills in what it leaves open:

| What | How it is | Why |
| --- | --- | --- |
| Color of the line | `fill` or `stroke`, either of them, colors a one-color file in all its paint, in states too; both together are taken as written | Who writes the line does not know which paint a file uses |
| A file that fills and strokes in one color | Stays recolorable: its IDs are in both lists of the result and count once | Each key recolors its part |
| Merging | Only neighbors of equal paint whose subpaths do not meet, judged by their boxes; strokes of one opaque color always | As one path, shapes that overlap cut holes into each other. `palette-outlined` stays two entries |
| A dot that is filled and stroked | The fill is left out where the stroke covers it, so `stroke` alone recolors the icon | Icon sets draw dots so. The search has a fixed budget per file (`MAX_LOOKS`): a dozen round dots. Later ones keep their fill, which is the same picture |
| Dots smaller than their stroke | `crates/vector` fills the hole that kurbo leaves in the outline, for vectors with `path` too | Found by the picture tests. Chromium leaves it open; the standard does not |
| `opacity` in a file | Around everything it is the node's, unless the line has one. On a part it is a factor of the paint; refused where boxes of shapes inside meet, or one fills and strokes | An element fades as one picture, an entry of `path` does not |
| Size | `width` and `height` of the `<svg>` are written to the node when they differ from the view box and the line has neither | Files of Material Symbols draw on 960×960 |
| `path`, `viewBox`, `fillRule` beside `svg` | Refused | The file gives them |
| Refused besides the list above | Units and `%`, `transform` on the `<svg>`, `transform-origin`, `mix-blend-mode`, an XML stylesheet, a background; on a stroke `vector-effect`, `paint-order`, `stroke-dashoffset`, `pathLength` and a miter limit where they would show | Each would be another picture |
| More limits | 64 attributes per element, 32 namespace declarations, 2 MiB of markup per batch with each use of a file counted | `roxmltree` compares attributes with each other; 500 files of 64 KiB would be 32 MiB |
| `roxmltree` recurses | A scan before it counts levels, elements and attributes | 1,000 levels fill a stack of 2 MiB |
| Errors | All at `props.svg`, up to eight wrong icons at once (`otherErrors`); also beside mistakes of the OCD source | As for other independent failures |
| The list on a replay | Made from the request, as `autoIds` | A replay hashes the converted operations, so the list is the same. A file that is gone fails with `FILE_NOT_FOUND`, as a batch file |
| `svg` in an override, a state or `responsive` | Not converted; storage refuses it as an unknown key, without its value | Tested for an override only |

**The wrong key on an instance.** The list says which key recolors an icon; nothing prevents the
other. `fill` on an outline icon fills what its lines enclose. `stroke` on a solid one adds an outline
one view box unit wide: visible on 24 units, a fortieth of a pixel on the 960 of Material Symbols, so
the icon seems not to change. It never vanishes: a solid icon that neither the line nor the file gives
a color has `fill:"#182230"` stored. (Corrected before the pull request: it had no `fill` at first, the
stroke took the place of the default one, and only that thin outline was left.) `author-frame.md` says
that the other key does not recolor. Pinned in `crates/server/tests/svg_icons.rs`.

**Byte budget.** No cap was raised.

| | Phase 3 | Phase 4 | Cap |
| --- | --- | --- | --- |
| `tools/list` | 32,178 B | unchanged | 32,768 |
| Connect text | 4,079 characters | unchanged | 4,096 |
| Discovery workflow | 87,031 B | 87,016 B | 87,048 |
| `author-frame.md` | 11,740 B | 11,725 B | 12,000 |
| `props.md`, `instances.md`, `capabilities`, `ocd.md` | | unchanged | |

| Removed from `author-frame.md` | Still said in |
| --- | --- |
| Step 5 of "Write batches": when `changedCount` and `collateralIds` replace `changedIds`, and what they are; that `dryRun:true` returns the same without committing, for a destructive or uncertain edit | Description of `apply_batch`; the connect text for `dryRun` |
| The long example path of the search icon; `check` stands in its place | Not needed |

32 B are left in the workflow.

**What a conversion costs.** Optimized test build (`opt-level` 2), the slowest of about 200 kinds of
markup, as whole batches of 500 icons or 2 MiB; the command is at the test
`full_batches_are_converted_in_time`:

| Batch | Time |
| --- | --- |
| 500 files with dots of many curves | 0.79 s |
| 33 files of 62 KB, turned shapes without area | 0.31–0.41 s |
| 84 files of 25 KB, 850 faded shapes that are apart | 0.37 s |
| 130 files with one path of 16 KB, filled and stroked | 0.07–0.08 s |

Before the budget for dots the last kind took up to 9.5 s. Conversion runs beside the async reactor and
before the writer lock.

**What a stroke costs.** The "about 4 ms" of the plan was too low, and so were the 93 ms noted here at
first. A longer search found 16 KiB that took 574 ms to outline: `M2 1s-.1 0 5 1z`, 1,092 times. kurbo
makes up to 500 pieces of a curve whose first or last control point lies on its end, and 2 to 10 of
most curves of an icon. The rest went into joining open subpaths and into looking for the holes of dots.

Now work is counted (`crates/vector/src/coarse.rs`): 16,384 for a path, 524,288 for a scene, in the
order of its nodes, as for dashes. A subpath that takes more than is left is stroked along lines,
with round joins and miters: at most 0.2 of 24 units off in the tests when a scene has nothing left,
and not to be seen before that. Whether it does is tried out, curve by curve, when the worst case would
be too much; before the review the worst case decided, so a line of 257 ordinary curves was a polygon.
A bevel becomes round there. The 14 icons and all other SVG paths in
the repository keep their outlines bit for bit, but for two of these when they are dashed very finely.

| Release build, machine not quiet | Before | After |
| --- | --- | --- |
| `M2 1s-.1 0 5 1z`, one path of 16 KiB | 574 ms | 14 ms |
| 1 MiB of them, 64 paths | 37 s, by arithmetic | 0.40 s, 179 MiB of outlines |
| 1 MiB of small paths of 64 open subpaths (1,664 B each) | 20 s, by arithmetic | 0.25 s |
| The slowest 1 MiB found now: 40,329 closed paths of 26 B | 1.1 s, by arithmetic | 0.58 s |
| The 14 icons, strokes 2 wide | 0.23 ms | 0.24 ms |

Drawing such a scene is not limited by this: 1 MiB of the first path in a view box a thousandth of
its size takes 3.4 s to paint.

**No error after all: curves that mirror themselves.** For a while it was noted here that kurbo strokes
such curves, as the roof of `lucide-house`, up to 3 of 24 units off. That was a mistake of the
measurement: the outlines are right, and nothing was changed. What is wrong is kurbo's `winding`, which
the measurement asked whether a place is covered. For a cubic that is its own mirror image about a
vertical line the factor of t³ in y is what rounding leaves of 0, and `solve_cubic` divides by it. With
the same outline as fine lines none of 2,520 such curves is wrong, turned ones included, and pixels of
`vello_cpu` are within 21/255 of exact coverage for 30 of them. No painter asks `winding`; the search for
hidden fills in `crates/server/src/vector/merge.rs` does, without another result in 648 dots. The tests
ask lines now.

**AC.**

| AC | Where, and what is missing |
| --- | --- |
| 1 | `node spikes/vector-parity/files.mjs`: 75 files, 14 of Google's and 61 of our own, on a real server against the original in Chromium. 67 are within the limits; the 8 others and why are in its README. **Three two-tone icons are over them**, accepted by the user, see below. Path text: `real_files_keep_the_text_of_their_paths`. No `svg` in any file of the project: `every_kind_of_batch_stores_only_what_the_markup_converts_to` |
| 2 | `svg_icons.rs`, stored props and scene in two themes; the rocket is written as SVG from `icons.json` |
| 3 | `markup_tests.rs`, `markup/limits_tests.rs` (50 ms, 9,000 and 21,000 groups on a stack of 256 KiB, 40,000 random changes without a panic) |
| 4 | `svg_input.rs`, `postgres_batch_file_inbox.rs`; `crates/storage/tests/inbox_svg.rs` on both engines |
| 5 | The same two, and `the_key_covers_what_the_file_converts_to` |
| 6 | `no_answer_repeats_the_markup` with all 14 files, `a_result_lists_twenty_icons_by_the_keys_that_recolor_them` |

Checked: all tests of `fagent-server`, `fagent-storage`, `fagent-scene-input`, `fagent-node-memory` and
`fagent-vector`, with the same 44 failures as before phase 3 on a machine without the Chromium worker;
59 seeds of the random projects; the PostgreSQL tests under "Verify" on a temporary cluster.

**Decided by the user** on 2026-12-28, after phase 5:

| What | Decision |
| --- | --- |
| `palette-twotone`, `savings-twotone` and `home-twotone` are over the limit of AC 1 (8.0 %, 5.2 % and 1.4 % off at 1x). Two translucent shapes share an edge there, and each covers its part of a pixel | Accepted as they are. The first two are closer to exact coverage than Chromium's own picture (13.7 % and 5.7 %); `home-twotone` is not (0.3 %), but is within 3 % |
| A `clip-path`, elements of other namespaces and a `<!DOCTYPE svg …>` were refused | Accepted where the picture stays the same; the rest is refused as before |

**Files of drawing programs** (decision 8). The rules are in [SERVER.md](../docs/SERVER.md#svg-markup-and-files-as-vectors).

| What | How it is | Why |
| --- | --- | --- |
| A clip | Left out when all ink inside lies in its rectangle, strokes included, give or take a thousandth of the view box (`markup/clip.rs`, `reach.rs`) | A vector is not cut at its view box, which the question to the user took for granted: a clip as large as that can still cut ink that FAgent would paint |
| Ink of strokes | Worked out from the path, not from the outline that painters fill | That outline is coarser on large paths, so a clip that cuts could pass |
| Where the answer is not exact | Refused: a dash counts as if it could end anywhere, a square dot as if it were turned, a fill as if a line without area painted; more than 4,096 segments near an edge get no answer | Never another picture without a word |
| `style`, `script` and animations | Refused wherever they stand | They act on the whole file. A `style` in `metadata`, `title`, `desc` or a hidden group used to pass without a word |
| HTML elements | Still refused | A page draws them |
| `<!DOCTYPE svg …>` | Blanked out before parsing; `allow_dtd` stays off | The parser never reads one |

Checked against Chromium with 3,700 random clips, turned and scaled ones included, by drawing each file
with and without its clip, whose edges were put close to the ink on purpose: none was accepted that
cuts. About one in six of those that cut nothing to be seen was refused. In the 1,400 that were looked
at for the reason it was a dash, a square dot, a shape without area or a tip too thin to be seen. The
slowest batch found takes 0.2 s to convert, below the 0.8 s of the table above.

**Still refused** from these programs: `mask` (Figma, also around Google's symbols), `<style>` with
classes, a clip made of `<use>` and a `<!DOCTYPE>` with entities (Illustrator), and any gradient in
`<defs>`, also one that nothing uses (Inkscape). `markup/programs_tests.rs` has whole files as Figma,
Inkscape, Illustrator, Sketch and Affinity write them. They were written by hand; no real export has
been tried.

**Not verified:** a release build of the whole server with SVG files; files of other icon sets than
Google's as they are published (their constructs are in the 61 own files); PostgreSQL beyond the
tests named above.

### Phase 5 (2026-12-28)

The inspector and the layers as a user meets them are in [DESKTOP.md](../docs/DESKTOP.md#window-tabs-and-tray).
Where the code differs from the plan above, or fills in what it leaves open:

| What | How it is | Why |
| --- | --- | --- |
| Files | The words of a vector are in `inspector/vector.rs`; `inspector/reader.rs` came out of `sheet.rs`, which had 513 lines. `hand.rs` became `outlines.rs`, for both outlines | |
| `fill` | Under "Layout", as on every node; `"none"` reads "None" | One place for one property |
| Lengths of the stroke and the view box | Without "px" and not rounded; the tooltip of a stroke's length says what it counts | They are in view box units, which may be hundredths |
| An entry of a list | One row with its paints and its own opacity: a filled square is a fill, a ring a stroke. Width, cap, join, dash and fill rule are in the tooltip. Without a paint of its own it shows the start of its path | One row per entry, and a click copies the path data |
| A part of a stroke | "Stroke width" when it has no color; an empty `dash` reads "Solid" | An instance states only what it changes |
| A key without words in a stroke or an entry | The whole property stays under "More properties" | Nothing disappears silently |
| States | "Changed" in the list of changes, JSON under "More properties", as on every node | No section has words for them |
| What several instances change on one node | Strokes, layouts and states are merged as expansion merges them, for every kind | Before, the outer instance hid the states of the inner one |
| The symbol | At 0.9 of the size it is asked for. One texture per icon and size | Its outline reaches further out than the symbols beside it. The layers and the inspector show it at different sizes at once |
| A component icon in the layers | As any vector | A component frame looks like any frame there |

**AC.**

| AC | Where |
| --- | --- |
| No key missing or listed twice | `every_key_of_a_vector_stands_in_one_place` in `sheet_tests.rs`, over all keys of `allowed_props`: each alone and among the others |
| One row per entry | The same test; `an_entry_says_its_own_paint_and_its_note_all_of_it` in `vector.rs` |
| Selection and export | `an_icon_is_selected_on_the_board_and_exported_from_the_inspector` in `tests/core.rs`; what is in the files: `an_icon_and_its_instance_are_files_of_their_own` in `tests/export.rs` |
| Covers | `tests/covers.rs`, by the pixels of an icon and of a recolored instance |

Also tested: the link from an instance to its icon, a path of 16 KiB that is copied whole and never
laid out whole, overrides through two instances, and an icon from an SVG file with a view box of 960
(`an_icon_from_a_file_is_on_the_board_and_in_the_inspector`). The shell was looked at in pictures at
scale 1 and 2: `cargo run -p fagent-desktop --example shell_snapshot -- DIR vector vector-parts …`.

**Not verified:** a real window, so neither the save dialog nor hovering by hand; the desktop's
PostgreSQL tests.

### Review of the whole change (2026-12-28)

Five reviewers, each with the crates of one area, looked at the pull request and fixed what they could
confirm, each with a test that fails without the fix. Nothing was severe: no panic, no unbounded work in
drawing, no way to lose data. What a user would have met:

| Area | Fixed |
| --- | --- |
| SVG files that became another picture without a word | `preserveAspectRatio` with a size in another ratio, `transform-origin:0` and `transform-box`, properties with `-webkit-`, `systemLanguage` and `requiredExtensions` are refused; `color="none"` is passed over and `opacity="inherit"` counted; a dot written `M12 12z` counts as a shape when opacity is judged |
| Colors of an icon from a file, in states and animations | A state or animation no longer paints shapes without that paint, nor turns a fill on that the line turned off; a thinner stroke on hover no longer opens a dot; an animated `fill` on a file that only strokes is refused, as a stroke cannot be animated |
| Drawing | A line of more than 256 curves became a polygon; a tiny turn with round caps left a hole in the line under it; a path far larger than its box vanished when zooming out; an icon in three sizes made its lines anew in every picture (15 ms instead of 5 for 1,980 icons) |
| Layout | A vector that fills ignored `align`; `maxWidth` on a sized one broke its ratio; in a stretching stack that hugs it made the stack as long as the room around it |
| Validation | An icon's path was read again for each instance and theme: 39 s for 9,000 instances of a 16 KiB path in 8 themes, now 0.5 s |
| What agents read | `VECTOR_NOT_DRAWN` could fall off the list of five warnings, or be left out for an icon under a hidden group; `@set b svg.fill=…` works again for a node with the ID `svg` |
| Desktop and HTML preview | Several instances that change one stroke are merged in the order of expansion; a `fill` animation reaches every entry without a fill; `run.mjs` no longer passes when nothing is drawn |

Known and left: a tiny turn with `butt` caps still leaves such a hole (in files too, very rare); an
instance that is given `fill` fills the line art of a picture in several colors; `border`, `padding` and
`box-shadow` on an `<svg>` are ignored; a person who exports a PNG in the viewer of a `chromium` server is
not told that vectors are missing.

Most of the tests that "fail on this machine" in the sections above only lacked
`PLAYWRIGHT_BROWSERS_PATH`: a worktree has no `.runtime/browsers` of its own.

## Decisions and what was rejected

| # | Chosen | Rejected, and why |
| --- | --- | --- |
| 1 | `path` as a string or a list with own paint | Only one path: no two-tone icons or logos. One node per path: a 6-part icon would be 7 nodes of the 2,048 of a frame |
| 2 | `viewBox` defaults to 24×24 | Always required: 6 tokens on nearly every icon, since most sets use 24 |
| 3 | Stroke width in view box units | Pixels: every icon source means view box units, and one outline would not do for all sizes |
| 4 | Round caps and joins by default | SVG's `butt` and `miter`: the common outline sets all write round, 6 tokens each time |
| 5 | Always contain, centered | `fit` modes as for images: stretching an icon distorts its stroke |
| 6 | The vector is its own component | A frame around it: twice the nodes, and colors only through a child's ID. A token type `path`: 17 tokens per use instead of 6, and no shared size or stroke |
| 7 | Text stored as written | A canonical form: rewriting arcs as curves makes paths longer |
| 8 | Reads leave the path out | Always print it: 20 icon masters would add more than 5,000 tokens to each read of a frame |
| 9 | `svg` is converted and dropped | Store SVG as an asset: no token colors, and a sanitizer for good |
| 10 | Markup and files come through `create_node` | A new tool: costs bytes in every session and a second call |
| 11 | Own scanner, `kurbo` for geometry | `from_svg` alone (see "Input 1"). `usvg`: a large dependency that resolves CSS, text and links we refuse anyway |
| 12 | No schema or scene version bump | See "Older versions" and "Scene contract" |

## Risks

- **An icon recolored with the wrong key.** `fill` on an outline icon fills it. The skill, the
  `svg` list in the result and the preview show it; nothing prevents it.
- **Agents write paths from memory and get them wrong.** The preview shows it. Files are the
  better way, which is why phase 4 matters.
- **Frames keep 2,048 nodes.** Phase 3 needs one node per icon, so a dense screen fits.
- **`crates/desktop` changes elsewhere.** Phases 1–4 touch only `examples/pan_bench` there, which is
  being changed too: rebase that file last.
- **Byte budget.** 34 B are left. Other tasks that add text before phase 2 use them up; run the size
  tests first.
- **A kind that some painter forgets.** Tests compare kinds as strings in several crates, and the
  compiler finds only the `match`es on `NodeKind`. Search for `"image"` and `"rectangle"` before
  finishing phases 1 and 2.

## Out of scope

A path editor, boolean operations, text on a path; paths, markers, gradients or masks in strokes;
animated paths and stroke colors; `drop-shadow`; `path` overrides on instances; SVG as an image
asset; import from a URL; `currentColor` in exported files; bundled icon sets; drawing vectors in
Canvas2D or Chromium. Finer curves for text: a decision of its own, with the
numbers above.

## Verify

```sh
# Phase 1
cargo test -p fagent-vector -p fagent-layout -p fagent-paint-core
cargo test -p fagent-paint-vello --features export ; cargo check -p fagent-paint-vello --features gpu
cargo test -p fagent-server --lib svg ; cargo test -p fagent-server --lib states
cargo test -p fagent-server --test export_svg --test states_render --test native_exports
cargo test -p fagent-engine-wasm -p fagent-scene-wasm ; cargo test -p fagent-desktop
node spikes/vector-parity/run.mjs ; npm --prefix web run test:vector     # Playwright's Chromium
cargo run --release -p fagent-engine-wasm --example paint_bench -- --sheets --runs 41   # quiet machine
node spikes/vello-gpu/icon-sheets.mjs --runs 60                          # after npm run build:engine-wasm
cargo run --release -p fagent-engine-wasm --example paint_bench -- --sheets --runs 1 --write DIR
cargo run --release -p fagent-desktop --example sheet_bench -- DIR       # with the app's strip threads
npm --prefix web run typecheck && npm --prefix web test ; npm run check:renderer && npm run test:renderer
# Phases 2 and 3
cargo test -p fagent-scene-input -p fagent-node-memory
cargo test -p fagent-storage --test vectors            # with TASK19_POSTGRES_URL and --include-ignored also PostgreSQL
cargo test -p fagent-server --test vector_authoring --test vector_reads
cargo test -p fagent-server --test vector_components
OCD_SEEDS=1..60 cargo test -p fagent-server --lib random_projects_with
node spikes/vector-parity/session.mjs vello ; node spikes/vector-parity/session.mjs chromium
cargo test -p fagent-storage --test prop_catalog --test paint_props --test states --test instances --test bundle_roundtrip
cargo test -p fagent-server --lib ; cargo test -p fagent-server --test tool_schemas --test skill_layer --test props_reference --test ocd_source --test ocd_context --test compact_context
cargo test -p fagent-server --test tools_budget --test discovery_workflow -- --nocapture
# Phase 4
cargo test -p fagent-server --lib vector ; cargo test -p fagent-server --lib batches
cargo test -p fagent-server --test svg_input --test svg_icons --test batch_file_ocd ; cargo test -p fagent-storage --test inbox_svg
cargo test -p fagent-server --test postgres_batch_file_inbox -- --ignored   # with TASK19_POSTGRES_URL, a temporary database only
cargo test -p fagent-storage --test inbox_svg -- --ignored                  # the same
CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo test -p fagent-server --lib -- full_batches --ignored --nocapture
node spikes/vector-parity/files.mjs                                         # built server, Playwright's Chromium
# Phase 5
cargo test -p fagent-desktop
cargo run -p fagent-desktop --example shell_snapshot -- DIR vector vector-parts vector-component vector-instance vector-changes vector-file
# Every phase
cargo clippy --no-deps -p <touched crates> --all-targets -- -D warnings ; cargo fmt --all --check
scripts/check-public-content.sh
```

Compare any failure with the base commit: tests that need the Chromium worker fail without it.
