# Task 51 — Duplicate a node subtree (`duplicate_subtree`, FB-41)

**Priority (orchestrator, 2026-11-30):** item 3 of the [Task 46](46-feedback-phase4-feature-backlog.md) feature backlog (FB-41), picked while the user was away.
**Status:** Done 2026-11-30 on `feat/duplicate-subtree` (see "Result"). Decisions below were made by the orchestrator acting for the user; open to revision.
**Depends on:** `fix/feedback-overrides` (Task 44) at `d840235`; PR base `fix/feedback-overrides`.
**Owned scope:** `crates/scene-input/src/model/requests.rs`, `validate/candidate.rs`, `validate/instances.rs`, new `validate/duplicate.rs`; `crates/node-memory/src/ops/` (new `duplicate.rs`, `mod.rs`, `delta.rs`), `state/mod.rs`, `batch/mod.rs`; `crates/storage/src/memory/guard.rs`, `concurrent/writes.rs`, `batch.rs`, `batch/memory.rs`, `postgres/batch.rs`; `crates/server/src/schemas.rs` (`id`/`node_id` helpers), `schemas/operations.rs`, `ocd/parser.rs`, `ocd/directives.rs`, `crates/server/skills/ocd.md`; tests in those crates; `docs/SERVER.md`, `docs/SERVER-OPERATIONS.md`, `docs/CONTRACT.md`, `docs/PAGE-CONCURRENCY.md`, `crates/storage/README.md`. Not `capabilities.rs` or `props_catalog.rs`.
**Workspace:** branch `feat/duplicate-subtree` from `fix/feedback-overrides`; PR base `fix/feedback-overrides`. Do not push or open a PR unless the user asks.
**Authority:** code, tests, docs on the branch; the lead commits; no deploy; temporary data roots only.

## Goal

Agents copy a card, a row or a whole screen by hand today: one `create_node` per descendant with new ids and remapped parents. A single operation `duplicate_subtree {id, prefix, parentId?, index?}` copies a node and its descendants with new ids `prefix + id` and reports which id became which. It is applied at commit time on the stored state (both the reference `Candidate` path and the node-memory engine, through one shared planner), so the stored request stays the operation and idempotent replay keeps working.

## AC

1. `{"op":"duplicate_subtree","id":"card","prefix":"v2-"}` creates `v2-card` right after `card` under the same parent and a copy of every descendant (`v2-<id>`, same kind, props and child order); `changedIds` lists the copies and renumbered siblings; the result carries `idMap: {"0": {"card":"v2-card", …}}` keyed by operation index (also on `dryRun` and on a replay with `replayed: true`).
2. `parentId`/`index` place the copy like `create_node`; with a different parent and no index it is appended. A parent inside the source subtree copies the pre-operation subtree once.
3. Inside the copy, `links[].to` and `animations[].triggerNodeId` that name a node of the source subtree point at its copy; other references are kept; `flowStart` is dropped; notes are not copied. A copied master stays a master (new id, same name); copied instances keep `componentId` and `overrides`.
4. Errors (operation index set): virtual id or parent → `INSTANCE_CHILD_READONLY`; bad prefix (not 1–127 of `[A-Za-z0-9_-]`) → `VALIDATION_FAILED` field `prefix` (the MCP schema rejects it first as `INVALID_REQUEST` at `operations[0].prefix`); missing source → field `id`; more than 10,000 nodes → field `id`; a new id over 128 characters → field `prefix` naming the node; a new id that already exists → duplicate node, field `prefix`; other create errors as `create_node` reports them.
5. The node-memory engine and `Candidate` agree on rows, changed ids, `idMap` and every error (differential and error-parity tests include the op).
6. Scoped strict batches (`pageIds`): source and destination pages must be guarded; duplicating a page or a root frame is `SCOPED_OPERATION_UNSUPPORTED`.
7. The `concurrent` report lists the copy root as `created`; deleting a copied descendant later in the same batch is not reported as a `deleted` write.
8. OCD `@dup <id> <prefix> [parentId] [index]` compiles to the op (`index` only after `parentId`, as in `@move`).
9. `tools/list` stays within its 32 KiB total and 8 KiB per-tool caps without raising them; `ocd.md` stays within 4,096 bytes.

## Decisions

Decided while the user was away (orchestrator acting for the user, 2026-11-30); open to revision.

| Question | Chosen | Alternative |
| --- | --- | --- |
| Where it expands | At apply time, through one planner (`validate/duplicate.rs`) reading the pre-op state via `Lookup`, applied by each engine's create path; the stored op is the op | Expand in the server before storage (breaks idempotency); hand-written bulk insert per engine |
| Id scheme | `prefix + id` for every copy, no `newId` | Optional `newId` for the root |
| Default placement | Same parent; right after the source when the parent is omitted or the same, else appended | Always append |
| References inside the copy | Remap `links[].to` and `animations[].triggerNodeId` that point inside; drop `flowStart` (flow names are unique); no notes | Rename the flow `prefix + name` |
| Masters and instances | Copied master stays a master (new identity, same name); instances keep `componentId` and `overrides` | Remap `componentId` and override keys to copied masters |
| Result | `idMap: {"<opIndex>": {"<originalId>": "<newId>"}}`, omitted when empty | One flat `{originalId: newId}` |
| Size | At most 10,000 nodes per op; the planner also checks current nodes + copies against the engine's node cap (field `nodes`, op index set), so oversized batches stop early | No per-op cap; only the end-of-batch cap |
| Trigger outside the copy | Kept; the planner rejects the op (field `parentId`, naming the copy) unless its target is the destination parent or an ancestor of it | Drop or rewrite the trigger; leave it to end-of-batch validation |
| Copy id that is a note id | Planner rejects it like a node collision (field `prefix`) | Let `create_node` report field `id` |
| OCD `idMap` keys | Compiled-operation indexes (documented in `SERVER-OPERATIONS.md`); inner keys are source ids | Key by OCD line |
| Scoped mode | Both pages guarded; copies of a page or root frame (in the base or the final state, so also one created earlier in the batch), onto a page, or ending the batch as a root frame rejected | Allow appending root frames |
| Same-batch delete of a copy | Copy ids (from `idMap`) count as created in `concurrent::batch_writes` | Document the false `deleted` write |
| `tools/list` bytes | Drop `minLength: 1` from the shared `id()`/`node_id()` schemas (their `+` patterns already reject `""`) | Raise `TOTAL_MAX`; trim `apply_batch` prose |

## Verify

```
cargo test -p fagent-scene-input duplicate
cargo test -p fagent-node-memory --test duplicate --test differential --test error_parity
cargo test -p fagent-storage guard; cargo test -p fagent-storage concurrent
FAGENT_UPDATE_GUARD_GOLDEN=1 cargo test -p fagent-storage guard_golden   # after an intended guard change; review the diff
cargo test -p fagent-server --test duplicate_subtree --test tool_schemas --test deleted_note_ids --test tools_budget
cargo test -p fagent-server ocd
cargo clippy -p fagent-scene-input -p fagent-node-memory -p fagent-storage -p fagent-server --all-targets -- -D warnings
cargo fmt --all --check
scripts/check-public-content.sh
```

## Outputs

Code and tests on the branch, docs (`SERVER-OPERATIONS.md` section "Duplicating a subtree", `SERVER.md`, `CONTRACT.md`, `PAGE-CONCURRENCY.md`, `ocd.md`, storage README), a `docs/agents/LOG.md` entry, and a result note here.

## Result

Done 2026-11-30 (orchestrator, user away). Every AC is covered by tests: `validate/duplicate_tests.rs` and `tests/candidate_validation.rs` (scene-input), `tests/duplicate.rs`, an `error_parity` depth case and `duplicate_subtree` in the random differential batches, whose oracles now also compare `idMap` (node-memory), the guard golden matrix (six new cases, existing outcomes unchanged) and a scoped guard test (storage), `tests/duplicate_subtree.rs`, a `tool_schemas` prefix case and OCD unit tests (server).

- `tools/list`: 32,752 B before, 32,400 B after (cap 32,768); `apply_batch` 6,275 B to 6,525 B (cap 8,192). The new variant and its description need ~530 B, so the shared `id()`/`node_id()` schemas no longer repeat `minLength: 1`, which their `+` patterns already enforce (validator unchanged; an empty id now reports the pattern). `ocd.md` 4,091 B to 4,094 B (cap 4,096): the `value` grammar line and directive spacing were tightened to fit `@dup`.
- Verify: all commands above pass. Full `fagent-scene-input`, `fagent-node-memory`, `fagent-storage` and `fagent-server` suites: 42 failures, each also failing on the base (`e13f74e`): Chromium render worker tests, `notes::a_notes_only_commit_enqueues_no_prerender`, two PostgreSQL `startup_env` tests and storage `instances::instances_override_readonly_inuse_and_atomic_errors`.
- Review round 1 (2026-11-30): the scoped guard also rejects copies of root frames created in the batch and copies that end as root frames; the planner checks the node cap per operation, note-id collisions (field `prefix`) and outside triggers (field `parentId`); a copy without `parentId` is a `placement` write in `concurrent`; OCD `idMap` keys documented as compiled-operation indexes.
- Review round 2 (2026-11-30): no defect in the round-1 fixes. Left as documented limits: a link to a copied root frame is remapped even when the copy is nested (fails navigation validation); `concurrent` records a `placement` write only for a copy without `parentId`, not for one with the source's own parent; a whole-batch error naming a copy carries no OCD line.
- Open: the PostgreSQL commit and preview paths share `guard::result` and `Prepared::id_map` but were not run against a live database; older releases cannot parse histories or bundles holding the new operation.
