# Task 39 — Render and read a past revision

**Priority (orchestrator, 2026-11-30):** backlog item FB-16/FB-48 of the [Task 46](46-feedback-phase4-feature-backlog.md) feature backlog; scheduled 2026-11-30 as the last item of the `feat/agent-feedback-backlog` run.
**Status:** Implemented on feat/agent-feedback-backlog (reviewed; PR pending). Decisions below were decided by the lead; open to revision. Report: [`docs/TASK39-REPORT.md`](../docs/TASK39-REPORT.md).
**Owned scope:** `crates/storage` (new `past.rs` and `past_tests.rs`, `migration.rs`, `db.rs`, `persistence.rs`, `persistence/memory.rs`, `batch/memory.rs`, `backup.rs`, `bundle_import.rs`, `backend.rs`, `backend/sqlite.rs`, `backend/handle.rs`, `project.rs`, `lib.rs`, `postgres/{schema,transaction,batch,resources,history,adapter}.rs`) and its tests; `crates/server/src/{mcp.rs,reads.rs,reads/memory.rs}` and tests; `docs/SERVER.md`, `CONTRACT.md`, `BACKUP.md`, `POSTGRES-BACKEND.md`, `STORAGE-BACKEND.md`, `TASK39-REPORT.md`. Not `web/`, `crates/paint-vello`, `crates/engine-wasm`, MCP tool descriptions or discovery text.
**Workspace:** branch `feat/agent-feedback-backlog` from `main`; one PR with the other Task 46 items. The lead commits and pushes.
**Authority:** code, tests and docs on the branch; temporary data roots and fresh temporary databases only; SQLite database schema 5 → 6; PostgreSQL gains one nullable column (registry version unchanged); no new dependency; no discovery cap raised.

## Context

`render_frame` accepted `revision`, but only the snapshot's current revision rendered; an older one returned `REVISION_UNAVAILABLE`. Storage kept only the current rows and a forward-only log `commits(ops_json, summary_json)`, with no before-images or milestone snapshots. Consequence for workers: to compare a "before" image with "after", every frame to be edited had to be rendered **before** the first write; on a 20-frame redesign that took the first ~8 minutes and could not be parallelized or deferred.

## Goal

`render_frame {revision: R}` and explicit-revision reads (`find_nodes`, `get_outline`, `get_subtree`, `get_design_context`) work for any R within a bounded window below the current revision, without rendering "before" images ahead of the first write.

## Decisions

Decided by the lead; open to revision.

1. Per-commit before-images: the previous stored row (or null) of every node, note, token, style, asset and font a commit writes. SQLite `commits.before_json TEXT NULL` (database schema 6); PostgreSQL `commits.before_rows TEXT NULL` (`ADD COLUMN IF NOT EXISTS`). Rejected alternative: milestone snapshots + forward replay (replay depends on the validation code version, imported projects have no base, 200k-node snapshots are tens of MB, a new table and bundle validation).
2. Revision R = the latest snapshot at C rewound with the before-images of commits C..R+1 (newest first; the oldest image of an id wins), sorted like a database read. No past-snapshot cache (see `REJECTED-APPROACHES.md`, snapshot caches); nothing enters node memory.
3. Window: at most 1,000 commits and 64 MiB of before-image text per rewind; a commit over 16 MiB stores NULL. Pre-migration commits and every commit of a restored bundle have NULL; bundle export clears them in its private copy. Kept for the project lifetime; no pruning. Privacy and retention: before-images are durable copies of overwritten and deleted rows (notes included) in the live database, so the window bounds reconstruction, not retention; deleted content stays in the commit history until a future pruning task, and exported bundles drop it.
4. Asset rows are never rewound: ids imported after R are dropped; every other asset keeps its current row and readiness; restored font rows take their status from their asset.
5. Project name, slug and privacy are not revisioned: a past snapshot carries the current values.
6. Deferred: `export_nodes` and the HTTP `/scene`, `/scenes` routes stay latest-only, with a message saying so.

## AC

1. `render_frame` at R (within the window) after later commits returns the same `sceneKey` as the job rendered when R was current, and byte-identical PNG bytes when rendered again on a fresh server over the same stored data (vello backend).
2. Explicit-revision reads at R return what the same read returned when R was current (`find_nodes`, `get_outline`, `get_subtree`, `get_design_context`), including page 2 via cursor.
3. R outside the window (pre-migration commit, restored bundle, over 1,000 commits, byte cap, R > current) → `REVISION_UNAVAILABLE` with `currentRevision`, `oldestRevision`, field `revision` and a message naming the usable range; `export_nodes` and the scene routes stay latest-only with a message saying so.
4. Before-images round-trip for every write type (create, update, merge update, reparent/reorder, `delete_subtree` with note cascade, token/style write, note create/edit/delete, note reply, a note on a virtual instance node, a stroke list, `duplicate_subtree`, asset import, font re-registration); rewinding to every R reproduces `snapshot()` at R exactly (SQLite; PostgreSQL when available).
5. Migration: a schema-5 SQLite project opens, upgrades to 6 and keeps its commits with NULL before-images (oldest = current); bundle export writes schema 6; bundles with schema 1–6 import/restore; restore nulls before-images; import clears history as before. A PostgreSQL database created by the previous binary gains the column on startup.
6. Dry runs and replays write no before-images; a failed commit leaves none.
7. Measured on a generated 200k-node project (SQLite; PostgreSQL when available, else skipped): before-image bytes per commit type, commit-time overhead (bench phase `history.before_images`), rebuild time at depth 1/10/100/1,000, recorded in `docs/TASK39-REPORT.md` (aggregate numbers only).
8. `tools/list` and discovery workflow byte sizes unchanged.

## Verify

```
cargo test -p fagent-storage --test past_revisions --test migration --test bundle_roundtrip --test bundle_archive --test bundle_database --test backend_contract --test node_memory_writes --test project_privacy --test instances --test instances_legacy -- --test-threads=2
cargo test -p fagent-storage --features fault-injection --test recovery
cargo test -p fagent-storage --lib
scripts/task19-check.sh cargo test -p fagent-storage --test postgres_past_revisions --test postgres_contract -- --ignored --test-threads=1
cargo test -p fagent-server --test render_past_revision --test render --test find_nodes --test scenes --test export_nodes --test tool_schemas --test storage_backend --test tools_budget --test discovery_workflow --test changes --test budget_errors --test project_privacy
cargo clippy -p fagent-storage -p fagent-server --all-targets -- -D warnings
cargo fmt --all --check
cargo test --release -p fagent-storage --features large-project-bench --test past_revision_bench -- --ignored --nocapture
scripts/check-public-content.sh
```

## Out of scope

Pruning/GC; configurable window flags; `export_nodes` and HTTP scene routes at past revisions; viewer time travel; diffs between revisions; before-images for pre-migration commits.

## Result

See [`docs/TASK39-REPORT.md`](../docs/TASK39-REPORT.md).

PostgreSQL (lead review, round 1): the lead ran the PostgreSQL suite on a fresh local PostgreSQL 17 cluster, without Docker. `postgres_past_revisions`, `postgres_contract` and the other storage PostgreSQL tests passed, as did server `postgres_backend`, so functional parity holds on PostgreSQL. No PostgreSQL bench numbers were taken, and `postgres_unavailable` (needs Docker) was not run. The report lists every test.

Review round 2 (accepted as is): every `render_frame`, latest included, now makes one `project_meta` probe before the reader snapshot (a small cost traded for no full load on past renders); a `REVISION_UNAVAILABLE` error can advertise an oldest revision that an undecodable before-image cuts short, so a second request learns the narrower window.
