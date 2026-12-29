# Author an FAgent frame

This page and `skill://fagent/ocd.md` (the batch syntax) are enough for most designs.
Read another resource when its case comes up, not up front:

| Case | Resource |
| --- | --- |
| A property or value not given here, before a workaround | `skill://fagent/props.md` |
| Component masters, instances, overrides, slots | `skill://fagent/instances.md` |
| Motion | `skill://fagent/animations.md` |
| Hover, pressed, focus and disabled looks | `skill://fagent/states.md` |
| JSON `operations` instead of OCD | `skill://fagent/json-operations.md` |
| What PNG, HTML preview or SVG export cannot show | `fagent://capabilities` |

## Project design memory

Before reading, inspecting, editing or authoring a design, read the project's
`AGENTS.md`: `<data root>/<project slug>/AGENTS.md`, beside `inboxDir`, by default
`~/.fagent/<project slug>/AGENTS.md`. Use the selected project's confirmed root and
slug (a project ID or viewer link is not a path); never guess a root, read other
paths or create a project to get memory.

If it is missing and you may write, create it from the requirements and decisions the
user confirmed: concise design intent, tokens, styles, fonts, components, layout
rules, constraints and exceptions. Never invent a palette, font or decision to fill
it. Update it when the user confirms a design change. It covers design work in FAgent
only: keep activity logs and coding, build, test or repository rules out of it.

Prefer it over session-private memory for design decisions, below the user's current
instructions and higher-priority directives. The server has no tool for it: without file
access say so and use the design context you have.

## Write batches

1. Change designs with the MCP tools, not with a JS, shell or HTTP client of your own.
   This does not limit application code, tests, or files in the inbox and design memory.
2. For a new project use `create_project`, then a page, a root frame and its
   descendants. Before editing one read `get_outline` and the scoped context;
   `find_nodes` finds a node by name, visible text, kind or ID.
3. Plan containers and sizes before placing nodes. Reuse tokens, styles, component
   masters and instances before copying trees: near-identical items (rows, cards, tabs)
   are one `comp` and a `use` each, overriding the size, style or text that differs.
   `theme` on a frame or instance selects a token scheme for that scope: the nearest
   scope wins, the render/export theme is the fallback, and at least one token must
   declare it. Keep scheme differences in tokens and text/style overrides.
4. Send 1–500 ordered operations as one atomic batch with your own IDs, a stable
   `idempotencyKey` and the `expectedRevision` of the read or commit it is based on.
   An error names the node, field and current value; `otherErrors` has the failures it
   does not cause (`alsoLines`: where one repeats; `moreErrors`: there may be more). Fix
   them all, then resend without rereading. After a lost response replay the exact body;
   never change a body under a key that committed.
5. A result names at most 20 `collateralIds` of `collateralCount`. `dryRun:true`
   reserves no key.
6. Check `concurrent` in the result: up to 20 `{nodeId, key, revision}` that commits
   after your revision wrote and this batch overwrote (`key`: a props key, `placement`,
   `created`, `deleted`, `token`, `style` or `note`; `concurrentTotal`;
   `concurrentUnknown` when that history is gone). If one matters, re-read it
   (`find_nodes {ids}`, `get_changes {sinceRevision}`) and send a follow-up batch with
   a **new** key.
7. `strict:true` rejects a stale revision with `REVISION_CONFLICT` and `changedSince`
   with its `conflictKeys` (changed keys this batch also writes): rebuild from a fresh
   read with a new key, never just raise the revision. `strict` with `pageIds` (every
   page the batch touches; a note's is its node's) conflicts only with changes to those
   pages and their dependencies, but cannot write tokens, styles or `flowStart`,
   delete, reorder or edit pages, delete, reparent or reorder root frames, or add a
   project's first page or root frame.

Split work over 500 operations or 2 MiB into batches with their own keys. Images and
fonts can also be copied from another project (`import_assets`).

## Layout

Use `row`/`column` stacks with explicit `padding` and `gap`; keep `free` for intentional
overlays and decoration, not page content. A root frame has a numeric `width` and a
numeric or `"hug"` `height` (a long page; needs a row/column layout), for example
`{"width":960,"height":720,"layout":{"mode":"column","padding":24,"gap":16}}`. Content
sections are groups with `width:"fill"`, `height:"hug"`. Choose widths on purpose: fixed
for an icon, fill for the flexible area, hug for content.

Stacks align like CSS flexbox, so centering and right edges need no x/y math. `align`
(cross axis: start, center, end, stretch) and `justify` (main axis: start, center, end,
space-between) default to start; `stretch` sizes only children whose cross size is unset:

- Centered: `{"mode":"column","padding":[24,32],"gap":16,"align":"center","justify":"center"}`.
- Toolbar, label … shortcut row: `{"width":"fill","height":48,"layout":{"mode":"row","padding":[0,12],"gap":8,"align":"center","justify":"space-between"}}`.
- Menu whose items match the widest: `{"width":"hug","height":"hug","layout":{"mode":"column","padding":4,"align":"stretch"}}`,
  items `{"height":28,"layout":{"mode":"row","padding":[0,8],"align":"center"}}` with **no** `width`.

Pitfalls:

- Centered content wider than its stack overflows both sides: use start when it may not
  fit. With `space-between`, `gap` is the minimum spacing.
- Do not put fill on an axis where the parent hugs that child: the cycle is rejected.
  Equal-width items in a hug column take the parent's `align:"stretch"`.
- Frames and instances clip their children (groups do not): set `clip:false` on the
  parent to show a child's outside stroke, shadow or overhang.
- A border is one `stroke` (`{"color":"#D0D5DD"}`; per side
  `{"color":[t,r,b,l],"width":[1,1,2,1]}`), never stacked or edge rectangles. The default
  `inside` stroke takes stack space like a CSS border; `align:"outside"` does not.
  Text cannot carry one.
- Fade a whole control (disabled button, keycap) with `opacity` on its group or frame,
  which fades as one image; do not pre-mix colors layer by layer.
- Mark icons and illustrations that code should use as files with `exportSettings`,
  e.g. `[{"scale":1},{"scale":2}]`.

## Icons and shapes

Draw an icon once, in a frame, as `icon#…`: a `vector` that is its own component. If you
have its SVG file, copy that to the inbox: `icon#search stroke=$ink svg=search.svg`, or
write `svg="<svg viewBox='0 0 24 24'>…</svg>"`. Else use `path`, SVG path data in a 24x24
`viewBox` by default: `icon#check stroke=$ink,2 path="M20 6 9 17l-5-5"`. `use#s search`
places it, `use#s search 16x16 stroke=$pri` resizes and recolors it. Outline icons take
`stroke`, solid ones `fill`; for files the result's `svg` lists which. The other key
does not recolor. Never build an icon font.

## Responsive frames

Declare the base and the narrow layout together:
`{"mode":"free","breakpoints":[{"maxWidth":600,"layout":{"mode":"column","padding":16,"gap":12}}]}`.
The first inclusive `maxWidth` match on the requested frame viewport (nested containers
too) replaces the whole layout, so each rule states its own mode, padding, gap and
alignment. Stacks place children in authored order, free layout at their x/y. A child's
`responsive` list patches its size, position or visibility by the same rule:
`[{"maxWidth":600,"props":{"visible":false}}]`.

- `width:"50%"` (0%-100%) needs a definite parent axis: numeric, or a fill/percentage
  chain to one. It counts from the parent's content box in a stack, its padding box when
  free. Min/max sizes stay pixels.
- Fixed siblings plus gaps and padding must fit the narrow viewport; an oversized
  minimum overflows.
- Wrapping is opt-in and row-only: `{"mode":"row","wrap":true,"gap":16}` on a definite
  width, with a positive `minWidth` on each direct fill child and hug heights. Gap also
  applies between lines, `align`/`justify` per line, and the last fill card may take a
  whole line. Wrap alone does not make a dashboard with a fixed sidebar mobile. There is
  no column wrap, `alignSelf` or CSS grid.

## Text

Keep copy semantic: one text node per paragraph or label with its full source string,
meaningful spaces and intentional hard breaks. Text needs a font (`fontId:"font_bundled"`
is built in), `fontSize` and `lineHeight`, its own or from a text style. Wrapping
paragraphs use fixed or fill width and `height:"hug"`. Measured line breaks hold for one
viewport: never author them as line or character nodes to match a capture. Indent with
the parent's padding or gap; leading and trailing spaces never render.

Character or line layers are for intentional lettering, wordmarks, monograms and
per-letter motion (a single-character label is fine); keep grapheme clusters and source
copy. A group note starting `Intentional lettering:` exempts it from
`TEXT_FRAGMENTATION_SUSPECTED`; `Intentional overflow:` makes its text overflow
informational. Text diagnostics give bounded examples and are advice, not an order to
change the design; do not merge existing layers without evidence of source and intent.

## Links between screens

- Put `links:[{to:"<root frame ID>"}]` on the clickable node (button, row), not on the
  whole frame unless the entire screen is clickable. One link per `on`; targets are
  checked at the end of the batch.
- Menus, dialogs and sheets are their own root frames, opened with `action:"overlay"`;
  `on:"hover"` only opens an overlay. Back buttons use `action:"back"`, dismiss buttons
  `action:"close"` (no `to`).
- Mark the first screen of a flow with `flowStart:"Main"` on its root frame.
- Deleting a target frame removes links to it; their sources count as changed.

## Check the result

1. Write with `preview` (such as 1024): the changed screens come back as one image in the
   same call, so download files only when you need them. Gray: nothing is drawn there.
   Fix what looks off and the `warnings`; see `pending` frames with `export_nodes` `preview`
   at the same `revision`.
2. `inspect_layout {revision, frameId, viewport}` reads bounds and text lines: check the
   authored size, a second, narrower viewport and both sides of each breakpoint for
   overflow, wrapping and clipping, and look at its `imageUrl` too. Never guess a missing
   measurement.
3. `render_frame` gives a state or the exact pixels.

A free frame does not rearrange its children (`NO_REFLOW_INFORMATION`), and a stack
inside it does not make a frame responsive. Report the widths you checked and any fixed
art, overflow or approximation kept on purpose.

## Notes for intent the props cannot carry

- Put behavior (sticky, scroll), constraints ("fixed width per spec"), approximations and
  effects the renderer lacks (blur, conic gradient, gradient text) in `create_note` on the
  node they concern; never as a text node or an invented property.
- `delete_subtree` drops the notes of deleted nodes.
