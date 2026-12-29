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

### Task 45 (agent feedback, phase 3) — 2026-11-30

- Assignment: implement [Task 45](../../tasks/45-feedback-phase3-semantic-changes.md), all four items. Decisions: the task's recommended option for each item, applied while the user was away; open to revision. FB-18 hidden takes no space; FB-36/47 (a) authored-clip info and (b) ink tolerance max(1.5 px, 0.1 em); FB-44 shadow in states; FB-34 option (a), document plus `TEXT_SPACE_COLLAPSED`.
- Paused once by the user (token budget); wip was kept on `draft/*` branches, which were deleted when the real branches were pushed. Rebased onto `main` after PR #12 (Task 44) merged.
- Process: a plan, implementation and two code-review rounds per item by subagents; one PR per item against `main`, plus CodeRabbit.
- Result: per-item table and open points in the task's "Result". No scene or renderer version bump (additive optional fields).
- Verified: per-crate tests, clippy `-D warnings`, fmt, web `npm test`/typecheck, `test:renderer` and the public-content check pass. Failures that also fail on `main`: storage `instances_override_readonly_inuse_and_atomic_errors`, `multi_viewport`, `native_layout_parity` (missing font fixture), and Chromium tests without a built renderer.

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

### Task 52 clip elision at every scale (user decision) — 2026-11-30

- Assignment (orchestrator): the user approved installing the pinned Chromium 156 and decided clip elision runs at every scale while LOD is on; collapse keeps its scale < 0.5 gate; export, `vello_cpu` PNG and the parity worker (`set_lod(0)`) stay exact.
- Result: `View::options()` in `crates/engine-wasm/src/draw.rs` elides clips whenever `set_lod(n)` has n > 0; the bench flag `--elide-clips-always` sets `View::elide_clips_always`. Property tests: LOD off equals the plain encoder at every scale; LOD on at scale ≥ 0.5 collapses nothing and differs only by clip elision. Decision and numbers in the task's A5 and Result.
- Verified: `parity.mjs --gpu` PNG digests all equal on `main` (`96367eb`), branch HEAD and after the change (details in the task's Result). LOD-off `paint_bench --frames 400` hashes equal the baseline; with LOD on, `dpr2_frame1` now differs from `main` by clip elision.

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

### Task 47 one copy of a project — 2026-12-28

- Assignment (user): less memory before the desktop PR is merged; the panels, the engine and node memory share one copy.
- Result: `ReadView` goes from node memory to `Document` and `Model` (`LocalViewer::view`, `Storage::latest_view`, `Model::load_view`); JSON stays for external servers, parsed once. Node memory keeps a project while its view is held. The loader drops resolved nodes after a frame is computed.
- Measured on a synthetic project of 44k nodes with one tab (32 frames), three runs in turn: 355–364 MB at rest instead of 601–697 MB; about 160 MB of it is the app with a small project. The peak while opening stays at about 805 MB: that is the full validation at load, which is a decision of its own.
- Checks: tests of the changed crates, PostgreSQL tests on a temporary cluster, clippy, fmt. Failing before this change too: `summary_matches_the_json_scene_the_canvas2d_path_receives`, `instances_override_readonly_inuse_and_atomic_errors`, and with PostgreSQL 16+ from Homebrew `invalidated_cached_statements_fail_once_then_reprepare_without_retrying_writes`. Not run: `warm_memory_cannot_mask_a_paused_postgres_authority`, which needs the Docker container of `scripts/task19-check.sh`.

### Task 63 plan, load without the full validation — 2026-12-28

- Assignment (user): a task for dropping the full validation at load, with a switch in Settings (off by default), after the app is safe against broken projects; a project carries the version it was written with.
- Result: [Task 63](../../tasks/63-load-without-full-validation.md), three phases. Plan only; two decisions of phase 3 wait for the user. A signature of the data was looked into and dropped by the user.

### Task 64 plan, overlay frames — 2026-12-28

- Assignment (user): find out how a popover or modal can be designed without a copy of the screen behind it, and how many tokens that saves.
- Result: [Task 64](../../tasks/64-overlay-frames.md), four phases; phase 1 also shortens all MCP texts for Claude Opus 5.6 (user). The frame holds what is new and names the frame behind it (`over`); viewers draw that one under it. On the real case the copies cost about 4 % of the designing session, but a modal is 69 KB to read as a copy and 4 KB as its own frame.
- Open: drawing times are not measured (the user's machine was busy; the benchmark is written, never run); five decisions of the user.

### Task 47 memory in use, shown and unloaded — 2026-12-28

- Assignment (user): the 60 minutes without use also count from the last closed tab; the top bar shows the memory of the loaded projects instead of the graphics backend; its list unloads a project, and asks first when tabs are open. Designed on FAgent, then written.
- Result: [`docs/DESKTOP.md`](../DESKTOP.md) (window), node memory swept every minute by every server and the app, `Storage::resident_memory` and `unload_project`. An unload waits for the reads of its project. The Tab key no longer gets stuck in the tab strip.
- Measured on 44k synthetic nodes: the item shows 88.6 MB, 85.4 MB are in use. macOS keeps freed pages with the process, so Activity Monitor does not go down after an unload; the README says so, and `MallocLargeCache=0` stays off (user).
- Also: README with pictures of the desktop app exported from its design; `.githooks/commit-msg` drops attribution lines of coding assistants (user).
- Checks: tests of node memory, storage, server and desktop, clippy, fmt, public content, release build. Failing before this work too: `instances_override_readonly_inuse_and_atomic_errors`, `actual_samples_compare_complete_scope_and_paginate_complete_bounds`, `complete_scene_geometry_is_exact_between_real_chromium_and_node_free_native`.
- Tried in a real window with three synthetic projects: the list and its total, unloading with and without a tab, the question (Cmd + W and Cmd + comma do nothing while it asks and work again after it), closing the window while it asks, bringing it back with a second launch, a covered window that draws at once when it comes forward.
- Open: the window cannot be moved by its title bar while the question is open, as nothing below it reacts (user to say whether it should).

### Task 47 review of the memory work — 2026-12-28

- Assignment (user): two agents review what was not reviewed yet, one part each, fix it, review again when there were findings, then push.
- Result: two rounds with the code-review skill; 11 findings in the first and 5 in the second, all fixed with tests where one was possible. The heaviest: a cover, a double click or a held key could load or unload a project the user did not mean; the commit hook dropped people who only look like a tool. No wrong read, lost write or deadlock in node memory, also with the ids compacted at every write.
- Open: a list that fails right after an unload keeps the card's old cover until the next commit or opening; a click beside the open list on the settings page also acts on what is below it; with the library's sort menu open a click on a card opens the project (older).

### Task 47 final review of the whole branch — 2026-12-28

- Assignment (user): 15 agents review the branch with the code-review skill, each a part of its own (app 8, server and tests 4, shared crates 3); fix by the same three areas; one commit for everything after "read the URL import line in the overscan test too", then merge.
- Result: 117 findings, none heavy, 41 medium, 76 light; none in our changes to the vendored `vello_gpu`. Fixed with a test where one was possible.
- Behavior that changed: `text=` or `name=` without a value in an OCD source is an error; external sources are limited to 256 MiB for a snapshot, 64 MiB for a font or an export, 24 MiB for an image; a new launch waits up to 20 s for the old one to quit. An app from before this change does not answer a new one: quit it first.
- Checks: every test of the workspace (1,960 passed), PostgreSQL tests on a temporary PostgreSQL 17 container, clippy, fmt, public content, commit hook, release build. Failing before the branch's last part too: `instances_override_readonly_inuse_and_atomic_errors`, `actual_samples_compare_complete_scope_and_paginate_complete_bounds`, `complete_scene_geometry_is_exact_between_real_chromium_and_node_free_native`, `summary_matches_the_json_scene_the_canvas2d_path_receives`. `render_and_export_budget_errors_state_the_numbers` times out next to other test groups and passes alone.
- Open: none of the fixes of this review was tried in a real window yet (the screen was locked). For the user to decide: whether the inspector shows authored or applied values under a breakpoint, whether an instance shows the look of its component, whether images of pages that were left stay on the GPU, whether "saved to" notices go away, search without accents, removing a stored password.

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
- Decided by the user on 2026-12-28, before phase 3: phase 1 stands as built; the SVG files of phase 4 and the symbol of phase 5 come from Google's icons (Material Symbols); this `vector` is the only one, and goes in before the visual effects work (branch `feat/effects`); one branch, pushed after each reviewed phase, and one draft PR after phase 5.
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
- Moved onto the finished desktop branch on 2026-12-29. The inspector merges the changes of nested instances with the code of expansion, in its order; what a clip cuts from an icon also counts the opacity of the nodes around it; the random tests of both sides run together too. Fixed on the way: `compact` and `ocd` reads kept no token that declares the theme of a component inside a themed frame.
- Reviewed again after the move (user's request): no behavior and no test of the desktop branch was lost. Fixed: warnings about a wrong `viewBox` could push a missing glyph off the 20 diagnostics of a scene, so they come last now; two pictures under `docs/text-properties-evidence/` that a test run had rewritten are back as they were.
- Found, not changed, on `main` too: `navigation.out` of `get_design_context` with `instances:"expand"` lists links in slot content in another order in the full read than in the scoped one.
- Open: [Task 63](../../tasks/63-load-without-full-validation.md) wants its phase 3, the version of the data, done before `vector` is released.
