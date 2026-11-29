# Task 48 — Agent feedback: conflict keys and export retention config

**Priority:** item 9 of the [Task 46](46-feedback-phase4-feature-backlog.md) feature backlog (FB-6, FB-11), scheduled after [Task 44](44-feedback-phase2-instance-overrides.md). Items are named `FB-n` after the maintainer's private feedback log (see [Task 43](43-feedback-phase1-small-fixes.md) "Context"); examples are synthetic.
**Status:** Done 2026-11-30 on `feat/feedback-conflict-keys` (verified; not pushed). Result at the end.
**Depends on:** Task 44 (`fix/feedback-overrides` at `e13f74e`; the same `conflict.rs`, `instructions.rs` and server docs).
**Owned scope:** `crates/storage/src/concurrent.rs`, `concurrent/tests.rs`, `lib.rs` (one re-export); `crates/server/src/reads/changes/conflict.rs`, `domain/batches.rs`, `domain/import.rs`, `domain/import/many.rs`, `instructions.rs`, `skills/author-frame.md`, `schemas/export.rs`, `startup.rs`, `startup/export_retention.rs` (new), `main.rs`; server tests `conflict_changes.rs`, `startup_env.rs`; `docs/SERVER.md`, `docs/SERVER-OPERATIONS.md`, `docs/PAGE-CONCURRENCY.md`, `docs/NATIVE-RUNTIME.md`. Not `capabilities.rs` or `props_catalog.rs`.
**Workspace:** branch `feat/feedback-conflict-keys` from `fix/feedback-overrides`; PR base `fix/feedback-overrides`. Do not push or open a PR unless the user asks.
**Authority:** code, tests, docs and commits on the branch; no deploy; no new dependencies; tests use temporary data roots only.

## Goal

A strict batch that loses with `REVISION_CONFLICT` learns which of its own keys the later commits also wrote, not only every ID they touched (FB-6). Operators can set how long and how many bytes of export download files the server keeps, and agents are told that the byte budget can end a URL before `expiresAt` (FB-11).

## Items

1. **FB-6: `changedSince.conflictKeys`.** Conflict detection itself never looks at keys: strict without `pageIds` rejects any stale revision (`concurrent.rs` `Base::check`), strict with `pageIds` rejects when later commits touch the guarded pages' closure (`memory/guard.rs`). The per-key rule already exists for last-writer-wins `concurrent` (`concurrent.rs` `report`, pairs from `concurrent/writes.rs::operation_writes`). Fix: move the matching loop of `report` into `overlaps` and add `pub fn conflict_keys(operations, commits) -> Option<Vec<ConcurrentWrite>>` (theirs from the commits' operations, ours from the request's; `None` when an operation array is not understood; sorted, uncapped). The server enrichment (`reads/changes/conflict.rs` `checked`/`enrich`) takes the rejected batch's operations (`Some` only for strict `apply_batch`/`apply_batch_file`, scoped or plain) and adds `conflictKeys` inside `changedSince` from the same commits as `changedIds`, capped at 200 with the shared `truncated` flag. `import_asset` passes `None` and its `changedSince` is unchanged. Instructions and `author-frame.md` name the field (single-line edits).
   - AC: a winner writes `text` and `name` on `text`; a strict loser writing `text` on `text` and `fill` on `frame` gets `"conflictKeys":[{"nodeId":"text","key":"text","revision":2}]`, `truncated:false`. The same batch with `pageIds` gets the latest writing revision. A loser disjoint from the winner gets `conflictKeys:[]` with `truncated:false`; a history gap gives `[]` with `truncated:true`; over 200 keys gives 200 entries and `truncated:true`. An `import_asset` conflict has no `conflictKeys`. Storage tests: matching key only, disjoint key on the same node gives none, create/delete match every key on that ID, latest revision wins, token/style/note IDs, unreadable history or request gives `None`; the `concurrent` report output is unchanged.
2. **FB-11: export retention flags and variables.** `ExportRetention` (`jobs/export_store.rs`) and `Config::export_files` existed with no startup wiring, and `docs/SERVER.md` said "no environment override". Fix: `--export-ttl-secs N` / `FAGENT_EXPORT_TTL_SECS` (default 86400, from 60 to 604800) and `--export-budget-mib N` / `FAGENT_EXPORT_BUDGET_MIB` (default 512, from 48 to 8192; 48 MiB is one job's maximum, so the newest job always fits). A flag overrides its variable; an unset or empty variable keeps the default; only ASCII digits, at most 9, are accepted. Errors name the flag or variable: `FAGENT_EXPORT_TTL_SECS must be a whole number of seconds from 60 to 604800`, `--export-budget-mib must be a whole number of MiB from 48 to 8192`. Parsing lives in `startup/export_retention.rs` with an injectable lookup (as `note_limits.rs`); `main.rs` sets `config.export_files` and prints non-default values once. The `export_nodes` description and `docs/SERVER.md` say the URL can end before `expiresAt` when the budget evicts the export (`EXPORT_EXPIRED`, 410) and that a restart forgets every export.
   - AC: unit tests for defaults, empty variables, flag over variable, both bounds and junk (`+60`, ` 60`, `1e3`, `59`, `604801`, `47`, `8193`, `1.5`); `startup_env` fails startup on `FAGENT_EXPORT_TTL_SECS=59` and `--export-budget-mib 47` with those messages, and a valid flag wins over an invalid variable.

## Decisions

Decided while the user was away (orchestrator acting for the user, 2026-11-30); open to revision.

| # | Question | Chosen | Alternative |
| --- | --- | --- | --- |
| 1 | Where the keys go | `conflictKeys` inside `changedSince` | A top-level error field |
| 2 | Who computes them | Server enrichment through a new storage `pub fn conflict_keys` over the same commits as `changedIds` | Storage attaches them to `StorageError::conflict` |
| 3 | Shape and cap | `{nodeId, key, revision}` (the `ConcurrentWrite` triple), at most 200, shared `truncated` | 20 entries plus a `conflictTotal` count, as `concurrent` |
| 4 | "Our" writes | `operation_writes` of the request; `delete_subtree` matched on its own ID only | `batch_writes` with deleted descendants expanded (needs the staged candidate, which a rejected batch does not have) |
| 5 | Config units | Whole seconds and MiB with ranges | Humanised values such as `24h`, `512MiB` |

## Verify

```sh
cargo test -p fagent-storage concurrent
cargo test -p fagent-server --test conflict_changes --test scoped_concurrency --test ocd_scoped --test notes --test structured_batch --test structured_authoring
cargo test -p fagent-server --test startup_env --test export_retention --test tools_budget --test skill_layer --test discovery_workflow -- --nocapture
cargo test -p fagent-server --bin fagent-server export_retention
cargo test -p fagent-server --lib export_store
cargo clippy -p fagent-storage -p fagent-server --all-targets -- -D warnings
cargo fmt --all --check
scripts/check-public-content.sh
```

Failures in tests that need the Chromium render worker or PostgreSQL (`startup_env` listener tests, the prerender note test) are compared against `fix/feedback-overrides` at `e13f74e`.

## Outputs

Commits on the branch; docs (`SERVER.md`, `SERVER-OPERATIONS.md`, `PAGE-CONCURRENCY.md`, `NATIVE-RUNTIME.md`); a `docs/agents/LOG.md` entry with the decisions; item 9 in Task 46 marked with this task; the result below.

## Result — 2026-11-30

| FB | Result |
| --- | --- |
| FB-6 | Done: a strict batch's `REVISION_CONFLICT` carries `changedSince {fromRevision, toRevision, changedIds, conflictKeys:[{nodeId, key, revision}], truncated}`; `import_asset` keeps the old shape. Storage `conflict_keys` shares `overlaps` with the `concurrent` report, whose output is unchanged. |
| FB-11 | Done: `--export-ttl-secs` / `FAGENT_EXPORT_TTL_SECS` (60–604800, default 86400) and `--export-budget-mib` / `FAGENT_EXPORT_BUDGET_MIB` (48–8192, default 512); non-default values are printed once at startup. |

- `tools/list`: 32,752 B before, 32,756 B after (cap 32,768). To fit, the `export_nodes` description dropped "(overflowing children are cut)", which repeats "cropped to its own layout bounds", and says "default 24h, sooner on budget eviction; lost on restart".
- Verified: every command in "Verify" passes except three tests that fail the same way on `e13f74e`: `notes::a_notes_only_commit_enqueues_no_prerender` (Chromium render worker) and the `startup_env` PostgreSQL tests `invalid_postgres_url_fails_without_echoing_credentials_or_opening_sqlite` and `valid_postgres_limits_and_defaults_reach_the_connection_attempt`.
- Limits: history reads stop at 100 commits, so older overlaps come back as `truncated:true`; a strict call clones its operations (at most 2 MiB) for the enrichment; a larger export budget is RAM held by the server process.
