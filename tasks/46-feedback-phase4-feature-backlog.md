# Task 46 — Agent feedback, phase 4: feature backlog

**Priority (user, 2026-11-27):** backlog. Not placed in any order; the user picks items one at a time.
**Status:** Not assigned. Packaged 2026-11-27 from a read-only trace against `main` at `7d71753`. Items are named `FB-n` after the maintainer's private feedback log (see [Task 43](43-feedback-phase1-small-fixes.md) "Context"); examples are synthetic.
**How to use:** this file is an index, not one handoff. When the user schedules an item, package it as its own task file (goal, owned scope, branch, AC, verify, outputs), settle its design questions with the user first, and read `docs/REJECTED-APPROACHES.md` before choosing an approach. Mark the item here with the new task number.

## Items

| Item | Feature | Size | Notes |
| --- | --- | --- | --- |
| FB-15 | Text `maxLines` and `textOverflow:"ellipsis"` | M–L | See 1 → [Task 50](50-text-max-lines-ellipsis.md) |
| FB-39 | Dashed strokes | M–L | See 2 → [Task 49](49-dashed-strokes.md) |
| FB-41 | Duplicate a node subtree with new ids | L | See 3 → [Task 51](51-duplicate-subtree.md) |
| FB-24 | Slots: an instance holds authored children | L | See 4 → [Task 59](59-instance-slots.md) |
| FB-25 | Breakpoints that change child props | M–L | See 5 → [Task 58](58-breakpoint-child-props.md) |
| FB-29 | Notes on virtual nodes inside instances | L (S variant) | See 6 → [Task 54](54-virtual-node-notes.md) |
| FB-16, FB-48 | Read and render past revisions | — | → [Task 39](39-render-past-revision.md) (implemented): per-commit before-images, window of 1,000 commits / 64 MiB |
| FB-49 | Render frames above 16 Mpx | L | See 7 → [Task 57](57-large-frame-renders.md) |
| FB-8 | Import assets by URL; larger assets | L | See 8 → [Task 56](56-asset-url-import.md) |
| FB-44 (rest) | Several strokes on one node (border + focus ring) | L | Model-wide; the state shadow is Task 45 item 3 → [Task 55](55-multiple-strokes.md) |
| — | Small optional improvements | S | See 9 → [Task 48](48-feedback-conflict-keys-export-config.md) |

1. **Text truncation (FB-15).** Today `capabilities.rs` ~42 says "no … ellipsis or maxLines". Validation in `validate/text_props.rs` and `props_catalog.rs` (`maxLines` ≥ 1, `textOverflow` `clip|ellipsis`); layout in `crates/layout/src/text_lines.rs` and `model/text.rs` (truncate to `maxLines`, hug height = lines × lineHeight, re-measure the last line with "…" using the fit loop of `crates/text/src/wrap.rs`; a new measure request and a scene/renderer version bump); diagnostics must not flag truncated lines. Questions: the ellipsis glyph when the font lacks U+2026; per grapheme or per word. `docs/REJECTED-APPROACHES.md` forbids new features in the Chromium worker and the Canvas2D fallback: decide whether those paths get it or the feature is Vello/native only.
2. **Dashed strokes (FB-39).** `validate/stroke.rs` ~28–40 accepts color/width/align only; the model is `crates/layout/src/model/stroke.rs`. Vello paints borders as filled rings (`crates/paint-vello/src/stroke.rs`); a dash can be built with kurbo's dashed stroke-to-fill on the centreline, offset for inside/outside, without changing the `Painter` trait. Questions: `style: dashed|dotted` (maps to CSS) or `dash:[on, off]` (SVG-like); uniform width only; same Chromium/Canvas2D question as item 1.
3. **Duplicate a subtree (FB-41).** → [Task 51](51-duplicate-subtree.md). No copy operation exists (`crates/scene-input/src/model/requests.rs` ~4–60). A new JSON op `duplicate_subtree {id, prefix|newId, parentId?, index?}` applied in `validate/candidate.rs` (which holds the node map), plus OCD `@dup`. Expanding it in the server before storage was rejected during the trace: the compiled body would depend on stored state and break idempotency. Touches node-memory batch rows, the page guard and delta validation. Questions: id scheme within 128 characters; remapping links/`flowStart` inside the copy; copying a master (new name?); notes not copied; return an id map.
4. **Slots (FB-24).** Implemented (first slice): `slot:true` marks an empty master frame, and instance children with a required `slotId` are placed by the expander under `<inst>/<slotId>` with their authored ids; instances inside masters take no slot content yet. → [Task 59](59-instance-slots.md)
5. **Breakpoints for child props (FB-25).** Implemented: a per-node `responsive` list of up to 8 `{maxWidth, props}` patches (visible, x, y, size, min/max), chosen by the render viewport like `layout.breakpoints` and applied in scene-input. → [Task 58](58-breakpoint-child-props.md)
6. **Notes on virtual nodes (FB-29).** Implemented: a note on a virtual `nodeId` (`card/title`) is stored on the authored instance with `virtualPath`; a path whose master child disappears is kept and flagged `virtualPathMissing` by reads. → [Task 54](54-virtual-node-notes.md)
7. **Large renders (FB-49, FB-13).** Implemented: native `export_nodes` PNGs up to 64,000,000 px, drawn in row bands and streamed into the PNG; `render_frame`, viewports and Chromium stay at 16,000,000 px. → [Task 57](57-large-frame-renders.md)
8. **URL import and larger assets (FB-8).** Implemented: `import_asset` takes a public https `url` (single asset, behind SSRF guards and the `FAGENT_URL_IMPORT=off` switch), and assets may be up to 24 MiB (base64 stays 10 MiB). → [Task 56](56-asset-url-import.md)
9. **Small optional improvements.** → [Task 48](48-feedback-conflict-keys-export-config.md). `REVISION_CONFLICT` could add `conflictKeys` (the keys that actually conflicted; `changedIds` lists everything since the base, `crates/server/src/reads/changes/conflict.rs` ~31–45) (FB-6); export TTL and budget configurable by flag or env, and a note that budget eviction can end a URL before `expiresAt` (FB-11).
