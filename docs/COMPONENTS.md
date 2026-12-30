# Components and instances (P24)

Reusable components use a frame with `component:{name}` and ordinary authored
children, or a single `vector` with `component:{name}` (an [icon](#icons)). Place an `instance` with `componentId` and optional `overrides`
keyed by master descendant ID. The lists below follow `INSTANCE_KEYS` and
`OVERRIDE_KEYS` in `crates/scene-input/src/instances.rs`.

- Instance keys (all but `componentId`, `overrides` and `slotId` patch the expanded
  root): `componentId`, `overrides`, `slotId`, `name`, `x`, `y`, `width`, `height`, `minWidth`,
  `maxWidth`, `minHeight`, `maxHeight`, `visible`, `theme`, `fill`, `stroke`,
  `shadow`, `radius`, `opacity`, `states`, `clip`, `layout`, `responsive`.
- Override keys (per master descendant): `text`, `fill`, `visible`, `styleId`,
  `assetId`, `adjust`, `name`, `stroke`, `shadow`, `effects`, `blendMode`, `mask`, `isMask`, `rotate`, `flip`,
  `repeat`, `states`, `opacity`, `radius`, `cornerSmoothing`, `clip`,
  `textDecoration`, `textTransform`, `textAlign`, `letterSpacing`, `fontFeatures`, `fontVariations`, `textWrap`,
  `maxLines`, `textOverflow`, `width`, `height`, `minWidth`, `maxWidth`, `minHeight`, `maxHeight`, `layout`,
  `responsive`.

`stroke` and `layout` merge key by key (a `layout` patch's `breakpoints` replace
the master's whole list), and so do `adjust` and a `textDecoration` without a `line`: one with a `line` is a look of
its own. `states` merges per state; every other key replaces
the master value. So `{"inner":{"width":164,"layout":{"justify":"center"}}}`
keeps the inner row's padding and gap, and an instance's own `layout:{"padding":8}`
moves the master's children. A patch changes the base rule only: at a width where a
master breakpoint applies, that full rule still wins, so patch `breakpoints` as well.
`responsive` (Task 58) replaces the whole list too: on the instance it replaces the master
root's list, in an override the descendant's list, and override entries cannot set `x` or `y`
(position stays master-only). Precedence follows the same rule: at a width where a master
`responsive` entry applies, its values beat an overridden base value (`width`, `visible`, ...),
so patch the `responsive` list as well. A master root's own list applies to its instances,
never when the master frame (or a page-level instance) is the rendered scene root, so
a page-level master root's entries cannot set `x` or `y`, and nor can a page-level instance's own entries.
A stroke patch `{"dash":[4,2]}` dashes the master stroke (it needs one width and color on
every side, also after later master edits); `{"dash":[]}` draws a dashed master stroke solid.
Use `[]`, not `null`: a merging write (`update_node` `merge:true`, OCD `@set`) deletes a
`null`, so the instance would stay dashed; `null` stored by a replacing write also means solid.
A stroke list (Task 55) is one value: a list patch replaces the master stroke (object or list)
whole, an object patch over a master list replaces the list (so it needs its own `color`), and
`stroke:[]` clears every stroke on that instance. `update_node` `merge:true` behaves the same
(RFC 7386: a list is not a record).
Font keys (`fontSize`, `lineHeight`, `fontId`, `fontWeight`, `fontStyle`), `x`/`y` of
descendants and structure stay inherited from the master. A merged size is validated
where the node is placed, so a `fill` inside a hug axis still fails under
`props.overrides.<id>.width`.

A `text` override follows the same space collapse as authored text: leading and
trailing spaces of each paragraph do not render, and `get_design_context` reports
`TEXT_SPACE_COLLAPSED` for the virtual node (`<instanceId>/<descendantId>`). Shift
text with padding instead of spaces: a `layout` override on its parent, or the
instance's own `layout` when the parent is the master root.

The master root is not an override target: set its props on the instance itself,
next to `componentId` (`overrides.<masterRootId>` fails and lists the instance
keys). A key `<nestedInstanceId>/<descendantId>` reaches through an instance nested
in the master (`btn/label`; deeper paths such as `card/btn/label` alike): expansion
hands the nested instance every outer override under its ID, and the outer patch
wins key by key over the nested instance's own override. Validation walks the path
segment by segment (each segment but the last must be an instance inside the master
named so far), so editing a nested master so that a path dangles fails that commit
with the closest path as `suggestion`. The root of an instance of a frame is
a frame and clips its children like any frame; set `clip:false` on the instance (or
an override `clip:false` on a descendant frame) to paint a child, stroke or shadow
past its edge. Full authoring rules are in `skill://fagent/instances.md`. Render, inspect and image export use expanded nodes
with stable virtual IDs such as `row3/cmpRow-q`; writes to those IDs fail with
`INSTANCE_CHILD_READONLY` (notes are the exception: `create_note`/`update_note` accept a
virtual `nodeId`; see `docs/SERVER-OPERATIONS.md` Notes). Change the instance's `props.overrides`: `update_node`
replaces the whole object unless `merge:true`; OCD `@set x overrides={…}` merges per
descendant (`"<id>":null` removes one, `overrides=null` clears all before the statement's
descendant writes such as `t.text=`, `{}` changes nothing).

In a row or column with `align:"stretch"` whose cross size hugs its content, a
cross-axis `fill` (`height:"fill"` in a row) stretches the child to the line. This is
how an instance replaces a fixed master height to match its tallest sibling; with a
definite cross size `fill` stays 100% of the parent.

`get_design_context` defaults to `instances:"reference"`: each master referenced
within `depth` appears once as a paged `components` entry `{name, rootId, nodes}`
(including nested dependencies; see `SERVER.md`), while
instance leaves expose `componentId`, `overrides`, `childCount` and, when computed,
`computed:{bounds,children:{"row3/cmpRow-q":{bounds,lines}}}`. Choose
`instances:"expand"` for all virtual nodes. Compact resources cover definitions and
overrides, including style/token/font/asset dependencies across themes. Outline and
subtree list an instance with its slot content (below) as authored children; a
virtual-child scope reads that child directly.
`find_nodes` supports `kinds:["instance"]`, `properties:["componentId"]` and, with
`instances:"expand"` (or a scope on the instance), effective overridden child text; its
default `"reference"` skips virtual children and counts them in `skippedInstanceMatches`.
Snapshot/bundle storage remains authored. Cycles/depth >8,
invalid override kinds/refs and an expanded project >1,000,000 nodes are rejected
atomically; deleting an in-use master returns `COMPONENT_IN_USE` with `count` and
up to 20 `instanceIds`. No new MCP tool is added.

## Icons

A `vector` with `component:{name}` is a component without a frame around it (Task 61, phase 3).
An instance of it expands to **one** node, of kind `vector`, under the instance's ID, so the
instance's own keys recolor and resize the icon:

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

`icon` is OCD for a vector with `component`, as `comp` is for a frame; `name=` is the name of the
component and defaults to the ID.

- `stroke` merges key by key, so `stroke=$pri` keeps the icon's width, cap and join; `states`
  merge per state as everywhere, and a state's stroke is filled up from the resting one of the
  instance. `fill` replaces the node's fill; entries of `path` with a paint of their own keep it.
- `path`, `viewBox` and `fillRule` are neither instance nor override keys. For another icon in
  each use of a component, place the icons in a [slot](#slots).
- `layout`, `theme`, `clip` and `radius` do not apply to a vector and fail at
  `props.<key>` with the keys that remain in `allowedKeys`. Put the instance in a frame for them.
- An icon has no descendants and no slots: `overrides` have nothing to name, and a child of an
  instance fails at `parentId`.
- An icon stands in a frame or group, never directly under a page (`parentId`), and neither do its
  instances, whether created, moved or pointed there by a changed `componentId`.
- Inside a master an instance of an icon is a descendant like any other: with `use#ic search` in a
  button, `ic.stroke=$pri` on an instance of the button recolors it.
- It counts as one component level and one node; `COMPONENT_IN_USE` protects it while used.

## Slots

Task 59 (FB-24), first slice. A master descendant `frame` with `slot:true` is a slot.
It must be empty in its master and renders as its own box (fill, stroke, min size); it
is not the master root, and instances override its paint, layout or `visible` like any
descendant (`overrides.body.layout`). The children of an instance fill its slots: each
is an ordinary authored node with `parentId` set to the instance and `slotId` naming a
slot of the instance's master (required; there is no default slot):

```json
[{"op":"create_node","id":"body","kind":"frame","parentId":"dialog",
  "props":{"slot":true,"width":"fill","layout":{"mode":"column","gap":8}}},
 {"op":"create_node","id":"msg","kind":"text","parentId":"d1",
  "props":{"slotId":"body","text":"Delete this file?","fontFamily":"Inter","fontSize":14,"lineHeight":20}}]
```

Expansion places slot content under the slot's virtual node `<instanceId>/<slotId>`
with its authored IDs, so it is laid out by the slot's (possibly overridden) layout and
its size checks (`fill`, percentages, wrap) use the slot, not the instance. Its theme
scope is the placement's too: the slot and its master ancestors, then the instance's own
`theme` or else the master root's, then the instance's ancestors. Two parents
follow: authored reads (snapshot, outline, subtree, reference context) report the
instance; scenes, the engine input, `instances:"expand"`, `inspect_layout` and
`find_nodes` report `<instanceId>/<slotId>`. That virtual node is read-only: creating
under it fails with `INSTANCE_CHILD_READONLY`, whose message names the `slotId` route.
Slot content is edited, moved, reordered and noted like any node; deleting the instance
deletes it (its notes in `deletedNoteIds`), and duplicating the instance copies it
(`slotId` unchanged). An instance `childCount` counts virtual nodes only. An instance of
the same master inside slot content is no cycle (Card in a Card body); it counts one
nesting level toward the limit of 8. OCD lines indented under a `use` line become its
children (`slotId=body`) without size defaults.

`VALIDATION_FAILED` at the end of the batch, with node context: a child of an instance
without `slotId`, or naming no slot of its master (`props.slotId`; the message lists the
master's slots, `suggestion` the closest); `slotId` under a non-instance parent
(`props.slotId`); `slot` that is not `true`, outside a master, on a master root, on a
frame with children, or a child added to a slot (`props.slot`); a component master
anywhere inside slot content (`props.component`). A master edit that
deletes, moves or unmarks a filled slot fails naming the child. Not supported yet: slot
content of an instance inside a master (`parentId`, "not supported yet"), so a master
cannot pass a slot through to its own instances; fallback content; filling a nested
instance's slot by path.

## Interaction states

Expansion preserves the master root's `states` on each placed instance and each
master descendant's own declarations on its virtual child. Theme refs resolve
after expansion. A child never receives a parent's state override implicitly.
An instance may author its own root `states` and `overrides.<childId>.states`; both
merge per state over the master declarations (a key set for `hover` replaces only
that key of the master's `hover`; a state `shadow` array replaces the master's list
whole), and the merged result is validated like authored `states`.

`statesMode:"resolved"` exposes differing variants on instance roots, virtual
nodes in expand mode, and nodes inside reference `components` definitions.
Compact resource reads retain tokens/styles referenced only by these variants.
An override `visible:false` remains hidden in every rendered state and takes no
layout space (CSS `display:none`), like `visible:false` on any node below the scene
root. State preview and geometry semantics follow
[Interaction states](INTERACTION-STATES.md).
