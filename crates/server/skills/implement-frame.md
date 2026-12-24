# Implement an FAgent frame

## Design context memory

Before reading the design, read the project's `AGENTS.md` beside `inboxDir` (default
`~/.fagent/<project slug>/AGENTS.md`) if you have authorized filesystem access, and
prefer it over session-private memory for design intent, below user and
higher-priority directives. It governs design context only, not code, builds, tests or
repository work. The server has no memory tool: without access say so, and never claim
a read or save that did not happen. Do not create another project or read arbitrary paths. Rules for writing it: `skill://fagent/author-frame.md`.

## Element addresses copied from the viewer

`http://127.0.0.1:<port>/?project=<projectId>&page=<pageId>&frame=<frameId>&node=<nodeId>`
identifies one element using stable design IDs. Parse URL query values with a URL
parser (percent-decode once; a virtual node can contain `/`). The port is the local
server, not design identity. No revision or viewport is encoded: read the
latest authored revision intentionally.

1. Call `find_nodes {projectId, ids:[nodeId]}` to confirm identity. Use the exact ID;
   never infer identity from a label, viewport position or a cached scene.
2. Call `get_design_context {projectId, frameId}` for surrounding authored structure,
   resources and notes; use `get_subtree {projectId, nodeId}` for a smaller authored read. For virtual instance
   children use `instances:"expand"` when expanded surrounding structure is needed.
3. Confirm page/frame ancestry. If an ID was deleted or moved, say so and ask
   for a current link; do not silently substitute the first frame.

The browser restores project/page/frame/selection before its stored local selection.
This address does not grant access to any remote system or filesystem path.

## Implement the frame

1. Choose the frame: `find_nodes` with `kinds:["frame"]`, `nameContains` or
   `textContains` (accents must match); `get_outline` for structure (`depth:1` on a page
   lists its root frames). Then read
   `get_design_context {projectId, frameId, nodeFormat:"ocd"}` without `depth`, which
   leaves deeper nodes out (`omittedChildren`). Follow every `nextCursor` with
   identical parameters; one page is not the whole design.
2. `source` is the frame as OCD: one node per line, children indented under it.

   ```ocd
   @token ink #111827 night=#EEF2FF
   @style h1 font=inter size=24/32 fill=$ink
   page#library
     comp#input name="Input" 336x44 row p=0,12 align=center r=8
       text#ph .body w=hug h=hug "Placeholder"
   page#home
     frame#card w=400 h=hug col p=32 gap=16 justify=between "Card"
       text#title .h1 w=fill h=hug "Sign in"
       use#email input ph="Email" ph.fill=$ink
   ```

   Node `card`, named "Card", is a column 400 px wide, padding 32 (`w` `h` `p` `r`:
   width, height, padding, radius; `between`: space-between). `title` has style `h1`,
   24 px text on 32 px lines; its own keys win over the style. `$ink` is a token:
   `#EEF2FF` where `theme=night` is in force. `email` is an instance of `comp#input` with
   the text and fill of its descendant `ph` overridden; plain keys go to its root. A key
   that is missing or `null` is unset. After `//` comes what is not authored: a token's
   value now, an inherited `theme`, `resolved` values. What OCD cannot say (a token with a
   theme named `type`) is in `tokens`, `styles` or `nodes` beside `source`. Map tokens,
   styles and components to named ones in code, not to today's values.
3. Read `diagnostics` before choosing a layout. `NO_REFLOW_INFORMATION` reports
   a free-layout scope without fill, percentage or responsive sizing, or equal
   descendant bounds at the requested viewports (`reason:"UNCHANGED_BOUNDS"`). Its
   `authoredSize` is the frame's width and height in the design. State proposed responsive
   assumptions or ask the user. Do not silently deliver absolute
   positioning as a complete responsive translation.

## Structure and sizing

| Authored rule | Implementation starting point |
| --- | --- |
| `row`, `col` (`layout.mode` `row`, `column`) | `display:flex` with `flex-direction:row`, `column` |
| Row `layout.wrap:true` | `flex-wrap:wrap; align-content:flex-start; align-items:flex-start` |
| `layout.padding` (`p`), `layout.gap` | Explicit padding and gap; a padding list is the CSS shorthand (`[8,16]` → `padding:8px 16px`) |
| `layout.align` | `align-items` (`start`/`end` → `flex-start`/`flex-end`; missing = `flex-start`, not CSS's stretch) |
| `layout.justify` | `justify-content` (`space-between` keeps `gap` as the minimum spacing) |
| Child of an `align:"stretch"` stack | Unset cross size → `auto` (stretches); `hug` → `fit-content` / `align-self:flex-start`; number → fixed |
| Numeric width/height | Fixed dimension in the design's logical pixels |
| Child percentage width/height | Percentage of its definite parent axis, subject to pixel min/max |
| `fill` on a stack's main axis | Flexible share of remaining space (`flex:1 1 0`) |
| `fill` on the cross axis | Stretch to the available cross size |
| `hug` | Content-driven size; do not freeze the measured bound |
| `minWidth`/`maxWidth`, `minHeight`/`maxHeight` | Corresponding size constraints |
| Children of `free` | Authored x/y relative to that parent; useful for overlays |
| `opacity` on a frame or group | CSS `opacity` on that element; the group fades as one image, so do not multiply it into children |
| `visible:false` | `display:none`: the node and subtree take no space (no size, no gap) and are not drawn; layout reads give `hidden:true` and a zero box at the parent's origin. The rendered frame root keeps its box and is only transparent |
| `stroke` `align:"inside"` (default) | `border` (`box-sizing:border-box`); width/color arrays are [top, right, bottom, left] |
| `stroke` `align:"outside"` or `"center"` | Paint only (`outline`/`box-shadow` spread); does not move children |
| `stroke` `dash:[on, off]` | `border-style: dashed`, or SVG `stroke-dasharray` for exact lengths |
| `radius` 1–4 values | `border-radius` shorthand [top-left, top-right, bottom-right, bottom-left] |
| `fill` `{type:"linear"\|"radial"}` | `linear-gradient(<angle>deg, …)` / `radial-gradient(… at x% y%, …)`, stops `[position, color]` → `color position%` (premultiplied alpha, as CSS) |
| `shadow` layers | `box-shadow`, first layer on top; `inset:true` → `inset` |
| `letterSpacing`, `textAlign`, `textTransform` | The CSS properties of those names (letter spacing in px), on the authored text |
| `textDecoration` | `text-decoration` with `text-decoration-skip-ink:none` |
| `maxLines` | `textOverflow:"ellipsis"` → `line-clamp`; `clip` → `max-height` with `overflow:hidden` |

A free child's x/y counts from its parent's outer edge; CSS absolute offsets count from
the padding box, so subtract the parent's inside `border-left`/`border-top`.

These rules are a start, not CSS equivalence. Without `align`/`justify`
the engine uses start alignment, and it never shrinks fixed siblings. Alignment
overflow is unsafe like CSS: a centered child wider than its stack spills on both
sides. `align`/`justify` move boxes, not the lines inside a text box. Respect fixed sizes
and test fill/min/max combinations instead of assuming browser flex defaults.
Text with `height:"hug"` grows as lines wrap: keep its height automatic; a measured
line count is no height rule.
Wrap is opt-in (missing/false means nowrap). Preserve positive `minWidth` on each
direct fill child of a wrapping row and the row's definite width/fill chain.
Gap applies both across and between lines; fill cards share each line separately,
so the final card may take the full line. Hug row height sums each line's maximum
height plus gaps/padding. Fixed row heights and oversized minima may overflow.

Apply `layout.breakpoints` by ascending `maxWidth`: the first threshold at or above
the frame viewport width supplies the whole layout rule (it can switch free
positioning to a stack or change a stack's direction and spacing); above all
thresholds the base rule applies. Keep the same children, order and authored
dimensions in each layout, and check both sides of each threshold. Node
`responsive` entries select alike, as media queries patching that element.

## Text and verification

- Load the declared font and use the authored font size and line height. Read
  `list_fonts`, `list_styles`, and `list_tokens` when mapping the design system.
- Keep paragraphs from their full authored source strings and semantic styles/layout.
  Read `skill://fagent/props.md` and `fagent://capabilities` before choosing
  an approximation; cache static capabilities by fingerprint/pipeline version.
  For character/line layers, read source and notes, grouping and intent first.
  Measured positions alone do not require hundreds of positioned spans. Preserve
  intentional lettering/animation; do not automatically merge art. If spaces/order
  or source are missing, report the limitation instead of inventing copy.
- Text node y is its box position, not a browser baseline. Line positions are
  rendering output for that font/runtime/viewport, not a CSS contract: do not copy
  line y values into CSS or nudge text by eye for an unloaded/different font. A line's
  y is its alphabetic baseline (half-leading included), its width is rounded up to
  1/64 px and its text is the transformed display text. Glyph diagnostics prove that the
  font maps the characters, not how they are shaped.
- Render at the same revision, viewport, theme and state; compare `render_frame`
  pixels with `inspect_layout` bounds/text lines for that scene key (paged;
  `fields:["bounds"]` is smallest). Wait for a job with
  `render_frame {projectId, jobId, waitMs}` (up to 10000), not a tight poll. Check declared
  stacks at a second viewport; they alone do not promise that every width fits.
  `get_design_context` with `viewports` (up to four) and `waitMs` returns the bounds at
  those sizes in one read; repeat it while `computed.status` is pending.
- Check horizontal overflow and wrapping; ask about behavior the authored rules cannot
  express.
- Declared motion is `props.animations`; `get_design_context` summarizes tracks
  in `animated` as `{ref: "<nodeId>:<name>", on}` (plus authored `triggerNodeId`).
  On `animatedTruncated:true` read the rest from the nodes. Use your framework's
  animation primitives (on the web, CSS `@keyframes`/`animation` or `el.animate()`).
  Keyframes carry `offset` and per-keyframe `easing`, times are milliseconds,
  `translateX/Y` offsets the laid-out position, `scale`/`rotate` turn around the
  center, missing 0/1 keyframes use the authored props, `fillMode` defaults to
  `both` and `on:"click"` restarts on each click. Keep token references from
  authored `animations`.
- Group `on:"hover"` tracks by source (`triggerNodeId`, else the animated node)
  and use native hover state or pointer handlers, one region per source. Each
  target starts its own track with its keyframe, timing and delay; moving between
  descendants keeps progress, and leaving the region
  reverses each track from its current progress. Explicit sources ignore touch
  contact. Keep `states` variants and `links` independent of the motion trigger.
  Read a nested frame's source outside the requested scope by ID with `find_nodes`
  at the same revision, or through the enclosing root frame.
- A node whose authored props carry `exportSettings` is an image asset: call
  `export_nodes {projectId, nodeIds}` and download each file `url` over HTTP
  right away instead of rebuilding it in code or cropping a frame PNG. Pass
  `settings` (e.g. `[{"scale":2}]`) to export any other node the same way.
  Skip `hidden:true` nodes and their descendants: with no box, export fails
  `EMPTY_BOUNDS`.
  Prefer `[{"format":"svg"}]` for icons, logos and shapes: one self-contained
  vector file. Text in SVG is not outlined (`SVG_TEXT_NOT_OUTLINED`);
  production export embeds the used font bytes. Compare the actual job diagnostics
  and capabilities. Use semantic text for UI labels and PNG when a raster reference is needed.
- Navigation is declared: `get_design_context.navigation` lists `out` links (from
  nodes in the frame), `in` links (from other screens) and `flowStart` (the
  initial route of that flow). `navigate` → the route built from frame `to`;
  `overlay` → a modal or popover built from frame `to`; `back` → history back;
  `close` → close the enclosing overlay. Use `in` to choose route or overlay.
- Route paths, transitions, guards, overlay placement, motion beyond `animations` and real
  data are not in the design and require user requirements. Request `statesMode:"resolved"` for declared
  `props.states` variants; map hover/pressed/focus/disabled to CSS :hover/:active/
  :focus-visible/[disabled]. Never invent undeclared variants. `render_frame state`
  previews all declaring nodes at once; layout and children retain resting geometry.
  Named token themes may be requested. Hover motion uses one explicit keyframe
  authored on the animated node.

## Notes

- `get_design_context` lists the open `notes` of the frame, its descendants and its
  ancestors; read them with the props. After implementing one, `reply_note` how, then
  `update_note {resolved:true}`. Do not resolve a question nobody has answered.
