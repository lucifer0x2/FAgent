# Task 58 — Breakpoints that change child props (FB-25)

**Priority:** item 5 (FB-25) of the [Task 46](46-feedback-phase4-feature-backlog.md) backlog, taken with the other Task 46 items on one branch.
**Status:** Implemented on `feat/agent-feedback-backlog` (lead review pending). Result at the end.
**Depends on:** `main` at `bc4a15a` plus Tasks 54 and 55 on the branch. No other task.
**Owned scope:** new `crates/scene-input/src/responsive.rs` (selection, patch, scene-input apply) and `validate/responsive.rs` (shape, root-frame rule); `scene-input` `input.rs`, `lib.rs`, `instances.rs`, `props_catalog.rs`, `validate.rs`, `validate/{layout,properties,refs,scoped,instance_checks}.rs`, `validate/delta/affected.rs`; tests `scene-input/tests/responsive_input.rs`, `storage/tests/responsive_props.rs`, `node-memory/tests/delta_rules.rs`, `server/tests/responsive_props.rs`; server `reads/diagnostics.rs`, `capabilities.rs`, `props_doc.rs`, `props_doc/instances.rs`, `skills/{author,implement}-frame.md`; docs `CONTRACT.md`, `COMPONENTS.md`; the Task 46 row; `docs/agents/LOG.md`. Not touched: `crates/layout`, `paint-vello`, `engine-wasm`, `web/`, `renderer/`, `validate/override_targets.rs`, `PLAN.md`.
**Workspace:** branch `feat/agent-feedback-backlog` (one PR with the other Task 46 items). The lead commits and pushes.
**Authority:** code, tests and docs on the branch; temporary data roots only; no new dependency; no new Chromium export or Canvas2D feature.

## Goal

A node carries `responsive: [{maxWidth, props}]`. At render, the first entry with `viewport.width <= maxWidth` patches its `visible`, `x`, `y`, `width`, `height` and min/max sizes, so one master (or one frame) serves every breakpoint instead of one copy per breakpoint.

## AC

1. Storage accepts the list on frame, group, rectangle, text, image and instance: 1..8 entries, strictly increasing integer `maxWidth` 1..100000, `props` keys from `visible, x, y, width, height, minWidth, maxWidth, minHeight, maxHeight`, with the same values and token refs as the base keys; `[]` means none.
2. Rejected with `VALIDATION_FAILED` and rollback, field `props.responsive[i]...`: 9 entries; 600 then 600; 0; 100001; an entry without `props` or with a third key; keys `fill`, `layout` or `responsive`; `visible:"no"`; `x:100001`; `width:"120%"`; on a page; on a non-component root frame.
3. Per-width checks: a parent of width 600 with an entry `{maxWidth:600, width:"hug"}` and a child `width:"50%"` is rejected naming 600; adding a child entry `{maxWidth:600, width:200}` is accepted. The same for a fill child of a parent that hugs only at <= 600, a fill child of a wrapping row whose `minWidth` is 0 only in an entry, and min > max only in an entry.
4. A batch changing only an ancestor's `responsive` that breaks a descendant (AC3) is rejected by the node-memory delta rules, matching full validation.
5. `make_input` at width 600 applies the entry (inclusive); at 601 the base applies; the output has no `responsive` key; an entry `visible:false` yields opacity 0 and an entry `visible:true` over a base `visible:false` restores the authored opacity; the scene root ignores its own list; a design without the key gives an unchanged input.
6. Instances: an instance `responsive` replaces the expanded root's list; an override `responsive` replaces the master descendant's list; an override entry with `x` or `y` fails at `props.overrides.<id>.responsive[i].props.x`.
7. MCP: `get_design_context` viewports [390, 1200] report different bounds and `hidden:true` at 390 for an entry `visible:false`; `render_frame` leaves the revision unchanged; `NO_REFLOW_INFORMATION` is absent for a free frame whose child has a list.
8. Capabilities, `props.md`, the Components doc and the skills describe the key; the discovery workflow stays under 105,000 B and does not grow versus the branch base; `tools/list` stays under 32,768 B.

## Decisions

Decided by the lead; open to revision.

| # | Chosen | Alternative |
| --- | --- | --- |
| 1 | Applied once in `fagent_scene_input::frame_input`; the layout crate is unchanged and re-validates the patched input | `Props.responsive` in the layout crate selected like `Layout::at_width` (every `Props` reader would need effective props) |
| 2 | Render viewport width, as `layout.breakpoints` (media query) | Container query (layout feedback loop) |
| 3 | Keys `visible`, `x`, `y`, `width`, `height`, min/max sizes | Also `fontSize`/`lineHeight`, padding/gap |
| 4 | An entry is a patch over the base; first inclusive match | Complete replacement props |
| 5 | Name `responsive`, entries `{maxWidth, props}` | Node-level `breakpoints` (collides with `layout.breakpoints`) |
| 6 | Instance key plus override key (replaces the list, no `x`/`y`); a master entry beats an overridden base value at its widths | Instance key only |
| 7 | A non-empty list is rejected on non-component root frames (their box is the viewport); `[]` passes; allowed on component roots and page-level instances, ignored when they are the scene root; their entries cannot set `x`/`y` (review round 1) | Accepted and silently ignored |
| 8 | No `SCENE_VERSION`/`RENDERER_VERSION`/schema/content-basis bump and no migration; the key is optional | Scene/web version bump |

Older builds reject bundles that use the key (forward-only, as with Task 50).

## Out of scope

Text-size entries; layout keys in entries; container queries; an OCD shorthand (raw JSON works); a viewer control to pick a breakpoint; per-width `resolvedProps` in reads (computed bounds show the effect); text diagnostics that read the base `visible`.

## Verify

```
cargo test -p fagent-scene-input -p fagent-layout
cargo test -p fagent-storage --test responsive_layout --test responsive_props --test instances --test prop_catalog
cargo test -p fagent-node-memory --test delta_rules --test differential
cargo test -p fagent-scene-wasm
cargo test -p fagent-server --lib
cargo test -p fagent-server --test responsive_layout --test responsive_props --test discovery_workflow --test tools_budget --test skill_layer --test props_reference --test instances_feedback
cargo clippy -p fagent-scene-input -p fagent-storage -p fagent-node-memory -p fagent-scene-wasm -p fagent-server --all-targets --no-deps -- -D warnings
cargo fmt --all --check
npm run test:pipeline ; (cd web && npm test && npm run typecheck)
scripts/check-public-content.sh
```

## Result

- All AC met. `responsive::apply` runs in `frame_input` (index > 0; the root only drops the key), after resolution skipped the `visible:false` → opacity mirror for nodes with a list, so an entry can show or hide a node. Validation checks the entry shape before the size rules, then runs `layout_properties` once for the base and once per distinct threshold of the node and its ancestors (ancestors resolved at most once per node check; no thresholds → the old single pass). Errors from an entry width end with "at viewport widths up to <w>". Token refs inside entries resolve per theme. `responsive` joins the delta rules' inherited and size keys.
- Verify: every command above passes except failures that also fail on the branch base (`HEAD` before this task, checked from an exported tree): `storage --test instances` `instances_override_readonly_inuse_and_atomic_errors` (expects `width` to be a rejected override key), and `server --test multi_viewport` `actual_samples_compare_complete_scope_and_paginate_complete_bounds` (`INVALID_CURSOR` expectation). `native_layout_parity` needs an untracked font fixture. Chromium-backed tests need `renderer/dist` (`npm run build:renderer`) and the Playwright browsers under `.runtime/browsers`.
- Bytes: discovery workflow total 104,989 → 104,986 B (props 21,954 → 21,828, capabilities 13,242 → 13,583, author 21,754 → 21,443, implement 13,603 → 13,701); `tools/list` unchanged at 32,407 B. Offsets (wording only, no information dropped): catalog `height` row "values as width ...", `y` "as x", `minHeight`/`maxHeight` "as minWidth/maxWidth", `width` "0%".."100%", the `layout` row's padding list without escaped pipes and without the `update_node` clause (kept in the props.md Notes); the props.md Notes root-frame line (stated in the width/height rows); in `author-frame.md` the breakpoint threshold/default sentences (in the `layout` row), the folded verification sentence, the percentage paragraph, the padding shorthand list (in the `layout` row), the root-width duplicate, and shorter min/max, wrap and text-font sentences.
- Deviations from the plan: the storage and server tests are new files `responsive_props.rs` beside the existing `responsive_layout.rs` (those cover `layout.breakpoints`); per-width widths are computed in `validate/layout.rs` with the ancestor chain instead of a separate `widths()` helper; the root-frame rejection lives in `validate/responsive.rs`; the page-scope error now says "links, states or responsive".
- Review round 1 fixes: the root rule skips instances and `[]`; per-width passes never patch a page child (a scene root, as in `frame_input`), while instances inside a frame are checked with their root list applied (placed and expanded passes); `x`/`y` entries are rejected on component roots and page-level instances; a list on the scope root no longer suppresses `NO_REFLOW_INFORMATION`; entry token refs resolve only for allowed keys; the `variants` alias is dropped. Each fix has a test that fails on the round-0 code. Round 2: `frame_input` applies the scene root's own list unless the root is a page child (a nested frame rendered alone now matches validation), and the `x`/`y` ban covers only page-level component roots. Discovery stays at 104,986 B (catalog row reworded to add "component roots: no x/y").
- Open: reads show the base plus list in `resolvedProps` (a base `visible:false` node with a list keeps its authored opacity there); the engine WASM size was not re-measured (scene-input gains about 120 lines). Follow-up (pre-existing): layout errors raised on expanded instance nodes carry no node context; a master-root list makes them reachable from a write that only touches the master, so naming the instance would help.
- **CodeRabbit round 1:** the wrap check reads the layout rule active in each interval, and the node's own `layout.breakpoints` thresholds join the checked widths: a hugging column whose breakpoint row wraps at ≤600 is valid with a `responsive` width at ≤600, and still rejected without it or when the row wraps past the entry (`validate/layout.rs`, `breakpoints::at`; full and delta agree in `validate/delta/wrap_tests.rs`).
- **CodeRabbit round 2:** the parent-side rule (a `width:"fill"` child of a wrapping row needs a positive `minWidth`) reads the parent's rule active in each interval, and the parent's `layout.breakpoints` thresholds join the child's checked widths: under a parent that wraps only at ≤600 a fill child needs `minWidth` there (a `responsive` entry up to 600 suffices), while a wrapping base still needs it at every width. A parent layout change already rechecks its children (`layout` descends in the delta rules); full and delta agree in `validate/delta/wrap_tests.rs`.
