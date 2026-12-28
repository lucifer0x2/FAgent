# FAgent coordination log

Append-only. Rules for entries:

- One dated heading per task: `### <task> — YYYY-MM-DD`; each entry is a few lines.
- Record only decisions, final results, blockers and links to reports. Do not copy content that already lives in `docs/TASK*-REPORT.md`, `tasks/`, test output or git history; no intermediate numbers.
- Log at every assignment, result received, blocker found and before stopping. Never write secrets or the user's private data paths.
- When this file exceeds ~300 lines, delete closed entries; record any technology or approach that was dropped in `docs/REJECTED-APPROACHES.md` first.

### Task 30 follow-ups (Vello engine worker) — 2026-11-17

- Task 30 accepted: Worker engine; Vello is the viewer default since 2026-11-17 and `?renderer=canvas2d`/`?scene=server` keep Canvas2D. Details and measurements: `docs/VIEWER.md`, section "Vello engine".
- Still open: the `npm run test:e2e` harness is broken (`compareViewer`; already failing before Task 30); the Layers panel is virtualized but the ~90 ms long task on large boards was not re-measured; Safari 26 has not been measured.
- Safari WebGPU renders blank while WebGL2 works. Cause unconfirmed (hypothesis: `transferToImageBitmap` of a WebGPU OffscreenCanvas in a Worker returns an empty image). Mitigation: a 16 px present probe at attach, uncaught GPU errors caught, and automatic fallback to WebGL2 with a note; the `gpuFault=blank|throw|error` hook simulates it on Chromium. Not tried on real Safari/iOS.

### Task 34 — Vello CPU export — 2026-11-17

- Decision: export (`render_frame`, `export_nodes`) moves to `vello_cpu` plus native compute; the build-time env `FAGENT_RENDER_BACKEND=chromium|vello` (default `chromium`) picks the backend, and the native build uses `vello`. The `rust`/tiny-skia backend is removed (`paint-core` stays). Final goal: no Node/Chromium in the runtime. Native `vello-gpu` (phase 5) is skipped because raster is under 40% of job time.
- Phases 1–3 done and phase 4 partly done; merged into `main`. Parity with Chrome is not exact (text up to ~6.6%); the user accepted it. Report: [PURE-RUST-EXPORT.md](../PURE-RUST-EXPORT.md).
- Not run yet: `docker build`, a real `build-release.sh`/`deploy.sh`; the Kubernetes probe still uses `node`. `cargo clippy --all-targets` on the server fails in files this work does not touch; `native_layout_parity` fails independently of it.
- Waiting on the user: whether to drop the runtime `RENDER_BACKEND` override.

### Render speed — Tasks 35, 36, 37 — 2026-11-17

- Priority order set by the user: 34 → 36 → 37 → 31/35 → 33.
- Task 36 (web: bounded progressive drawing, removal of the ~300 ms Suspense delay, parallel font/image loading, `MessageChannel` yield) targets All pages cold load ~4.0–4.8 s → ~2.5 s. Constraint: do not preload App or fetch project data before `ViewerGate` opens (`app-shell-smoke.mjs` enforces it).
- Task 37 (Rust: HarfRust shape plan cache, paint/path prebuilt in `Prepared`; wasm build flags and allocator are an optional phase). Task 35 (frame-scoped resolve per revision, byte-exact oracle). Small-node LOD at low zoom goes to Task 31; compute pool, scene cache in IndexedDB and `/snapshot`/JS compression go to Task 32.
- Open: Tasks 31, 32, 33, 35, 36, 37 not assigned yet.

### Task 38 — Kubernetes public smoke — 2026-11-17

- Code review of `56db62b..HEAD` found 8 issues; 7 are fixed with tests. The eighth is shelved as [Task 38](../../tasks/38-kubernetes-public-smoke-live-updates.md): the Kubernetes smoke and three docs still assert the old `/api/v1/viewer` body, which gained `liveUpdates`. Low priority because the user no longer uses Kubernetes.
- Public viewer live updates are off by default (`FAGENT_PUBLIC_LIVE_UPDATES=on` enables them); contract in `docs/SERVER.md`, section "Public live updates". Viewer overscan is the env `FAGENT_VIEWER_OVERSCAN`, default 0 (off), served through `/api/v1/viewer`.
- Not verified: Mac Mouse Fix and real touch screens for the gesture fixes.

### Agent feedback: known limitations — 2026-11-17

- Already on `main`: `import_asset` by inbox `path`, root frame `height:"hug"`, `apply_batch_file` (now also accepts `.ocd`), `import_assets` (1–50 items in one revision), `find_nodes` with `instances: reference|expand` (default reference; skips virtual instance children, reports `skippedInstanceMatches`).
- Rendering a frame at a past revision is not built: [Task 39](../../tasks/39-render-past-revision.md), backlog.
- Layout and instance limitations triage: one real bug (`crates/layout/src/tree.rs` treats a free container as an anchor only for percentage-sized children, ignoring `fill`); two cases mostly by design with gaps (stretch inside a hug parent, an unset axis treated as hug once stretched); `clip` missing on instances, by design; slots and breakpoints that resize children are missing features. Proposed order: A free-container anchor bug, B stretch/hug gaps, C `clip` on instances, D breakpoint resizing of children, E slots; waiting for the user to choose.
- PostgreSQL `apply_batch_file` returned `STAGING_UNSUPPORTED`; fixed by "read batch files from the inbox root on every engine", merged into `main` on 2026-11-17. Native deploy waits for the user.

### Repository restart — 2026-11-17

- At the user's request the repository restarts with fresh git history, English only. Removed: closed tasks 01–19b, their reports, research for dropped directions, `docs/recommend-features/`, `docs/agents/history/`, `docs/checkpoints/`, old spikes (`rust-export`, `responsive-proposal`). Dropped technologies are summarized in `docs/REJECTED-APPROACHES.md`.
- Non-English test strings and fixtures were replaced with English (accented Latin where a test needs diacritics); non-English Chromium-measured corpus entries were removed rather than translated.
- New rules in `AGENTS.md`: English-only content and a blocking "Public repository" rule. `scripts/check-public-content.sh` (run by `.githooks/pre-commit`) blocks local absolute paths, real tailnet hosts, secrets, non-example emails and the names in the untracked `.private-patterns`.
- Open-source scrub: client project names, IDs, slugs and snapshot hashes, real backup names, a real tailnet host and the migration scripts for the previous product were removed; machine notes moved to the untracked `CLAUDE.local.md`. Limitation IDs that pointed to the previous product's feedback list were replaced with plain descriptions.
- The README screenshots and motion GIF were removed because the demo frame's footer showed the previous product name.

### Task 40 — Liquid glass shader — 2026-11-18

- Packaged [Task 40](../../tasks/40-liquid-glass-shader.md) (backlog) at the user's request: backdrop blur and a glass material (refraction, chroma, specular) through a custom WGSL pass plus a `vello_cpu` reference, because Vello 0.4 only executes Flood, GaussianBlur, Offset and DropShadow filters.
- Open: not assigned; phase 0 spike decides segmented rendering vs prefix re-encode and the WebGL2 path.

### Task 41 — Node-memory engine — 2026-11-18

- Packaged [Task 41](../../tasks/41-node-memory-engine.md) at the user's request after the commit-path review: one engine struct in `crates/node-memory` with no database knowledge, always on, full validation once at load, diff-only validation per commit with per-op checks kept, error order among end-of-batch errors allowed to change, no pre-expanded instances.
- Decisions: struct name `NodeMemory`; invalid stored data is admitted, served, counted and logged with ids/codes only; spike 1b result (c) adopted, one persistent `ProjectState` over a hand-written radix trie (`imbl` allowed for the spike only); pure diff-only validation, a stored defect rejects a batch only when the batch's closure reaches it; the expanded-node limit follows `Limits.max_nodes`; phase 4 runs on `feat/node-memory-optimization`, which carries the whole task; `memory_snapshot`/`evict_memory` removed (2026-11-19).
- Phases 1–4 done 2026-11-18/19 (boundary, validator trait and admission, delta rules, cleanup of Moka, test-only oracles and shadow code). Results, measurements and behavior changes: [TASK41-REPORT.md](../TASK41-REPORT.md).
- Review fixes 2026-11-19: links into a frame whose recreated parent changed kind, the note limit on stored excess, flow names through a `flow:` index, per-master expanded-size counters, shared component-graph walk and commit staging; see the report's "Review fixes".
- CodeRabbit review of PR #5, 2026-11-19/20: 15 code findings fixed (`2a1e2f8`, `ba67292`, `dc76d06`); commit validation now expands one affected instance at a time; tests and review-only items deferred (local notes). See the report's "CodeRabbit review fixes".
- Merged to `main` in PR #5 (`74f3a87`, 2026-11-20); docs, report and spike 1b bench examples follow on `docs/task-41-docs-bench`.
- Open: phase 5 (lazy expansion cache, optional); ~900-instance edits validate in 15–22 ms at 200k; admission ~0.8–1.0 s per 200k load; removing write-path expansion entirely (rule 6 vs rule 7).

### CodeRabbit pull request review — 2026-11-18

- Added `.coderabbit.yaml` (schema v2, checked offline against `schema.v2.json`): English-language reviews, AGENTS.md as a code guideline, Betterleaks/TruffleHog/Presidio scanners on, and three `error` pre-merge checks (English only, no secrets or passwords, no local absolute paths). Feature review: per-area path instructions (storage, node-memory, scene-input, server, layout/text/paint, viewer) and four `warning` checks (task acceptance criteria from `tasks/`, tests for behavior changes, contract and docs in sync, no rejected approach). `auto_approvals` requests changes while a blocking check is open; authors cannot self-approve through `@coderabbitai approve`.
- CodeRabbit is advisory review on top of the deterministic gate; `public-content.yml` (check script plus gitleaks history scan) stays the blocking check.
- Open: the maintainer installs the CodeRabbit GitHub App on the repository and, if wanted, marks `public-content` and `CodeRabbit` as required checks on `main`. Public repositories under 10 stars get reviews only on `@coderabbitai review`.

### Viewer large-board load (Tasks 36/37 partial) — 2026-11-26

- User report: a large project's All pages board (~225 frames) takes over 7 s to render. Work on `perf/viewer-large-project` (from `feat/note-limits-env`); started on a loaded machine, measured and finished on a quiet M3 Pro.
- Decisions: paced progressive draws with `frame` messages held until the image that shows them (`drawPacing.ts`, `workerRuntime.ts`), `MessageChannel` yields between frames (`yieldTask.ts`) but timer polling for GPU waits (`pollTask`), per-font HarfRust shape plan cache (`crates/text/src/plans.rs`), cold-load benchmark `test:engine-load`. Item 2's "off-viewport commits do not dirty the board" dropped: pacing bounds the draws instead.
- Result: All pages `synced` 8.6 → 2.8 s on a synthetic 229-frame board; table, method and rerun commands in `docs/VIEWER.md` "Measurements — 2026-11-26". Committed in five pieces and pushed at the user's request as PR #8 (not merged).
- Not run: `test:react` (`app-shell-smoke.mjs` needs the pinned Chromium); `cargo test -p fagent-server` render tests need the Chromium render worker (same failure list on `77e2430`).
- Open: Task 36 items 3–4 and `--base-url`, Task 37 items 1 (native bench), 3–4, Task 35, parallel compute workers (needs a design decision).

### Task 42 — Engine persistent scene cache — 2026-11-27

- User request: after PR #8 a ~225-frame board still takes ~6 s on a loaded machine; make later opens very fast through caching. WebGPU initialization (~3.8 s before the first frame on the user's machine) stays out of scope for now. Packaged as [Task 42](../../tasks/42-engine-persistent-scene-cache.md) (takes over the engine-path parts of Task 32 items 4–5; order 42 → 36 → 37 → 31/35 → 33).
- Built on `perf/engine-scene-cache`, then committed on `perf/viewer-large-project` at the user's request, pushed to PR #8 with the review fixes below. A test release of the uncommitted tree ran on port 3900 for the user to try.
- Decisions: records are `serde_json` with exact floats (no new dependency); imports wait for the backend like compute; restored frames skip the first-frame draw; item 5 done (worker Cache API keyed by font hash); the fixture's white fills became one token for `--edit-shared`.
- Result: the task file's status and `docs/VIEWER.md` "Measurements — 2026-11-27 (engine scene cache, Task 42)".
- Verified: web tests 161 + 61, `test:react` (on installed Chrome via a test-only preload; the pinned Chromium is absent), typecheck, `cargo test`/fmt/clippy for `fagent-engine-wasm` (wasm32 clippy: one older warning in `web/backend.rs`), `test:engine`, `test:engine-board --strict`, `test:engine-cache`.
- Open: `frame_keys` still blocks the attach on a changed ETag (Task 35); Safari/Firefox not measured; the browser HTTP cache is off in all benchmark runs (Playwright routing).

### Agent feedback triage (Tasks 43–46) — 2026-11-27

- User request: turn the maintainer's private agent-feedback log (52 items) into a fix plan, then into one task per phase for other sessions. Read-only trace against `main` at `7d71753`, whose server crates equal the deployed build.
- Packaged [Task 43](../../tasks/43-feedback-phase1-small-fixes.md) (small fixes; four slices with disjoint files), [Task 44](../../tasks/44-feedback-phase2-instance-overrides.md) (deeper instance overrides, context size; after 43 slice B), [Task 45](../../tasks/45-feedback-phase3-semantic-changes.md) (behavior changes waiting for user decisions) and [Task 46](../../tasks/46-feedback-phase4-feature-backlog.md) (feature backlog index). Items are named `FB-n` after the log's numbering; examples are synthetic.
- Already fixed on `main`: FB-3, FB-4, FB-6, FB-7, FB-9 (b, c), FB-11, FB-20, most of FB-8. Not reproduced from code: FB-1, FB-27 (Task 43 reproduces them first).
- Supersedes the open layout and instance triage in "Agent feedback: known limitations — 2026-11-17" (its items are in Tasks 43–46).
- Replaced a private task name in Task 39 with a generic description.
- Open: nothing assigned; branch `fix/agent-feedback` holds the task files.

### Task 43 (agent feedback, phase 1) — 2026-11-27

- User request: implement [Task 43](../../tasks/43-feedback-phase1-small-fixes.md); four subagents built slices A–D in parallel worktrees (`fix/feedback-ocd`, `-instances`, `-reads`, `-storage`); the lead reviewed each and merged them into `fix/agent-feedback` (not pushed).
- Result: every item fixed, message-only or documented as the task asks; FB-27 not reproducible (pinned by tests); FB-14 traced to the client (the server sends U+E40D intact). Per-item table in the task's "Result".
- Decisions: every `free` container is `Position::Relative` (no golden moved); `render_frame` over area returns `PIXEL_BUDGET`; new cursor format; discovery-workflow budget raised to 105,000 B (user); new tool texts trimmed to keep `tools/list` within 32 KiB.
- Verified: crate tests show only the 41 failures already on `main` (Chromium worker, prerender note test, two `startup_env` PostgreSQL tests); clippy, fmt, public-content check; PostgreSQL ignored tests through `scripts/task19-check.sh`.
- Open: Chromium-path checks not run end to end (no worker in tests); font override keys deferred; Tasks 44 and 45 can start (44 depends on slice B, now merged here).
- Self-review: fixed `inspect_layout` overflow paging (a huge `diagnosticsOffset` overflowed; a byte budget made `nextOffset` skip dropped items); other review findings checked and left as designed.
- PR review (CodeRabbit, 6 findings + docs check): all fixed. Capabilities publish `overrideKeys`; enqueue/paint admission and the hug-root `maxHeight` use whole device pixels; bare `clip` is rejected on `@token`; read cursor scopes end with a 128-bit digest of all bound fields (golden cursors regenerated, no page boundary moved); an overflow page the budget empties keeps `nextOffset` and sets `budgetTooSmall`; `deletedNoteIds` documented in SERVER/CONTRACT.

### Task 47 (native desktop app) — 2026-11-28

- Packaged [Task 47](../../tasks/47-native-desktop-app.md) at the user's request: `fagent-server` stays the headless binary; new `fagent-desktop` runs the viewer with an optional in-process server sharing one `Storage`/`NodeMemory`. Cases C0–C5 (default: local SQLite, MCP off), settings with port/database probes, remote-server mode, tray.
- Phase 0 is a decision gate (native `vello_gpu` + UI toolkit choice).
- Revised after a code check and user decisions: SQLite `.instance.lock` makes a shared `~/.fagent` one-process-at-a-time (locked-root flow added); PostgreSQL probe must not call `with_config` (it initializes the schema); a port change rebuilds `AppState` (`base_url` is fixed per `Config`); live updates are in-process only; tray hides and freezes state; tabs; External mode includes loopback servers; every MCP change restarts `AppState`; PostgreSQL is user-managed (no cross-process live updates).

### Task 44 (agent feedback, phase 2) — 2026-11-28

- User request: implement [Task 44](../../tasks/44-feedback-phase2-instance-overrides.md) on `fix/feedback-overrides` from `main` at `2983fd4`; item 5 by a subagent on `fix/feedback-context-size`.
- Result: every item fixed; user decisions, the item 2 cause and the per-item table are in the task's "Result". `components` in `get_design_context` is now a paged array (breaking; no viewer code read it).
- Verified: crate tests show 41 failures, all also failing on `main` at `2983fd4` (Chromium render worker, the prerender note test, PostgreSQL/listener `startup_env` tests); the seven new Task 44 tests and the item 5 tests fail on `main`; clippy `-D warnings`, fmt, public-content check.
- Open: the `get_design_context` tool text does not describe `components` paging (`tools/list` 32 KiB cap); the `instances_mcp` paging assert after a render step does not run without Chromium; pushed to `fix/feedback-overrides` at the user's request; PR #12 opened later.
- Code review (subagent, `code-review` skill): no blocking findings. Fixed the OCD error for a path whose first segment spells a prop shorthand (`w/label`); documented that a master breakpoint rule still wins over an instance `layout` patch and that `@set overrides={}` changes nothing (`overrides=null` clears); a bare `use` key equal to a layout shorthand now patches the instance root, like other instance keys (left as is).
- PR #12 CodeRabbit round 1 (2026-11-30): `@set x overrides=null` is now a whole write, so descendant writes in the same statement replace the stored overrides instead of merging into them (OCD and server tests). Log trimmed to point at the task's "Result". `fagent-server` tests: the same 41 failures as on `4eddb1c`; clippy `-D warnings`, fmt, public-content check pass. Round 2: restored the task file heading that a scripted edit had broken.

### Task 48 (conflict keys, export retention config) — 2026-11-30

- Assignment: Task 46 item 9 as [Task 48](../../tasks/48-feedback-conflict-keys-export-config.md) on `feat/feedback-conflict-keys` (PR base `fix/feedback-overrides`); a paused worker's WIP commit was finished by a subagent.
- Decisions, decided while the user was away (orchestrator acting for the user; open to revision): `conflictKeys` inside `changedSince`, computed by the server from storage `conflict_keys`, capped at 200 with the shared `truncated`, "our" writes from the request (no descendant expansion); retention in whole seconds and MiB with ranges.
- Result: FB-6 and FB-11 done; `tools/list` 32,756 B (cap 32,768) after trimming the `export_nodes` description; details in the task's "Result".
- Verified: storage `concurrent` and `guard`, the server conflict/scoped/OCD/notes/batch/authoring, `startup_env`, `export_retention`, `tools_budget`, `skill_layer`, `discovery_workflow` tests, the bin and `export_store` unit tests, clippy `-D warnings`, fmt, public-content check. Only the prerender note test and two PostgreSQL `startup_env` tests fail, the same on `e13f74e`.

### Task 45 (agent feedback, phase 3) — 2026-11-30

- Assignment: implement [Task 45](../../tasks/45-feedback-phase3-semantic-changes.md), all four items. Decisions: the task's recommended option for each item, applied while the user was away; open to revision. FB-18 hidden takes no space; FB-36/47 (a) authored-clip info and (b) ink tolerance max(1.5 px, 0.1 em); FB-44 shadow in states; FB-34 option (a), document plus `TEXT_SPACE_COLLAPSED`.
- Paused once by the user (token budget); wip was kept on `draft/*` branches, which were deleted when the real branches were pushed. Rebased onto `main` after PR #12 (Task 44) merged.
- Process: a plan, implementation and two code-review rounds per item by subagents; one PR per item against `main`, plus CodeRabbit.
- Result: per-item table and open points in the task's "Result". No scene or renderer version bump (additive optional fields).
- Verified: per-crate tests, clippy `-D warnings`, fmt, web `npm test`/typecheck, `test:renderer` and the public-content check pass. Failures that also fail on `main`: storage `instances_override_readonly_inuse_and_atomic_errors`, `multi_viewport`, `native_layout_parity` (missing font fixture), and Chromium tests without a built renderer.

### Task 51 (duplicate_subtree) — 2026-11-30

- Assignment (orchestrator, user away): implement FB-41 as [Task 51](../../tasks/51-duplicate-subtree.md) on `feat/duplicate-subtree` from `fix/feedback-overrides` (rebased onto `d840235`).
- Decisions (orchestrator acting for the user; open to revision): one apply-time planner shared by `Candidate` and node-memory; ids `prefix + id`; links and hover triggers inside the copy remapped, `flowStart` dropped, no notes; masters copied as new masters; result `idMap` per operation index; 10,000 nodes per op; scoped mode rejects page and root-frame copies.
- Result: JSON op, OCD `@dup`, `idMap` on commit/dry run/replay, scoped guard and same-batch-delete fix done; details and verification in the task's "Result". `tools/list` fits its cap by dropping the redundant `minLength: 1` of the shared id schemas (32,752 B to 32,400 B).
- Review round 1 fixes: scoped guard covers in-batch root frames, per-op node-cap, note-id and outside-trigger checks in the planner, `placement` for beside-the-source copies, OCD `idMap` keys documented; see the task's "Result".

### Task 49 (dashed strokes) — 2026-11-30

- Assignment (orchestrator acting for the user): implement FB-39 as [Task 49](../../tasks/49-dashed-strokes.md) on `feat/dashed-strokes` from `main`; decisions (`dash:[on, off]`, uniform width/color, Vello only, no version bump) are in the task file.
- Result: validation, scene model, `paint-core` check, Vello `dash.rs`, state scenes, HTML preview and docs done; deviations and open items in the task's "Result".
- Verified: crate tests for scene-input, layout, paint-core, paint-vello (`export`), engine-wasm, storage stroke/instance tests, `fagent-server` lib and the stroke/state/instance/budget/native integration tests pass (Chromium tests with `PLAYWRIGHT_BROWSERS_PATH`); clippy `-D warnings`, fmt, web `npm test`/typecheck, `check:renderer`, `test:renderer`, `test:pipeline`, public-content check.
- Review round 1: `dash: []` is solid (merge patches delete `null`), dash corners and positions no longer depend on the device scale, and all validators check dash lengths as `f32`; tests added, see the task's "Result".

### Task 50 (text maxLines and ellipsis) — 2026-11-30

- Assignment (orchestrator for the user): implement FB-15 as [Task 50](../../tasks/50-text-max-lines-ellipsis.md) on `feat/text-ellipsis`; decisions and the result are in the task file.
- Result: `maxLines` and `textOverflow` validate, lay out and render with a measurer-side ellipsis in every Rust-measured scene; the Chromium export backend clips with `TEXT_ELLIPSIS_UNAVAILABLE`; no version bump.
- Verified: text/layout/scene-input crates, storage `text_props`, scene-wasm `advisories`, server budget, skill and props tests, clippy `-D warnings`, fmt, renderer and web checks, public-content check (commands and results in the task's Result).

### Task 36 rest (Suspense delay, parallel fonts/images, re-measure) — 2026-11-30

- Assignment (orchestrator, user away): finish [Task 36](../../tasks/36-viewer-cold-load-quick-wins.md) items 3, 4 and 6 on `perf/viewer-cold-load-rest` from `main` (`ce4dd2e`). The approved test instance is not available on this machine: measurements use the script's temporary SQLite fixture, before and after on the same machine. Decided while the user was away; open to revision.
- Result: items 3 (`routeModule`, no Suspense throttle) and 4 (parallel fonts/images, font lookahead, shared request slots) done in PR #22; measurements in `docs/VIEWER.md` "Measurements — 2026-11-30", result and unmet AC (test-instance numbers, `--base-url`, worker `render` ≤ 350 ms) in the task file.
- Verified: see the task file "Result (2026-11-30)".

### Task 37 items 1, 3, 5 (native bench, prepared paint cache) — 2026-11-30
- Assigned: native bench (item 1), prebuilt colors/paths in `Prepared` (item 3), `docs/VIEWER.md` before/after (item 5); item 4 only if time allows. Branch `perf/paint-prepared-cache` from `main` ce4dd2e.
- Result: native paint bench (`crates/engine-wasm/examples/paint_bench`), prepared colors/paths in `crates/paint-vello/src/prepared.rs` (non-allocating `color::parse`), before/after in `docs/VIEWER.md` "Measurements — 2026-11-30"; details in the task's "Result — items 1, 3, 5". Pixel digests identical; native draw at Fit −13%, Chrome pan at Fit −4% (AC −10% not reached, cause recorded); `Prepared` +2.6 MB on 7,250 nodes. Item 4 not started.
- Verified: paint-vello (also `--features export`), text, scene-wasm, engine-wasm tests (engine-wasm `summary_matches_the_json_scene_the_canvas2d_path_receives` fails on base `ce4dd2e` too), clippy `-D warnings`, fmt, public-content check. Two internal review rounds; a `Prepared` must be drawn with the node list it was built from (decided while the user was away; open to revision).
- Item 4 (partial): engine wasm built with fat LTO + one codegen unit (`compute` −3.5%, `.wasm` −12.5% raw, draw unchanged); `wasm-opt`, allocator and `FxHash` not tried. `test:engine` stops at the Canvas2D smoke step with both builds.
- Verified: `parity.mjs --gpu` report and all 308 PNG digests identical to `ce4dd2e`; `fagent-server` tests fail the same 42 tests as on `ce4dd2e`. PR #21; CodeRabbit round 1 addressed.

### Task 52 (zoom-dependent node LOD) — 2026-11-30

- Assignment: implement [Task 52](../../tasks/52-zoom-band-node-lod.md) on `perf/zoom-node-lod` from `main` (`96367eb`); user decisions A–C (collapse rule and stand-ins, dynamic threshold with presets, 60 Hz draw cap) are in the task's "Decisions (user, 2026-11-30)". This run: baseline and phase 0 (measurement gate) only.
- Baseline on `a8fb805` (docs only over `96367eb`): paint-vello tests, clippy, fmt, `build:engine-wasm`, web `npm test`/typecheck, `test:engine` and `test:engine-board` (installed Chrome, `FAGENT_TEST_CHANNEL=chrome`) and the public-content check pass; engine-wasm `summary_matches_the_json_scene_the_canvas2d_path_receives` fails as on earlier bases; `web/tests/engine-lod.mjs` does not exist yet; `parity.mjs --gpu` cannot run here (pinned Chromium missing from `.runtime/browsers`).
- Phase 0 result: `paint_bench --split`; strips are the largest part of a Fit encode, so phase 1 proceeds (split in `docs/VIEWER.md` "Measurements — 2026-11-30 (Fit draw split, Task 52 phase 0)"); not started in this run.

### Task 52 phase 1, Rust side (node LOD in paint-vello and the engine) — 2026-11-30

- Assignment (orchestrator): decisions A1–A8 on `perf/zoom-node-lod` (not A9 grouping); the web half (B, C, worker `set_lod` call) runs in parallel in a separate worktree.
- Result: `EncodeOptions` `collapse_below_px`/`lod_scale`/`stand_in`/`elide_clips`; stand-ins in `crates/paint-vello/src/lod.rs` (f32 rects and longest sides, coverage color, own-fill variant); policy (√2 bands, 4-band ramp, 0.5 gate, backdrop shadow skip) in `crates/engine-wasm/src/draw.rs`; wasm `Engine.set_lod(collapse_below_px: f32)`, default off; stats `visited`/`collapsed`, image clip layers counted in `layers`. Measurements in `docs/VIEWER.md` "Measurements — 2026-11-30 (node LOD, Task 52 phase 1)".
- Verified: LOD-off `paint_bench --frames 400` hashes equal the phase 0 baseline; with LOD on, `dpr2_frame1` and export hashes unchanged; paint-vello (also `--features export`) and engine-wasm tests (only the known `summary_matches_the_json_scene_the_canvas2d_path_receives` failure), clippy, fmt, `build:engine-wasm`, public-content check.
- Experiment: clip elision with the gate off changes all three CPU hashes (numbers in the task's Result), so it stays gated. `parity.mjs --gpu` not run: pinned Chromium missing.

### Task 52 phase 1 integration (wasm `set_lod` in the web viewer) — 2026-11-30

- Result: rebuilt module; `set_lod` is required in `engineApi.ts` and called directly (the pre-Task 52 fallback and `status().lod.supported` are gone); `RenderStats` matches the render report (`width`/`height`/`scale`, `visited`, `layers`, `collapsed`). `test:engine-board` now checks Fit with `?lodPx=` 0/20/32 and fails under `--strict` unless 32 collapses and 0 does not: at Fit (device scale 0.189) the ramp halves N, so 20 collapses nothing on that board. `docs/VIEWER.md`: collapse rule, bands/ramp/gate, gated clip elision and shadow skip, stats, known limit, and "Measurements — 2026-11-30 (node LOD, Task 52 phase 1)".
- Verified: as the baseline (only the known engine-wasm `summary_matches_…` failure, `engine-lod.mjs` absent, `parity.mjs --gpu` blocked by the missing pinned Chromium); LOD-off `paint_bench --frames 400` hashes equal the baseline; `test:engine` and `test:engine-board` pass with installed Chrome.

### Task 52 web side (draw cap, dynamic threshold) and review fixes — 2026-11-30

- Result (B, C): `10e6918` 60/s draw cap (`DrawCap` in `web/src/engine/drawPacing.ts`, `VITE_FAGENT_MAX_DRAW_HZ`, `?maxDrawHz=`); `349cec2` screen-based collapse threshold (`lodSetting.ts`, `fagent.viewer.lod`, `?lodPx=`) and the Level of detail select. Details in `docs/VIEWER.md` "Level of detail"; deviations in the task's draft Result.
- Review fixes (branch `perf/zoom-node-lod-webfix`): a camera held by the cap during a load waits out the budget on a timer and draws before the next frame computes; worker tests for urgent draws within 8 ms of a camera draw at 120 Hz; docs say only camera redraws are capped (layout is urgent) and list the rule's rates (since replaced by the accumulator cap, `0446d5b`); the select is named "Level of detail: <value>" and shows a pinned `?lodPx=`; `vite-env.d.ts` only extends `ImportMetaEnv`.
- Verified: web `npm test`, typecheck, `test:engine` and `test:engine-board --strict` (installed Chrome, `FAGENT_TEST_CHANNEL=chrome`; the board checks the pinned select labels) and the public-content check pass. Not run: crates (other worktree), `parity.mjs --gpu` (pinned Chromium missing).

### Task 52 review fixes (rounds 1–2) — 2026-11-30

- Result: `774c119`, `da24a95` (zero-area strokes, placeholder clips, opacity-0, full op-order test, layer counting), plus this round: the worker asks the draw cap again after its wait (no second draw within one budget; the worker's delay rounds up), a non-clipping opacity-0 parent test, `docs/VIEWER.md` stand-in and layer-count notes, and `web/tests/engine-runtime.test.ts` split into a support module and `engine-runtime-pacing.test.ts`. LOD-off `paint_bench --frames 400` hashes unchanged.

### Task 52 clip elision at every scale (user decision) — 2026-11-30

- Assignment (orchestrator): the user approved installing the pinned Chromium 156 and decided clip elision runs at every scale while LOD is on; collapse keeps its scale < 0.5 gate; export, `vello_cpu` PNG and the parity worker (`set_lod(0)`) stay exact.
- Result: `View::options()` in `crates/engine-wasm/src/draw.rs` elides clips whenever `set_lod(n)` has n > 0; the bench flag `--elide-clips-always` sets `View::elide_clips_always`. Property tests: LOD off equals the plain encoder at every scale; LOD on at scale ≥ 0.5 collapses nothing and differs only by clip elision. Decision and numbers in the task's A5 and Result.
- Verified: `parity.mjs --gpu` PNG digests all equal on `main` (`96367eb`), branch HEAD and after the change (details in the task's Result). LOD-off `paint_bench --frames 400` hashes equal the baseline; with LOD on, `dpr2_frame1` now differs from `main` by clip elision.

### Task 52 review fixes (round 3) — 2026-11-30

- Result: `a17351d` the worker loops on the draw cap's wait until a held camera may draw (a shorter interval measured during the wait, or an early timer, no longer defers it past the next frame computation; regression test in `engine-runtime-pacing.test.ts`); `b2fcae8` `engine-smoke.mjs` waits for draws to settle before the overscan hold check (fixes the "worker did not redraw" race); `089c34d` a web test guards the paint bench's copies of the LOD auto-N constants.
- Verified: web `npm test`, typecheck, `cargo fmt --check`, clippy (`fagent-engine-wasm`), public-content check. `test:engine` (pinned Chromium) on a heavily loaded machine: the overscan check passed in every run; the other failures were the main-thread long-task limit.
- Review fix (round 4): the cap-wait loop has a deadline (`DrawCap.maxWait`: one budget and one frame interval; a wait starts only before it), so animation frames that keep drawing a camera stream no longer stall the next frame computation; regression test in `engine-runtime-pacing.test.ts`. Verified: web `npm test`, typecheck, public-content check.
- Review fix (phase 3 groups): `fcead1d` group colors are coverage sums (Σ area × premultiplied color over the rect, clamped; numbers in `docs/VIEWER.md`), `192be9d` node stand-ins add up side-by-side children the same way, `84b1fed` hash-bucket heap bytes and RGBA8 error wording, `79310b4` `paint_bench --scale` asserts grouped = ungrouped LOD-off pixels on the flat fixtures. Verified: paint-vello tests (+export), engine-wasm (known canvas2d summary failure only), clippy, fmt, `--frames 400` hashes equal, scale counts unchanged.
- Stop point (2026-11-30): phases 0–3 pushed on `perf/zoom-node-lod` (PR 1) and `perf/zoom-node-lod-scale` (PR 2), not merged; the task's Result has the AC table and open items (AC 5 partial, phase 2 defaults pending the user's approval after regenerating the images that `192be9d` changed).

### Task 52 PR #24 review fixes — 2026-11-30

- Fixed (PR #24's own code): `6cff1bf` `repaint-fixture.mjs` keeps a backend's forced cleanup registered until `stop()` has removed the data root (a signal during the exit wait left the backend running); `4923163` `engine-lod.mjs` fails a row whose worker draw history no longer reaches back before the gesture (truncated percentiles). The phase 3 log entry no longer repeats the group-color numbers from `docs/VIEWER.md`.
- Declined: judging the single gesture-end latency (`lastEventMs`) against 50 ms; AC 6's bound is the per-image latency p95, already judged, and one sample cannot carry a p95.
- Left to PR #25 (code from `perf/zoom-node-lod`): ancestor collapse ignoring a never-collapse descendant (`lod.rs`, a real defect), early exit in `units`, the zero-length threshold in `lod_tests.rs`, `paint_bench` compare/PNG error handling, the cap-wait deadline, the LOD set-before-call advisory and the phase-0 log entry.
- Verified: `node --check` on both harness files; a fake-server repro shows `killBackends()` during `stop()` now removes the data root and kills the child (the old fixture hangs); public-content check. The browser bench itself was not run.

### Task 52 PR #25 review fixes — 2026-11-30

- Result (PR #25 review plus the PR #24 findings on this branch's code): `lod.rs` marks a node never-collapsed when an unclipped child is (a clipping ancestor still collapses); `paint_bench` sheets and `paint-vello-png` call `Writer::finish`; the opacity-layer test stops at two paint units; the LOD pixel test ignores zero-length stand-ins, so LOD stays on; the worker records the LOD threshold only after `set_lod` succeeds; task 52 decision C and Result describe the shipped accumulator draw cap; `docs/VIEWER.md` lists the `paint_bench` LOD flags; earlier Task 52 log entries point to reports instead of repeating numbers.
- Declined: native-export LOD metadata cost (advisory, bounded by the 2,048-node cap); typed errors in the dev-only `paint_bench --compare` (panics already name the path and error); clamping the cap wait to the deadline (by design one wait may start before it, tested bound; clamping would hold the camera through the next frame computation). Open for the user: the `png` dev-dependency of `fagent-engine-wasm` (task Result). PR #24 is stacked on this branch and needs a rebase.
- Verified: `cargo test -p fagent-paint-vello` (also `--features export`), `cargo test -p fagent-engine-wasm` (only the known `summary_matches_…` failure), clippy `-D warnings` (also `--features cli`), `cargo fmt --all --check`, web `npm test` and typecheck, public-content check. New tests were checked to fail without their fixes.
- Decision (user, 2026-11-30): the `png = "=0.18.1"` dev-dependency of `fagent-engine-wasm` is approved as an exception to "no new dependency" (task 52 Authority and Result updated). PR #24 took this branch by merge, not rebase (its history has merge commits).
- Follow-up (CodeRabbit advisories on `4d35d22`): `startBackend()` kills the child and removes the data root when readiness fails (a never-ready fake server left both before, none now); `engine-lod.mjs` builds and reports into its own `artifacts/engine-lod/run-*` directory, so concurrent runs no longer share the bundle or `summary.json`. Verified: `node --check`, the fake-server repro; the browser bench was not run.
- Follow-up (CodeRabbit advisory on `49365ce`): the bench's final cleanup runs every step (browser, viewer, backend with its forced teardown on failure, temporary files) and reports failures instead of stopping at the first. Verified with injected browser/viewer shutdown errors: backend killed, data root and run directory removed, the run's own error still reported.

### Task 53 packaged — 2026-11-30

- User request: "the zoom band 0.35–0.5 is still slow". Packaged [Task 53](../../tasks/53-zoom-band-glyph-cost.md): phase 0 gate on glyph share of encode in that band, then candidate directions for the user to choose; depends on Task 52 merging. A scratch native band split (not committed) measured glyphs at ~80–85% of encode from device scale 0.25 to 0.7.
- PR review (CodeRabbit, 2 findings on AC 3): fixed. AC 3 allows candidate F's switch at rest, requires band-scale decisions (greeking today uses the exact scale, so it switches mid-band) and changes only towards more detail, and sends band-edge images to the user.

### Task 46 remaining items (agent-feedback backlog) — 2026-11-30

- Assignment (orchestrator, on the user's behalf): implement or defer every remaining Task 46 item on one branch `feat/agent-feedback-backlog` with one PR, in this order: FB-29 virtual-node notes, FB-44 multiple strokes, FB-8 URL import and larger assets, FB-49 frames above 16 Mpx, FB-25 breakpoint child props, FB-24 slots, FB-16/FB-48 past revisions (Task 39). Each item gets its own task file (54 onwards; Task 39 is reused). Design questions were delegated to the lead: each choice is recorded in its task file ("decided by the lead; open to revision").
- FB-29 → [Task 54](../../tasks/54-virtual-node-notes.md): notes on virtual nodes are stored on the authored instance with `virtualPath`; dangling paths are kept and flagged `virtualPathMissing`. Implemented.
- FB-44 → [Task 55](../../tasks/55-multiple-strokes.md): `stroke` takes a list of up to 4 entries (additive `extraStrokes`, no scene version bump). Implemented.
- FB-8 → [Task 56](../../tasks/56-asset-url-import.md): `import_asset` takes a public https `url` behind SSRF guards and a `FAGENT_URL_IMPORT=off` switch; the asset cap is 24 MiB (base64 stays 10 MiB). Implemented.
- FB-49 → [Task 57](../../tasks/57-large-frame-renders.md): native `export_nodes` PNGs up to 64 Mpx, drawn in row bands; `render_frame` stays at 16 Mpx. Implemented.
- FB-25 → [Task 58](../../tasks/58-breakpoint-child-props.md): per-node `responsive` patches chosen by the render viewport and applied in scene-input. Implemented.
- FB-24 → [Task 59](../../tasks/59-instance-slots.md): instance slots, first slice (no slot content on instances inside masters). Implemented.
- FB-16/FB-48 → [Task 39](../../tasks/39-render-past-revision.md): per-commit before-images rewind the latest snapshot within 1,000 commits / 64 MiB; `render_frame` and explicit-revision reads serve past revisions; `export_nodes` and HTTP scene routes stay latest-only. Implemented ([report](../TASK39-REPORT.md)).
- Review: every item passed a separate code review (at most two fix rounds each, findings and fixes in each task file's Result) and is on `feat/agent-feedback-backlog`; the lead ran the PostgreSQL suites on a fresh local PostgreSQL 17 cluster (no Docker; `postgres_unavailable` not run). Combined branch: `tools/list` 32,403 B, discovery 104,966 B.
- Result: all seven items implemented in [PR #29](https://github.com/lucifer0x2/FAgent/pull/29) (ready, not merged); CodeRabbit round 1 findings fixed or documented, round 2 approved; the URL fetch before the revision check and before-image retention are documented in `docs/SERVER.md`.

### Visual effects gap research — 2026-11-30

- Assigned: research only (no product code) on which visual effects FAgent lacks and which advanced effects are worth adding. Output: `docs/research/visual-effects-gap.md` on `docs/visual-effects-research`, one PR. Task files are proposed in the report, not created.
- Result: [visual effects gap report](../research/visual-effects-gap.md). Top basics: layer blend modes (S–M), layer blur (M), backdrop blur as Task 40 phase 1 (M–L), conic gradient via the `gradient_sweep` feature (S), text paint — gradient fill, shadow, stroke (M). Advanced: liquid glass (Task 40 phases 2–3, L), gradient alpha masks via a `DestIn` layer (M), noise/grain (M). Task files 54–59 proposed in the report, not created. Every code and crate reference was checked by a separate pass; no experiment was run (untested workarounds are marked as such).

### Task 47 phases 0–1 — 2026-11-30

- Assignment: phase 0a (record the toolkit decision), 0b (`spikes/desktop-shell` gates 1–5) and 1 (server embedding API) of [Task 47](../../tasks/47-native-desktop-app.md), on `feat/native-desktop` (phase 1 on a side branch merged in). Proposed toolkit egui 0.37 + egui-wgpu on wgpu 30, Slint 1.19 fallback. Task 52 paths are off limits; LOD wiring waits for phase 4.
- Spike result ([`docs/DESKTOP.md`](../DESKTOP.md)): `vello_gpu` works natively on Metal with egui on one wgpu 30 device. Gate 1 passes on the headless views (one window view at 0.74 device scale failed marginally on translucent shadow pixels); tabs/cameras and tray code paths pass the self-test; IME (Telex) and tray clicks need a manual check; Linux/Windows `cargo check` not verified (targets not installed). Recommendation: egui 0.37; the final toolkit choice is the user's.
- Phase 1 result: `fagent_server::embed` (`StorageOptions`, read-only SQLite/PostgreSQL probes, `ServerHandle`, `port_probe`), `Jobs` stop, `server` field on `GET /api/v1/viewer`; binary `--help`, errors and Ctrl-C unchanged. Each part had two review rounds; findings fixed.
- Open: phase 4 (LOD in `View`, native LOD threshold, own fixture instead of `#[path]` reuse of `paint_bench`) waits for Task 52 PR 1; rewording the `vello_gpu` line in `docs/REJECTED-APPROACHES.md` needs the user's approval. Stop point: branch pushed, no PR.
- First manual run (user): egui UI text was tofu (egui 0.37 has no default fonts; now bundled Noto Sans) and zoom stuttered in a 5–45% band (`vello_gpu` 512 px layer textures; now a 2048 px minimum). The remaining encode cost in that band is engine-side and waits for phase 4; the browser renderer uses the same 512 px default. Details in [`docs/DESKTOP.md`](../DESKTOP.md).
- Zoom smoothness research (2026-11-30): four external reports checked against the code; options A–F, web applicability and the suggested order are in [`docs/research/native-zoom-options.md`](../research/native-zoom-options.md). Owner rejected soft-while-moving options. Next: owner picks the spike combination (recommended A + B + C) and whether to start C + D + E for the web.

### Task 47 phases 2–4 — 2026-12-24

- Assignment (user): continue the native desktop app, PR #27. `main` merged in first (five conflicts); the failing Rust tests are the same 45 as on `main` (missing Chromium worker runtime, plus known ones).
- Result: `crates/desktop` (`fagent-desktop`): local and external data sources behind one trait, connection service, tabs, Vello board with Task 52 level of detail, inspector, settings, locked-root flow, session, single instance, tray. `fagent_server::embed::LocalViewer` over typed events; SSE output unchanged. How to run, checks and results: [`docs/DESKTOP.md`](../DESKTOP.md).
- Found and fixed: a stopped listener left its MCP sessions running, and each held the `AppState` and the SQLite lock until its idle timeout; `ServerHandle::stop` now closes them.
- Verified: desktop tests, the PostgreSQL tests on a temporary PostgreSQL cluster, clippy `-D warnings`, web unit tests, `test:engine`, `test:engine-board`, a scripted run of the real window on macOS.
- Shell rebuilt to the owner's design (same day; five parallel agents, one branch each, merged): cards sized by the window with scrolling inside, layers one level at a time, camera moves, library with covers, settings page, exports, launch at login. Owner's decisions: no All pages view for now, square selection outline on the node's edge, light theme only.
- Owner's review of the shell (same day): frames fill rows in the authored order (packing off for now), lists no longer rubber-band past their ends (egui 0.37's default), UI text in the system font as in the web viewer (`memmap2` maps it; bundled Noto Sans elsewhere). Second round: egui lost over a third of a simulated flick and paid scroll steps out late after a rest; `scroll` now hands it every trackpad step whole. Layer names are 13 px. Third round (three parallel agents, merged): tabs scroll sideways and their presses no longer move the window (AppKit dragged it by its top 32 points), panning draws only what comes into view (`examples/pan_bench`: late frames at 100 % zoom from 42 % to none, offscreen), Shift turns a scroll at once, filled rounded icons, click to copy in Inspect.
- Codex CLI review of the whole branch (owner's request, read-only): 19 findings, each checked against the code before fixing. The worst: a database password with a raw `#` could reach `desktop.json`, a failed Apply could still switch and close the tabs, and quitting waited 3 s for a lock the app itself held.
- Open: owner's choice of zoom options A–C, phase 5 measurements, manual checks (tray clicks, Cmd+Q, Telex, keychain, file dialogs, a real login); Linux/Windows not built. Stop point: pushed to PR #27 after the review fixes; not measured in a visible window.

### Task 60 phases 1–3 and a second round — 2026-12-25

- Assignment (user): merge `main` into `feat/native-desktop`, build Task 60 there, then let a team of agents and Codex look for further savings without losing quality, build them and have Codex review the result.
- Result: "Results" in [Task 60](../../tasks/60-mcp-session-tokens.md). A replayed session of three screens and their HTML reads half as many tokens as before; its budgets went down, none was raised.
- Decisions: OCD is the compact read format because agents write it anyway; generated IDs stay unpredictable; a dry run is no step of the published loop.
- Codex review, two rounds: 32 findings, 31 of them real and fixed. Worth knowing: past revisions are copies of the whole project, so everything that rebuilds them takes turns; a very long `@set` path overflowed the stack before this work already. Not changed: `tools/list` leaves out the pattern of IDs that are only copied from a result, and the error of the call names it.
- Verified: the server, storage, scene and node-memory tests fail only where the base does (no Chromium worker here). The preview reached the model in Codex CLI; Claude Code was not tried.
- Open: phase 4 needs the user's scope approval; the benchmark with 3–5 real runs.

### Task 47 zooming and rendering — 2026-12-25

- Assignment (user): find out why the desktop board lags, study how to zoom and render better, fork `vello_gpu` if it helps. The renderer stays: a trial of Vello's compute renderer was stopped by the user before anything was built.
- Cause: a zoom step draws the whole 4K view again, on the UI thread. Small text was about 80 % of the CPU work and layers of clips and shadows most of the GPU work.
- Result ([`docs/DESKTOP.md`](../DESKTOP.md) "How it is built"): a fork of `vello_gpu` 0.4.0 in `vendor/` generates strips on several threads; the board leaves out layers where no pixel can differ by more than 8 of 255, and draws opaque parts front to back with a depth texture. Exports and the web viewer draw as before.
- Measured offscreen, 4K, 60 Hz pacing, before and now in turns: frames over 16.7 ms while pinching went from 8–13 % to 0–2 %.
- Codex review, two rounds: 24 findings, all real; 23 fixed, one written down as a limit. The two parts slowed each other down at fit until clips belonged to paths. A generator of random designs, kept as a test, found further errors in the first fixes. Planning which layers to leave out was cubic and could freeze the UI; it has a budget now.
- Open: a visible window was not measured (the screen was locked); zoom options A and C; Vulkan and DX12; nothing packages the app with its licenses yet.

### Task 47 delay behind the pointer — 2026-12-28

- Assignment (user): recordings show the board following the pointer later than in the web viewer, and stuttering; find out why and fix it. No more Codex reviews (user).
- Cause: not the renderer. The window was drawn at once for every event, so frames with old input queued in the surface.
- Result: drawn on the screen's clock (`crates/desktop/src/pace.rs`); 66 to 34 ms from event to screen, no still frames after a rest ([`docs/DESKTOP.md`](../DESKTOP.md) "When a frame is drawn").
- Open: the user's own check with mouse and trackpad; 120 Hz; Windows and Linux still draw at once.

### Task 47 inspector in plain words — 2026-12-28

- Assignment (user): smaller text everywhere, another hand icon, overrides that people can read or none, and a link from an instance to its component.
- Result: [`docs/DESKTOP.md`](../DESKTOP.md) "Window, tabs and tray"; the hand is Font Awesome Free 5 (CC BY 4.0), which whoever packages the app has to name.

### Task 47 copy link without a server — 2026-12-28

- Assignment (user): Copy link does nothing; also research read-only Dev Mode features for the Select tool and installing the MCP server into Claude Code and Codex.
- Cause: the button was disabled while the app's own MCP server was off, with the reason only in its tooltip, and Cmd/Ctrl + C was never handled.
- Result: both always copy; with MCP off the link carries the port the app would use. Checked by the inspector's tests, not yet by the user.
- Open: in local mode the link names the node but opens no page.
- Research packaged as [Task 62](../../tasks/62-desktop-dev-mode.md) with the user's changes; phase 4 (comparing versions) waits for three answers.

### Task 47 review before the merge — 2026-12-28

- Assignment (user): review the desktop PR with the code-review skill, fix what is wrong; another icon for the menu bar.
- Result: 20 findings, all real, 18 fixed. The heaviest: every `docker build` failed because the desktop spike is a workspace member that the image did not copy. The menu bar shows the FAgent mark in a frame instead of a ring.
- Open: closing the window in macOS full screen may leave a black Space (to be tried by hand); whether the public viewer should tell visitors the server's exact version (user).

### Task 61 plan, vector node — 2026-12-28

- Assignment (user): a careful plan for the node kind `vector` (phase 4 of Task 60). Plan only; no code is approved.
- Result: [Task 61](../../tasks/61-vector-node.md), five phases and a separate PR for the default PNG backend. The numbers come from a throwaway prototype that was not committed.
- Changed against what the user was told: the vector itself is the component, without a frame around it, so an instance recolors it directly and costs one node.
- Found on the way: a `vello` image would fail the Kubernetes probes, which run `node`; Vello draws small curves, letters included, with a tolerance of 0.25 px, which finer curves would fix at the price of changed exports.
- The user approved all three decisions on 2026-12-28. The closed entry of 2026-12-24 about token use was removed; its findings are in Task 60.
- Phase 1 done on 2026-12-28. Vello flattens curves coarsely, so icons missed the planned limit against Chromium. Chosen during the work, approved by the user on 2026-12-28: vectors reach Vello as fine lines (text stays as it is) and AC 4 measures against exact coverage.
- AC 10 is at its limit on the web at 100 % zoom (median 1.50, single runs up to 1.52, limit 1.5); accepted by the user.
- Open: `summary_matches_the_json_scene_the_canvas2d_path_receives` in `fagent-engine-wasm` fails, on the desktop branch without vectors too.
- Phase 2 done on 2026-12-28: agents create and read vectors over MCP (OCD and JSON), AC 1–7 met. Not measured: AC 8, the speed of the desktop with 1,980 icons in view (command in the task). A server from before this branch cannot open a project that holds a vector.
- Decided by the user on 2026-12-28, before phase 3: phase 1 stands as built; the SVG files of phase 4 and the symbol of phase 5 come from Google's icons (Material Symbols); this `vector` is the only one, and goes in before the visual effects work (Task 63); one branch, pushed after each reviewed phase, and one draft PR after phase 5.
- Phase 3 done on 2026-12-28: a vector with `component` is its own component (`icon` in OCD), and an instance of it is one vector that its own keys recolor. AC 1–6 met. The differential tests found no difference between the two engines; a test of all read forms found path data in the resolved props of an instance inside a component definition, which is gone. 16 B are left in the discovery workflow, so the texts of phase 4 need a cut.
- Not changed, true before vectors: a component frame with `fill` inside a hugging group commits, and then the frame around it fails to render (`LAYOUT_INVALID`). An icon there is refused at commit.
- Phase 4 done on 2026-12-28: `svg` on a new vector or icon takes markup or an inbox file and is converted before storage; the batch result lists which key recolors each icon. AC 2–6 met. AC 1: 63 of 71 files are within the limits against the original in Chromium; the rest are explained in `spikes/vector-parity/README.md`.
- Found on the way: kurbo leaves a hole in the stroke of a dot that is smaller than its width (fixed in `crates/vector`); one batch of legal markup could take 9.5 s (now under 1 s); a legal path of 16 KiB could take 574 ms to outline, not the 4 ms of the plan (now 14 ms, see below).
- Corrected before the pull request: a solid icon that nobody gave a color stores `#182230`, so an instance with the wrong key does not vanish. Strokes have a counted budget per path and scene, beyond which they follow lines: 1 MiB of the slowest paths takes under 0.6 s instead of 37 s.
- Taken back: kurbo does not stroke mirror-symmetric curves wrongly, as reported before. Only its `winding`, which the measurement used, is wrong for them; outlines and pictures are right and stay (Task 61, "What a stroke costs").
- AC 8 of phase 2 met: pinching a board with 1,980 icons per sheet takes 10 to 13 ms a frame at p95, at most 1.0 ms more than with glyphs.
- Decided by the user on 2026-12-28, after phase 5: the three two-tone icons over the limit of AC 1 are accepted as they are; a `clip-path` that cuts nothing, elements of other namespaces and a plain `<!DOCTYPE svg …>` are accepted in SVG files; `vello` becomes the default PNG backend in a PR of its own (Task 34).
- Phase 5 done on 2026-12-28: the desktop's inspector has a section for vectors, with a row for each entry of a path, and the layers have a symbol for them (Google's `shapes`, drawn from its outline). All AC met by tests and pictures without a window; not tried in a real window.
- Changed for every kind of node: what several instances change on one node is merged in the inspector as on the board, states included.
- Files of drawing programs are read since 2026-12-28: a clip that cuts nothing, notes in other namespaces and a plain `<!DOCTYPE svg …>`. A vector is not cut at its view box, so what counts is the ink inside, not the size of the clip. Found on the way: a `<style>` inside `metadata` or a hidden group passed without a word; it is refused now. Still refused: Figma's `mask`, Illustrator's `<style>` classes, unused gradients of Inkscape. No real export has been tried.
- Reviewed as a whole on 2026-12-28 by five reviewers (user's request), 28 findings fixed, none severe; the list is in Task 61, "Review of the whole change". Tests in a worktree need `PLAYWRIGHT_BROWSERS_PATH` of the main checkout; most of the failures "known on this machine" were only that.

### Task 34 phase 4 step 1, `vello` by default — 2026-12-28

- Assignment (user, through the session of Task 61): `vello` as the default PNG backend of Docker, Compose and dev builds, as a pull request of its own on top of `feat/vector-node`. Compare first; do not remove `chromium`.
- Result: every build entry point defaults to `vello` (`web/tests/deploy-config.test.mjs` keeps them the same); `FAGENT_RENDER_BACKEND=chromium` goes back. The Kubernetes probes run `bash` instead of `node`. `npm run test:e2e` and the welcome-stacks sample compare with the worker's own PNGs and now ask for `chromium` themselves. `Config::new` still means `chromium`, which the tests of the worker use.
- Found on the way: a `vello` start hashes the server's own binary, 4.6 s in a debug build, so `npm run dev` would have started slowly and tests with a 10 s limit failed under load. `Cargo.toml` optimizes `sha2` in debug builds: 0.3 s, as before.
- Comparison ([PURE-RUST-EXPORT.md](../PURE-RUST-EXPORT.md#phase-4-step-1--vello-by-default-2026-12-28)): single features as on 2026-11-17. Whole frames are 8.34 % off, more than the 6.6 % known for text: 3.37 % is text, 4.83 % one striped test image scaled down. A real screenshot is at most 0.04 % off down to half its size, 1.8 % at a third.
- Review by a subagent (code-review skill, asked for by the user): nothing wrong with the switch, five findings around it, all fixed. The heaviest: `scripts/native/prepare-runtime.sh` copies the worker out of a Docker image, which a `vello` image does not have; it now refuses such an image and builds and marks its release as `chromium`. Checked with stand-ins for `docker` and `cargo` only.
- Not verified, no Docker or Kubernetes on the machine: `docker build` with either value, `docker/smoke.mjs` against the images, the probes in a cluster.
- Delivered on the user's word as the branch `feat/vello-default`, a draft pull request into `feat/vector-node`. Open: the checks with Docker and Kubernetes; their commands are in the pull request.
