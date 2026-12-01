# Task 54 — Notes on virtual nodes inside instances (FB-29, S variant)

**Priority (orchestrator, 2026-11-30):** item 6 of the [Task 46](46-feedback-phase4-feature-backlog.md) feature backlog (FB-29), first item of the `feat/agent-feedback-backlog` run.
**Status:** Implemented on feat/agent-feedback-backlog (lead review pending). Decisions below were decided by the lead; open to revision.
**Owned scope:** `crates/scene-input/src/model/notes.rs`, `validate/notes.rs`, `validate/override_targets.rs`, `validate.rs` (re-export), `scene_diagnostics/intent.rs`, `tests/candidate_validation.rs`; `crates/node-memory/src/ops/notes.rs`, `tests/error_parity.rs`, `tests/support/random_resources.rs`; `crates/storage/src/memory/guard.rs`, `guard_tests.rs`, `tests/{notes,notes_lifecycle,scoped_support/notes}.rs`; `crates/server/src/schemas/operations.rs`, `schemas.rs` (one sentence), `reads/{notes,tree,tree_legacy}.rs`, `ocd/{notes,value}.rs`, OCD unit tests, `tests/{notes,tool_schemas}.rs`; `docs/SERVER-OPERATIONS.md` (Notes), `docs/CONTRACT.md`, `docs/BACKUP.md`. Not `capabilities.rs`, `props_catalog.rs`, `docs/VIEWER.md`, `web/`, `crates/paint-vello`, `crates/engine-wasm/src/draw.rs`, `skills/*.md`.
**Workspace:** branch `feat/agent-feedback-backlog` from `main`; one PR with the other Task 46 items. The lead commits and pushes.
**Authority:** code, tests and docs on the branch; temporary data roots only; no database schema change; no discovery cap raised.

## Goal

Agents read virtual IDs (`card/title`) but could not annotate them: the MCP schema, node-memory and scene-input each rejected a `/` in a note's `nodeId`. `create_note`/`update_note` now take a virtual `nodeId`; the note is kept on the owning authored instance with the rest of the ID in a new optional `virtualPath`, shown by reads and the snapshot.

## AC

1. `create_note {id:"n1",nodeId:"card/title",text}` (instance `card`, master descendant `title`) commits; the stored and read note is `{"id":"n1","nodeId":"card","virtualPath":"title",…}`; `changedIds` `["n1"]`. `card/btn/label` (nested instance) stores `virtualPath` `"btn/label"`.
2. `update_note nodeId` re-anchors: a virtual ID sets `nodeId` + `virtualPath`, an authored ID clears `virtualPath`, no `nodeId` keeps both.
3. `VALIDATION_FAILED`, field `nodeId`, `opIndex` set, for an unknown instance, a first segment that is not an instance, or a path that does not resolve (unknown segment, the master root ID, a non-instance segment followed by more). Candidate and node-memory return identical code/field/message (`error_parity`). The MCP schema accepts `/` in both `nodeId`s (`node_id()`, ≤ 1160) and still rejects other characters (`INVALID_REQUEST`).
4. Stale path: a later batch that deletes the master child (or changes the instance's `componentId`) commits; the note stays; `reply_note`/`update_note` work on it; `get_design_context` lists it with `virtualPathMissing:true`; recreating the master child clears the flag.
5. `delete_subtree` of the instance or an ancestor deletes the note (`deletedNoteIds`); `duplicate_subtree` still copies no notes.
6. Scoped batches: a note operation with a virtual anchor is in scope iff the instance's page is guarded, otherwise `SCOPED_OPERATION_UNSUPPORTED`; `guard_golden.json` unchanged.
7. No database schema change (stays 5): SQLite reopen round-trips `virtualPath` (PostgreSQL through the shared scoped-notes scenario, run only with a fresh database); projects and bundles without it load unchanged; export/import/restore keep it; admission and bundle import reject a malformed `virtualPath` (empty segment, a segment that is not a valid ID, more than 8 segments) or `virtualPath` on a non-instance anchor (field `virtualPath`).
8. `GET /snapshot` and `get_design_context` carry `virtualPath`; the note sits in its instance's slot in both `instances` modes.
9. An `Intentional lettering:` / `Intentional overflow:` note with `virtualPath` applies to that virtual node only.
10. OCD: `@note card/title "…"` and `@note-set n node=card/title` compile; the automatic note ID replaces `/` with `-`; `ocd.md` unchanged.
11. `tools/list` and the discovery workflow total do not grow (net −6 B); no cap raised.

## Decisions

Decided by the lead; open to revision.

| Question | Chosen | Alternative |
| --- | --- | --- |
| Anchor | Authored instance + `virtualPath` (override-target grammar, resolved by the override walker at write time) | Virtual ID in `nodeId` (full variant): every note consumer (cascade, page footprints, anchor indexes, scoped reads) would need mapping, and master edits would need delta rules over every instance |
| Input | A virtual `nodeId`, split by storage at the first `/` | An explicit `virtualPath` request field (~140 B more `tools/list`, two ways to say one thing) |
| Child disappears | Note kept; reads flag `virtualPathMissing:true` (O(1) lookup in the read's expanded index) | Fail the master edit; cascade-delete the note |
| Stored check | Shape only (1–8 IDs, instance anchor); no resolution per commit | Resolve every note per commit (whole-project validation per commit is rejected) |
| Versioning | No DB/snapshot/scene version bump (Tasks 49–51 precedent) | DB schema 6 as a marker |
| Listing | In the instance's slot | The virtual node's slot under `instances:"expand"` |

## Verify

```
cargo test -p fagent-scene-input notes; cargo test -p fagent-scene-input --test candidate_validation
cargo test -p fagent-node-memory --test error_parity --test differential --test validation
cargo test -p fagent-storage guard
cargo test -p fagent-storage --test notes --test notes_lifecycle --test bundle_roundtrip --test scoped_notes_pages --test migration
cargo test -p fagent-server --test notes --test deleted_note_ids --test tool_schemas --test tools_budget --test discovery_workflow -- --nocapture
cargo test -p fagent-server ocd
cargo clippy -p fagent-scene-input -p fagent-node-memory -p fagent-storage -p fagent-server --all-targets --no-deps -- -D warnings
cargo fmt --all --check; scripts/check-public-content.sh
```

No web change, so no npm script.

## Out of scope and limits

Viewer note display (P02b), `list_notes`, notes under virtual-node slots, full anchor semantics, skill text. A binary from before this task cannot load a project or bundle holding a `virtualPath` note (`Note` denies unknown fields); before a rollback, re-anchor or delete such notes (`docs/BACKUP.md`). In one batch a note on a virtual child needs the instance and master child to exist at that operation. `virtualPathMissing` is computed only by `get_design_context`.

## Result

Implemented 2026-11-30 (lead review pending). Tests: `candidate_validation` (AC 1–5, 7 stored shape), `intent` and `model/notes` units (AC 9, old JSON), `error_parity` and virtual anchors in the random differential batches (AC 3), `guard_tests` and the shared scoped-notes scenario (AC 6), `notes_lifecycle` reopen/import/restore/rejected bundles (AC 7), server `notes` and `tool_schemas` (AC 3, 4, 5, 8), OCD units (AC 10).

- Bytes: `tools/list` 32,413 B before, 32,407 B after (cap 32,768); discovery workflow total 104,998 B before, 104,992 B after (cap 105,000). `nodeId` uses `node_id()` in both note ops (+4 B); "absent when there are none" became "absent when none" in the `get_design_context` description (−10 B).
- Verify: every command above passes (clippy with `--no-deps`: `fagent-paint-vello` fails `needless_range_loop` on `main` and is out of scope). Full `fagent-scene-input` and `fagent-node-memory` suites pass. `notes::a_notes_only_commit_enqueues_no_prerender` fails as on the base (Chromium prerender, known baseline).
- Deviations from the plan: the bundle and reopen cases live in `tests/notes_lifecycle.rs` (which already covers bundle round trips) rather than `bundle_roundtrip.rs`; PostgreSQL is covered by the shared scoped-notes scenario (ignored without a fresh database), no `postgres_fidelity` case; mechanical `virtual_path: None` struct-literal updates in `storage/src/revision_indexes/{tests,scope_tests}.rs`, `server/src/reads/scoped_tree_bounds_tests.rs` and `scene-input/tests/scoped.rs`; the OCD edit test that used `node=a/b` as an invalid id now uses `node=a//b` (a virtual id is valid); random note anchors are virtual about 15% of the time (10% valid, 5% invalid) so `begin_matches_candidate` keeps its accepted-batch floor.
