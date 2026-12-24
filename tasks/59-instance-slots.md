# Task 59 — Instance slots (FB-24)

**Priority:** item 4 (FB-24) of the [Task 46](46-feedback-phase4-feature-backlog.md) backlog, taken with the other Task 46 items on one branch.
**Status:** Implemented on `feat/agent-feedback-backlog` (reviewed; PR pending). Result at the end.
**Depends on:** Tasks 54–58 on the branch (slot content ids follow Task 54's path grammar; Task 58's per-width checks run on the placed chain). No other task.
**Owned scope:** scene-input `model.rs`, `instances.rs`, `instance_paint.rs`, `props_catalog.rs`, new `slots.rs`, `validate/{node,structural,layout,instances,instance_checks}.rs`, new `validate/slots.rs` (+ `slots_tests.rs`), `validate/delta/{affected,instances,mod}.rs` (+ `delta/slots_tests.rs`); `validate/scope.rs`, `scoped/closure.rs`; node-memory `checks.rs`, `state/slice.rs`; server `reads/instances.rs`, `reads/tree_authored.rs`, `reads/find.rs`, `reads/find/legacy.rs`, `ocd/{node,keys}.rs`, `props_doc/instances.rs`, `schemas.rs` (get_outline text only), `capabilities.rs`; tests; docs `COMPONENTS.md`, `CONTRACT.md`, `SERVER.md`, `RESOLUTION.md` (one line), `BACKUP.md` (no-downgrade note). Not touched: `paint-vello`, `crates/engine-wasm/src/draw.rs`, `web/src/engine`, `crates/layout`, `renderer/`.
**Workspace:** branch `feat/agent-feedback-backlog` (one PR with the other Task 46 items). The lead commits and pushes.
**Authority:** code, tests and docs on the branch; temporary data roots only; no new dependency; no Chromium export or Canvas2D feature.

## Goal

An instance holds authored children placed in named slots of its master, so a Dialog, Card or AppShell master no longer needs a copy per body.

## Design

- **Master side.** A master descendant `frame` gets `slot:true`. It must be empty in the master and renders as its own box (fill, stroke, min size), with no fallback content. It is not the master root and not an override key: instances still override its paint, layout or `visible` like any descendant.
- **Instance side.** The children of an `instance` are ordinary rows with `parentId` = the instance. Each must carry `slotId:"<masterSlotNodeId>"`, naming a `slot:true` node whose nearest component ancestor is the instance's master. There is no default slot.
- **Expansion** (`instances.rs`, the only expansion; reads, render, node-memory views, scene-wasm and the viewer all use it). When the expander reaches master slot `S` while expanding instance `X`, it emits `X`'s children with `slotId == S`, then their subtrees, keeping their authored ids, with layout parent `<X>/<S>`. `expand_with` first collects the slot content of the selected instances (`slots::slot_content`) and skips it in the top-level loop, so every node is emitted exactly once. An instance in slot content expands one nesting level below the instance whose slot it fills.
- **Viewer.** Nothing to do: the web viewer computes scenes through scene-wasm → scene-input, and `?scene=server`, Chromium and Canvas2D receive expanded frames.
- **Validation.** Per operation an instance may be a parent (`NodeKind::accepts_children`). At the end of the batch `validate/slots.rs` (called from `check_instance_node`) checks the marker rules, the `slotId` target and, from the instance, all its children, so a master edit or a retarget fails naming the child. Layout context: the authored check stops its ancestor walk at an authored instance and defers the parent and ancestor size checks (fill in hug, wrap `minWidth`, percentage definiteness); the placed pass (`check_expanded` over the expansion) checks slot content where it is placed. Delta rules: every closure member inside slot content is recorded under its outermost enclosing instance (`Affected::enclosed`); when that instance is no member itself, only those placed nodes (and the placed subtrees of member instances) are checked over its expansion (`delta.slots.checked`).
- **Task 58.** Slot content sits under `<inst>/<slotId>`; its `responsive` lists apply as on any descendant, and in the per-width checks the placed chain decides which ancestors are patched. `frame_input` keeps its rule: only a page-child scene root ignores its own list.
- **Versioning.** No change to authored schema 4, DB schema 5, `SCENE_VERSION` or bundle v1 (additive props and parent rows; content and scene keys hash the expanded input). Old snapshots read unchanged. Older binaries reject projects with slot content (no downgrade, as Task 51); see `docs/BACKUP.md`.

Rejected alternatives: fallback content (a slot shows its master children when the instance fills nothing, like HTML `<slot>`) makes the expanded size vary per instance, so Facts, the delta closure and override targets for fallback nodes all change; rejecting non-empty slots now keeps fallback addable later without a breaking change. Content inside instance props (`slots:{id:[json]}`) is not real nodes. An optional `slotId` with one slot makes existing children ambiguous once a second slot is added.

## AC

1. A master descendant frame `slot:true` (empty) and an instance child `{slotId:"body"}`: the scene places the child under `<inst>/body` and lays it out by the slot's layout, including an instance override `overrides.body.layout`.
2. Slot content keeps authored ids; update/delete/reparent/reorder/notes work on it. `parentId:"<inst>/body"` gives `INSTANCE_CHILD_READONLY` whose message names the `slotId` route (both engines).
3. `VALIDATION_FAILED` with node context: an instance child without `slotId`, an unknown target, or a target that is no slot of the master → `props.slotId` with a suggestion and the master's slots; `slotId` under a non-instance parent → `props.slotId`; `slot` not true, on a non-frame, outside a master, on a master root, or on a frame with children → `props.slot`; a master edit that deletes or unmarks a filled slot fails that commit naming the child; an instance inside a component master given authored children → rejected (nested slot content not supported yet).
4. A slot child with `width:"fill"` is accepted when the slot frame has a definite width even if the instance sets no width; it fails as fill-in-hug when the slot hugs; percentage definiteness follows the placed chain.
5. Slot content holding an instance of the same master as its enclosing instance is accepted (slot content is authored and finite) and counts one nesting level toward the depth limit; a master containing an instance of itself still fails `INSTANCE_CYCLE` (changed during implementation; decided by the lead; open to revision).
6. `Facts.total` / `INSTANCE_LIMIT` agree between delta and full validation with slot content (top-level slot content is authored, counted once).
7. Reads: outline, subtree, snapshot and reference context show slot content under the instance (authored `parentId`); instance `childCount` and `computed.children` count only `<inst>/…` nodes; expand mode, scene, inspect and `find_nodes` report the placed parent `<inst>/<slotId>`; reference-mode find matches slot content and does not count it in `skippedInstanceMatches`.
8. `delete_subtree` of an instance deletes its slot content (notes in `deletedNoteIds`); `duplicate_subtree` copies it as prefix+id with `slotId` unchanged.
9. Node-memory and `Candidate` agree: random differential batches include slot children; error-parity cases cover 2–3.
10. A batch editing one node inside a 2,000-node slot content checks only that node in placed context (bench counter `delta.slots.checked` = 1 or an equivalent observable).
11. Scoped `pageIds`: creating a slot child on a guarded page passes; unguarded fails as today.
12. OCD: nodes indented under `use#d dialog` with `slotId=body` compile to `create_node parentId:d`; no text size defaults are inferred from the instance (as under `@in`). (If OCD support is disproportionate, defer it and say so; raw JSON works.)
13. Bundle export/import/restore round-trips slot content with no schema bump; existing fixtures unchanged.
14. scene-wasm content keys and compute for a snapshot with slots match the server's input for the same frame.
15. `tools/list` ≤ 32,768 B and each tool ≤ 8 KiB without raising caps; discovery_workflow < 105,000 B and ≤ its pre-change total; `ocd.md` unchanged.

## Decisions

Decided by the lead; open to revision.

| # | Chosen | Alternative |
| --- | --- | --- |
| 1 | Storage: real rows with `parentId` = instance and a required `slotId` | Content in instance props; optional `slotId` with a single slot |
| 2 | Empty slot: the slot frame must be empty in its master and renders as itself | Fallback master children |
| 3 | Ids: authored ids, placed parent `<inst>/<slotId>` | Prefixed ids |
| 4 | Validation: the authored check defers size context at the instance, the placed pass checks it | Synthesize a placed ancestor chain |
| 5 | Versioning: none | Authored schema 5 |
| 6 | Scope: first slice without nested slot content inside masters | Full nesting with pass-through slots |
| 7 | Docs bytes: offset by de-duplicating `props_doc/instances.rs` and catalog rows against capabilities and the Components section | Raise the caps |

## Out of scope

Nested slot content (instances inside masters) and pass-through slots (follow-up); fallback content; a default slot; filling a nested instance's slot by path; slot constraints; viewer UI; Chromium/Canvas2D work (none needed); the cosmetic `parentId` in `web/src/deepLink.ts`.

## Verify

```
cargo test -p fagent-scene-input
cargo test -p fagent-node-memory --test slots --test differential --test error_parity --test delta_rules
cargo test -p fagent-storage --test bundle_roundtrip --test scoped_history --test instances_boundaries --test responsive_props; cargo test -p fagent-storage guard
cargo test -p fagent-server --test instance_slots --test instance_overrides --test context_components --test tool_schemas --test tools_budget --test discovery_workflow
cargo test -p fagent-server --lib ocd
cargo test -p fagent-scene-wasm
cargo clippy -p fagent-scene-input -p fagent-node-memory -p fagent-storage -p fagent-server -p fagent-scene-wasm --all-targets --no-deps -- -D warnings
cargo fmt --all --check
npm --prefix web run typecheck && npm --prefix web test
scripts/check-public-content.sh
```

## Follow-up

- Nested slot content: an instance inside a master holding children, and a master passing a slot through to its own instances. Needs `Facts` to count slot content per nested instance, nested expansion contexts and pass-through rules.
- Fallback content, a default slot, filling a nested instance's slot by path.

## Result

Implemented on the branch; lead review pending. Plan verify passes apart from failures that also fail on the branch base (listed below).

- **AC1–4, 6–11, 13–15:** met. Expansion in `scene-input/src/instances.rs` with the placement helpers in `slots.rs`; slot rules in `validate/slots.rs`; layout deferral in `validate/layout.rs` (`Chain::deferred`); placed pass for slot content in `validate/instances.rs`; delta enclosure in `validate/delta/{affected,instances}.rs`. AC10's observable is `Affected::enclosed` (`validate/delta/slots_tests.rs`: one member for an edit inside 2,000 slot children; `delta.slots.checked` counts the same nodes in bench builds). AC14: `scene-wasm/tests/content_key.rs` compares the browser engine's scene with layout of `make_input`.
- **AC5, changed:** an instance of the same master inside slot content is not a cycle: slot content is authored and finite, so it is accepted (a Card in a Card body). It counts one nesting level below the instance whose slot it fills, so slot nesting is bounded by `INSTANCE_DEPTH` (8); a master that contains an instance of itself still fails `INSTANCE_CYCLE`. Rejecting it would forbid a common layout for no safety gain; the lead can still choose to reject it.
- **AC12:** implemented: lines under a `use` line are its children with no size defaults; `slotId` keeps bare values as strings. `slot` has no bare-flag form (`slot=true`), so `ocd.md` is unchanged.
- **Full validation gate:** `validate_instances` now also runs when only `slot`/`slotId` keys exist (found by the differential test: a slot left outside any master in a project without masters or instances).
- **Bytes:** `tools/list` 32,403 → 32,403 B (get_outline text replaced at the same length or shorter). Discovery workflow 104,982 → 104,966 B (props.md 21,828 → 21,588, capabilities 13,583 → 13,807). Added: the `slot`/`slotId` catalog rows, keys and capability entries, the Slots paragraph and `slotId` in the instance-keys sentence. Offsets, wording or de-duplication only:
  1. `props_doc/instances.rs`: the theme paragraph becomes a pointer to `fagent://capabilities` `restrictions.theme` plus its one unique sentence (context `resolvedProps` vs resource `resolvedValue`).
  2. Dropped "Image references use `assetId`; token references use `{tokenId}`" (the catalog rows say it).
  3. Dropped "so a hover patch keeps focus/pressed and other hover keys" (restates "states merge per state").
  4. Dropped "Its children are authored normally."; "Master root/child states are inherited by the corresponding expanded nodes" → "Expanded nodes inherit master root/child states"; the outline/subtree sentence shortened.
  5. Catalog `overrides` row: the nested-path and master-root restatement dropped (the Components section has both); `component` row: "no links or animations in its subtree" dropped (Components section); `theme` row: "nearest scoped ancestor wins over render/export fallback" dropped (same words in capabilities `restrictions.theme`).
  6. Capabilities `restrictions.overrides`: merge rules point to props.md, where they are spelled out; "Font keys, x/y and structure are not overridable" dropped (props.md and `overrideKeys`).
- **Tests added:** scene-input `validate/slots_tests.rs` (8), `validate/delta/slots_tests.rs` (2), `tests/input.rs` (slot layout), `tests/scoped.rs` (slot scopes, with the reference closure extended to slot content); node-memory `tests/slots.rs` (4), an `error_parity` case, a random slot case and a scripted filled-slot batch in the differential generator (slot content present in 635 of 3,600 case rounds); storage `bundle_roundtrip` and `scoped_history` (page guard) cases; server `tests/instance_slots.rs` (3) and an OCD unit test; scene-wasm `content_key` case. Changed expectation: storage `instances.rs` (a child under an instance now fails at `props.slotId`, not `parentId`).
- **Verify:** all listed commands pass, clippy `--no-deps` and fmt clean, web typecheck and 287 web tests pass. Failures that also fail on the base: server Chromium `WORKER_UNAVAILABLE` tests (including `overflow_budget` and `prerender_targets`), startup listener and PostgreSQL env tests, storage `instances_override_readonly_inuse_and_atomic_errors` (now one line later, at the same assertion); `notes::a_notes_only_commit_enqueues_no_prerender` skipped.
- **Review round 1:** (1) `slotId` joins the delta rules' inherited props: moving slot content to another slot re-checks its subtree there (node-memory `slots.rs`). (2) Outline/subtree `childCount` expands the instance alone (`ScopedSnapshot::expand_instance`), not its read scope, which also expanded every enclosing instance (quadratic for instances inside slot content; `scene-input/tests/scoped.rs` asserts the expansion is independent of the surrounding content). (3) Chosen: the cheap fix, not the documented limit. The authored check resolves a slot child's theme through the placed chain (slot, master ancestors, then the instance's theme or else the master root's), in `Resolver::effective_theme`, so authored and placed checks agree (`validate/slots_tests.rs`). (4) `instance_root_props` strips `slotId` from the master root; a component master anywhere inside slot content fails at `props.component`, which also rules out an instance holding its own master. (5) A node-memory slice for a target inside slot content holds the outermost enclosing instance whole (`node-memory/tests/slice.rs`). (6) Full validation reuses `slots::slot_content` (`instances::expand_placed`). Discovery bytes unchanged.
- **Open risks:** every commit touching slot content clones the enclosing instance's expansion (O(slot content)); only the checks are filtered. Two parents (authored vs placed) are documented in CONTRACT/SERVER/COMPONENTS; clients that join reads across modes must use the right one. No downgrade (BACKUP.md).
- **CodeRabbit round 1:** the delta slot pass expands the enclosing instance pruned to the way down to its members (their slot content ancestors and slot frames; member instances whole), so a stored defect beside them (another slot child, a master branch) no longer rejects a batch that does not reach it, and the slot pass no longer clones the whole slot content (`instances::expand_pruned`, `validate/delta/enclosed.rs`; `validate/delta/slots_tests.rs`). Full validation still rejects such a base; it is reachable only through admission of stored data.
- **CodeRabbit round 1:** read scopes add the slot content of every instance they reach before scanning for masters, so with definitions a `Target` inside slot content also returns the master of an instance placed in a sibling slot, as a dependency and definition (`scoped/closure.rs`, `scoped/view_reads.rs`; the test reference in `tests/scoped_reference` and `tests/scoped.rs`).
