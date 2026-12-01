# Task 55 — Several strokes on one node (FB-44 rest)

**Priority:** item FB-44 (rest) of the [Task 46](46-feedback-phase4-feature-backlog.md) backlog, taken with the other Task 46 items on one branch.
**Status:** Implemented on `feat/agent-feedback-backlog` (lead review pending). Result at the end.
**Depends on:** `main` at `bc4a15a`. No other task.
**Owned scope:** `crates/layout/src/model/stroke.rs`, `model.rs` (`SceneNode.extra_strokes`), `scene_builder.rs`, `stroke_tests.rs` (`tree.rs` and `validation/layout.rs` call the same method names and are unchanged); `crates/scene-input/src/validate/stroke.rs`, `validate/states.rs` (`at()` field prefix only); `crates/paint-core/src/validation.rs`; `crates/paint-vello/src/{stroke,prepared,cull,lod,shadow}.rs`, one stroke line in `encode.rs`, tests; `crates/server/src/jobs/states.rs` (+`states_tests.rs`), `ocd/props.rs`, `ocd/set.rs`; small text edits in `props_catalog.rs` (stroke line), `capabilities.rs` (stroke, overrides and status strings), `props_doc.rs`, `props_doc/instances.rs`; `renderer/types.ts` (type only); `web/src/preview/{paintStyle,stateStyles,sceneDom,PreviewStage}`; docs `CONTRACT.md`, `ARCHITECTURE.md`, `VIEWER.md`, `INTERACTION-STATES.md`, `COMPONENTS.md`, `RESOLUTION.md`; the Task 46 row; `docs/agents/LOG.md`.
**Workspace:** branch `feat/agent-feedback-backlog` (one PR with the other Task 46 items). The lead commits and pushes.
**Authority:** as in [Task 49](49-dashed-strokes.md): code, tests and docs on the branch; no deploy; temporary data roots only; no new dependency; no new feature in the Chromium export worker or the Canvas2D/Konva fallback (`docs/REJECTED-APPROACHES.md`). `web/src/engine`, `crates/engine-wasm/src/draw.rs` and `crates/paint-vello/src/text.rs` belong to another lead and are not touched.

## Goal

A box node takes a list of strokes, for example a 1 px inside border plus a 2 px outside focus ring. The Vello viewer, the `vello` export and the HTML preview draw every entry; the other renderers draw the first; capabilities say so.

## AC

1. `stroke` accepts an object or a list of 0–4 objects; each entry passes today's rules. `VALIDATION_FAILED`: more than 4 entries or a non-object entry → field `stroke`; a bad entry → `stroke[i].<key>`; inside a state → `props.states.<s>.stroke[i].<key>`.
2. Token and fill-style references resolve per entry and per theme in resting props, states and `get_design_context` resolved mode. The authored list is returned as written.
3. Scene: `stroke` = the first painted entry, `extraStrokes` = the remaining painted entries in order. Zero-width entries are dropped; `[]` gives neither field. An object (or a one-entry list) gives the same scene node as today. Object-stroke designs keep byte-identical scene JSON and an unchanged `sourceSceneKey`.
4. Row/column insets = the per-side maximum of the inside entries' widths; center/outside entries reserve nothing.
5. `fagent-paint-core` returns `SCENE_INVALID` for `extraStrokes` without `stroke`, more than 3 extras, or any extra failing the existing stroke check.
6. Vello paints each entry after the subtree, outside the node's own clip, bottom to top. For `[inside 1px #000, outside 2px #f00]` the 1 px inner band is black, the 2 px outer band red, pixels beyond untouched. A later entry covers an earlier one where they overlap. `[s]` renders byte-identical to `s`. Per entry, dash and per-side colors work as today. Group opacity counts each entry as one paint. Cull extents and LOD stand-ins include every entry. Inset shadows sit inside the widest inside entry.
7. Instance overrides: a list patch replaces the master stroke (object or list) whole; an object patch over a master list replaces the list (fails at `stroke.color` if it lacks a color); `stroke:[]` clears. The same for `update_node` `merge:true` (RFC 7386) and states (a state stroke replaces all resting entries, `extraStrokes` removed; `[]` clears; `render_frame {state}` shows them).
8. OCD: `stroke=[{…},{…}]` compiles on create and on `@set` (a whole write); `stroke=[]` clears.
9. The HTML preview draws one `.oc-stroke` overlay per entry in order; states restyle per index and hide unused overlays. Chromium export, Canvas2D and `?scene=server` draw only `stroke`. SVG still reports `SVG_STROKE_NOT_EXPORTED`. Capabilities and the catalog say this.
10. The discovery workflow total does not grow (trims offset the additions, no information dropped); `tools/list` is unchanged.

## Decisions

Decided by the lead; open to revision.

| # | Chosen | Alternative |
| --- | --- | --- |
| 1 | `stroke` also accepts a list (polymorphic) | A separate `strokes` key exclusive with `stroke` (doubles state/override/merge rules); one extra `outline:{color,width,offset?}` prop (outside only, one ring, no dashed inside double border) |
| 2 | At most 4 entries | 8, like shadows |
| 3 | Entries overlap at the node edge, each by its own align (Figma model) | CSS-like nesting or an offset per entry |
| 4 | Inside insets use the per-side maximum, not the sum | Sum of inside widths |
| 5 | Scene keeps `stroke` plus an additive `extraStrokes`; no `scene-3`/`web-4` bump (Task 49 Decision 6 precedent); old snapshots read as before | A list in the scene and `scene-4`/`web-5` (breaks every fallback renderer) |
| 6 | Chromium export, Canvas2D/Konva and `?scene=server` draw the first entry; documented, no diagnostic | A `STROKE_EXTRA_NOT_DRAWN` diagnostic |
| 7 | An object override or merge over a list replaces the list | Reject with a hint |
| 8 | `ocd.md` unchanged (byte cap); JSON `stroke=[…]` works without grammar changes | A list shorthand |

Zero-code workaround for older binaries: `shadow:[{spread:2,blur:0,color}]` gives an outside ring (not dashable, paints under the fill). Older binaries reject list strokes (as they rejected `dash`), so a bundle with a list restores only on this version or later.

## Out of scope

Stroke offset/gap, per-entry `@set stroke[1].width`, gradient strokes, strokes on text, SVG strokes, extra strokes in Chromium export or Canvas2D.

## Verify

```
cargo test -p fagent-layout -p fagent-scene-input -p fagent-paint-core
cargo test -p fagent-paint-vello --features export ; cargo check -p fagent-paint-vello --features gpu
cargo test -p fagent-storage --test stroke_props --test instance_schemes --test merge_update --test states --test paint_props_reuse
cargo test -p fagent-server --lib ocd ; cargo test -p fagent-server --lib capabilities ; cargo test -p fagent-server --lib states
cargo test -p fagent-server --test states_render --test stroke_context --test instance_overrides --test tools_budget --test states_strokes --test states_shadow
cargo test -p fagent-server --test discovery_workflow -- --nocapture
cargo test -p fagent-engine-wasm ; cargo test -p fagent-node-memory
cargo clippy -p <touched crates> --all-targets -- -D warnings ; cargo fmt --all --check
web/: npm test && npm run typecheck ; root: npm run check:renderer && npm run test:renderer && npm run test:pipeline
npm run build:engine-wasm
scripts/check-public-content.sh
```

## Result

- All AC met. `StrokeProp` (`One`/`Many`, untagged, `Many` first) carries the authored value, so object strokes serialize as before and keep `sourceSceneKey`; `SceneNode::strokes()` yields `stroke` then `extraStrokes` for paint-core, paint-vello (`stroke::paint` per entry, `inside_edges` for inset shadows, `painted` for group opacity, prepared runs of 4 colors per stroke, cull and LOD over every entry) and the preview (`sceneStrokes`, one `.oc-stroke-<k>` overlay per index).
- Verify: every command above passes, except two failures that also fail on `main` at `bc4a15a` with unchanged files: `fagent-engine-wasm` `summary_matches_the_json_scene_the_canvas2d_path_receives` ("the text overflows the clipping frame"), and clippy `needless_range_loop` in `crates/paint-vello/src/groups.rs` (newer toolchain); clippy with that one lint allowed is clean. Chromium-backed tests (`states_render`, `test:pipeline`) need the Playwright browsers under `.runtime/browsers`.
- Bytes: discovery workflow total 104,998 → 104,995 B (props 21,963 → 21,954, capabilities 13,236 → 13,242); `tools/list` unchanged at 32,413 B. Trims: catalog stroke wording, `statusMeaning` ("paints no pixels", "here"), the SVG paint bullet, the folded instance merge sentences, and the dash "(Vello only)" note now stated once in `restrictions.stroke`. `implement-frame.md`, `author-frame.md` and `ocd.md` are unchanged.
- Engine WASM (release, `wasm-bindgen` output, brotli q11): 1,288,494 → 1,290,857 B (+2,363 B; raw 5,639,002 → 5,656,886 B). A hand-written `Deserialize` for `StrokeProp` instead of `untagged` was larger (+2.0 KB more) and was dropped.
- Deviations from the plan: the server render test is a new `crates/server/tests/states_strokes.rs` (native `vello_cpu`: resting list, state object, state `[]`, instance list) instead of a case in `instance_overrides.rs` (storage `instance_schemes.rs` covers the override rules); `spikes/pipeline` callers of `buildSceneDom` updated to the new `strokeCounts` map and the `insetIds` argument they were missing; the renderer test checks Canvas2D call logs (no real canvas in Node) rather than bytes.
- Open: `paint_bench` not rerun (one extra iterator per stroked node; single-stroke scenes paint byte-identically, existing pixel sha fixtures unchanged).
- **CodeRabbit round 1:** OCD `stroke=[{"tokenId":…}]` (or a lone `styleId` object) is positional again, a token color, not a one-entry stroke list; `[]` and lists of stroke objects stay lists (`ocd/props.rs` `stroke_list`; unit cases in `tests_shorthands.rs`/`tests_set.rs`, and `server/tests/ocd_merge.rs` commits it against a stored color token).
- **CodeRabbit round 1:** preview state stroke rules span the node's overlay count over every state: a state whose strokes differ hides each overlay it leaves unused, so hovered and focused at once a 1-stroke focus list hides the third overlay a 3-stroke hover shows (`web/src/preview/stateStyles.ts`; `web/tests/preview-model.test.ts`).
