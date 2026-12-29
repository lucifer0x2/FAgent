# Task 63 — Load without the full validation, and survive a broken project

**Status:** Phases 1 and 2 done on 2026-12-29, on `feat/load-without-validation` (results below each),
and corrected after a code review ("After the review").
Phase 3 waits for two decisions of the user.
**Depends on:** the native app ([Task 47](47-native-desktop-app.md), PR #27) with one shared copy of a project (`Storage::latest_view`, `Model::load_view`).
**Order:** 1 → 2 → 3, one commit series each. Phase 1 is independent and brings the memory and the time. Phase 3 has to be done before the node kind `vector` ([Task 61](61-vector-node.md) on its own branch) is released.
**Owned scope:** `crates/node-memory/src/{engine,state}`, `crates/storage/src/{memory,backend,migration,postgres}`, `crates/scene-input/src/scoped`, `crates/engine-wasm/src/model`, `crates/desktop`, the flags of `fagent-server`. Not owned: `renderer/`, `worker/`, `vendor/`, the rules of validation themselves.
**Workspace:** a branch from `feat/native-desktop` (or from `main` once PR #27 is merged), in `<project_dir>/.claude/worktrees/<name>`.
**Authority:** code, tests and docs on that branch; temporary data roots and databases only. No new dependency. Push when the user asks.

## Goal

A large project opens in milliseconds and without a memory peak. A broken or very old project shows
what is wrong with it and never takes the app down.

## Decided by the user (2026-12-28)

- The full validation at load goes; a switch in Settings turns it on, off by default.
- Before that, the app must survive a broken project.
- A project carries the version it was written with. Opening an old one warns, and a migration runs
  when the data needs it.
- No signature or hash of the data: it was looked into and dropped for this.

## What was found

**The validation at load protects nothing today.** `NodeMemory::load` calls `ProjectState::admit`,
which expands and validates the whole project. The result is counted and logged; invalid data is
served all the same. What keeps a broken frame from drawing is `ScopedSnapshot::resolve_frame`, and
what keeps a bad batch out are the delta rules. Neither reads the result.

| Synthetic project, 44k nodes, 21k instances | With | Without |
| --- | --- | --- |
| Load into node memory | 1,245 ms | 22 ms |
| Peak memory of that load | 586–679 MB | 184 MB |
| First write after it | 0.3 ms | 4.9 ms |

On a real project of the same size it took 6.2 s and 1.45 GB more. The app with one tab rests at about
360 MB and peaks at about 805 MB while it opens; the peak is this.

The first write is slower because the sizes of the components (`ProjectState::facts`) are computed in
`admit`. `facts()` already computes them on first use.

**What breaks today.** 4,978 randomly damaged projects went through `Document`, `Tab`, the engine and
the CPU painter without one panic. The inspector and GPU drawing were not part of it. Two weak spots:

- Frames nested 5,000 deep block the UI thread for 3 s, 20,000 deep for more than 30 s.
  `resolve_frame` checks the depth above the frame, not below it. A batch cannot write more than 128
  levels, so this comes from damaged data only.
- Components inside components: a frame may expand to 1,000,000 nodes, although a frame with more
  than 2,048 render nodes is refused afterwards. One such frame took 3.6 s and 1.8 GB. A batch *can*
  write this.

A panic in code of one tab ends the app: only GPU loss is caught (`render/gpu.rs`). The session is
saved on Quit only, so a project that crashes the app is opened again at every start.

## Phase 1 — No full validation at load, and a switch (S)

- `MemoryConfig` gets `validate_on_load: bool`, `false` by default, kept as an `AtomicBool` in
  `NodeMemory` so that it changes while the app runs. `Storage::set_validate_on_load`.
- Off: `load` indexes the project and returns. The caller starts `facts()` on a blocking thread, so
  that the first write finds them; a write that comes earlier computes them itself, once.
- On: the validation runs on a blocking thread over the published `ReadView`. Today it holds the read
  lock of the project, and a write waits for all of it. It is dropped when the project moves on or is
  closed. The counters and the log line stay.
- Settings, card "Startup and session": "Check a project when it opens", with the line "Finds damaged
  data. Needs much more memory while it runs." Local mode only, as the app loads nothing in External
  mode. It applies at once, without a restart and without closing tabs. An old `desktop.json` reads as
  off.
- What it finds goes to the tab as a notice with the code and a link to the node. The message of a
  storage error may hold the user's text: it is shown, never logged.
- `fagent-server`: `--validate-on-load on|off`, `FAGENT_VALIDATE_ON_LOAD`, off by default.

**AC**
1. With the switch off, a load runs no `Candidate::validate` (counter `admissions` stays 0), and a
   batch after it accepts and refuses exactly what it does today: the differential tests of node
   memory run with and without.
2. A write that arrives while `facts()` runs in the background waits for that one computation, not for
   a second one.
3. With the switch on, a write during the check is not delayed by it (a test with a slow validation).
4. The switch changes a running app and is saved; External mode does not show it.
5. Recorded on a synthetic project of 44k nodes: time to the first drawn frame, peak and resting
   memory of the app, switch on and off.

**Results (2026-12-29).** All five met.

| Opening a project in the app's window | First frame | Page drawn | Highest memory | At rest |
| --- | --- | --- | --- | --- |
| 124,611 placed nodes, 1 theme: before | 851–870 ms | 1,063–1,082 ms | 693–696 MB | 410 MB |
| — now, switch off | 301–320 ms | 512–527 ms | 331 MB | 225–230 MB |
| — now, switch on | 299–340 ms | 515–557 ms | 676 MB | 358 MB |
| 425,211 placed nodes, 4 themes: before | 5,384–5,509 ms | 6,031–6,157 ms | 1,236–1,238 MB | 674–743 MB |
| — now, switch off | 297–314 ms | 944–961 ms | 360–369 MB | 268–337 MB |
| — now, switch on | 298–312 ms | 946–982 ms | 1,235–1,274 MB | 619–628 MB |

Both projects have about 45,000 stored nodes and 20,000 instances on ten pages. Release build, macOS,
Apple M5, load average 4 to 6, 2 to 5 runs each; "at rest" is 12 s after the start:
`cargo run --release -p fagent-desktop --example open_check -- 3 19 4`. After the check the system does
not get all its memory back at once.

- AC 1: `tests/admission.rs` and the `begin` runs of `tests/differential.rs` (node memory) go through the
  same batches with and without the validation. AC 2: `state/validation.rs`. AC 3:
  `engine/admission_tests.rs`, with a validation that ends only after the write. AC 4: `tests/core.rs`
  and the settings page's own tests (desktop); `tests/validate_on_load.rs` (storage).
- Turning the switch on also checks the projects that are in memory: opening a tab again loads nothing.
- One check runs at a time, because each needs several times the memory of its project.
- A project that node memory refuses to load has nothing to check. Its refusal is the finding
  (`Memory::refused`), once per try that is remembered as failed, by a read or a batch.
- A check that ends because an agent wrote is not started again before the next load.
- `Candidate::validate_while` was added so that a check can stop; the rules are as they were.
- The settings page does not fit a window of 1440 × 900 any more and scrolls there, as it did with
  PostgreSQL.

## Phase 2 — A broken project stays in its tab (M)

- **Limits before work.** `resolve_frame` checks the depth below the frame while it collects the
  descendants (128, as for writes) and takes a node limit of its own in place of 1,000,000.
  `frame_input` refuses a frame with more than 2,048 nodes and seems to count hidden ones too: confirm
  that with a test, then the limit is 2,048 and the ancestors; otherwise take 20,000. The web engine
  gets both through the same function.
- **One tab.** `Tab::{run, receive, font, image}` and the hit tests run in a guard
  (`catch_unwind`). After a panic the tab drops its model, shows "This project could not be shown"
  with Try again, and the others go on. A cover that panics is left out, as now.
- **Drawing.** A panic in `gpu.draw` that is no GPU loss marks the tab in front as failed and rebuilds
  the graphics through `revive`, whose limit of attempts stays. If it happens without a tab, the app
  ends as today.
- **The panels.** A panic inside `run_ui` cannot be continued in the same egui pass: the pass is
  dropped, the context is made anew and the tab in front is marked as failed.
- **Not twice.** While a project is opened, `opening.json` in the config folder names it; it is
  removed once its first frames are drawn or its error is shown. If the file is there at the next
  start, that tab is not restored and a notice offers to open it. This covers what no guard can: a
  stack overflow, no memory left, a window the user had to kill.
- **The hunt becomes a test.** A deterministic generator damages a small project (wrong types, huge
  numbers, swapped parents, duplicate IDs, unknown references) and feeds it to `Document`, `Tab`, the
  engine, the painter and the inspector: 300 seeds in the normal run, more behind an environment
  variable. A control seed that panics on purpose proves that a panic is seen.

**AC**
1. A frame 20,000 levels deep and one that expands past the limit fail in under 50 ms with a message
   that names the limit; their neighbors are drawn.
2. Every frame of the synthetic fixtures and of `paint_bench` is drawn as before (same digests).
3. A panic injected into a tab, into drawing and into a panel leaves a running app with an error in
   that tab; the other tab still pans, and Try again works once the cause is gone.
4. An app killed while it opens a project starts again without that tab and says so. A normal quit
   leaves no `opening.json`.
5. The damaged projects give no panic, also with the inspector open on random nodes.

**Results (2026-12-29).** All five met.

- AC 1: `resolve_frame` refuses the frame of 20,000 levels in 0.06 ms and the one of over two million nodes
  in 2.3 ms, in a debug build (`scoped/frame_tests.rs`); `tab/loading_tests.rs` has both beside
  frames that are drawn. `frame_input` does count hidden nodes, so the limit is 2,048 and the
  ancestors. A frame *inside* an instance has 20,000, because that instance is expanded whole.
- AC 2: 1,442 content digests and one refusal of page, nested and virtual frames (`paint_bench`,
  `pan_bench` and its sheets, three generated projects of 5,000 and 20,000 nodes) and the pixel
  hashes of `paint_bench` are the same as before.
- AC 3: `core/broken_tests.rs` drives two tabs through the shell and the GPU; `panic_check` does it
  with one tab in the real window, where egui and the GPU half are made anew.
- AC 4: `core/opening_tests.rs`, and `panic_check`, which kills the app 0.24 s after it was started.
- AC 5: `hunt_tests.rs`, 300 seeds in a normal run (about 30 s on four threads of a busy machine, the
  slowest test of the crate). 10,000 seeds in a release build and 1,200 more in a debug build, where
  an overflow panics too, found nothing.

Decided on the way:

- A project leaves the list of `opening.json` when the *whole* page was on screen, not its first frames: a frame
  further down can end the app as well. A tab behind the front leaves it once it is read, and is in
  it again when it comes to the front for the first time.
- An app that gives up because the GPU cannot be set up again leaves the file, too.
- A new revision is tried by itself in a broken tab, up to three panics within a minute; its
  selection is dropped, as the inspector may be what panicked.
- A panic in the library, on the settings page or in a tab that is broken already ends the app, as
  before.
- What a panic in egui leaves is not tried with a screen reader.

**After the review (2026-12-29).** The first version held a project back for one launch only, and the
library's cover loaded it all the same. Now:

- What is held back stays in `opening.json` with its tab and its connection, through quits, kills and
  other connections, until the user opens it. Dismissing the message drops the tab and the offer,
  and the ID stays: the session of a run that was killed, or the next cover, would load it again.
  Until it is opened, only a cover on disk is shown. A normal quit leaves the file as long as
  something is held back, unlike AC 4 says.
- Making the GPU half anew after a panic of a project does not count toward the eight tries of a lost
  GPU. The project is what is given up, after three panics within a minute, until "Try again".
- `app/revival.rs` says when the GPU half may not be used; it was read off a missing surface, which a
  hidden window has as well.
- Drawing includes the tessellation of what egui paints. "Show node" is guarded, and waits for a tab
  that has nothing on its board yet.
- A server that is away, and a page that is computed behind the settings page, do not take a project
  out of `opening.json`.
- A frame inside an instance of more than 20,000 nodes is refused with a message of its own.
- Not covered: a cover that ends the app by itself, for a project that was never being opened, is
  written down nowhere.

**What phase 3 meets here.** The check after a migration can use `Candidate::validate` directly; the one
of phase 1 is given up when a batch commits, so it is no gate. A project of a newer version should
be refused where the project is read (`Storage::latest_view` and the loads of `memory/{reads,writes}.rs`),
before node memory has it: `Message::Unreadable` and `Live::Lost` both take it out of the list of
`opening.json`. The notices have a place for a button now (`ui::Offer`), as the question before a
migration needs one. A server still expands a frame in full before it refuses it
(`prepare_input_with_scale`): only the viewers have the limits of phase 2.

## Phase 3 — The version of the data (M)

What there is: SQLite has a storage version per project (6) and migrates when it opens a project, in
one transaction, without a backup. PostgreSQL has `projects.schema_version` and refuses anything but
its own number. The authored schema (4) stayed the same when notes on virtual nodes (Task 54) and
slots (Task 59) came, so an older binary meets keys it does not know and says "Invalid or unsupported
JSON data". `vector` would be the next.

- **`data_version`**: a whole number that says which format a reader needs. A table in
  `crates/storage` lists every number with what it added; version 1 is what is stored today.
- **`written_by`**: the version of the program that wrote last. Only for messages. Every crate says
  0.1.0 today, so a release has to raise it from now on.
- Both are columns of `project_meta` (storage version 7) and `projects`, set in the transaction of the
  commit, and part of a bundle's manifest. A project without them reads as version 1.
- **Same version:** opens without a word, whatever `written_by` says.
- **Older:** the steps between run in one transaction, then the full validation once, whatever the
  switch of phase 1 says; if that fails, everything is rolled back. The app asks first and names what
  happens. Before it, SQLite copies the project's database beside it; for PostgreSQL the message says
  that the database is shared and how to back it up. A step that rewrites rows clears the
  before-images (see the note in `migration.rs`).
- **Newer:** is not opened. The message names the needed `data_version`, what it is for and
  `written_by`. In External mode the app compares the number in the snapshot before it parses the
  nodes (`Message::Unreadable` exists).

**AC**
1. A project written by the storage before this task opens as version 1 without a question, on SQLite
   and PostgreSQL.
2. A made-up version 2 with a step: the app asks, copies, migrates, validates and opens; a step that
   fails, and a validation that fails, leave the old data byte for byte.
3. A project of a higher version is refused by the app, the server, MCP and bundle import with the same
   code and message, and nothing is written to it.
4. Two programs on one PostgreSQL: after one migrated, the other refuses with that message instead of
   writing old rows.
5. A new node kind or stored key without a new entry in the version table fails a test.

## Decisions for the user (phase 3)

1. **When does a project get a new number?** Recommended: with the first write that needs it. A
   project without icons then still opens in an app that knows none. The other way, at the first open
   by a newer app, is simpler and locks older apps out of everything.
2. **Migrate on open or on demand?** Recommended: ask in the app; `fagent-server` refuses until it is
   started with `--migrate`, so that a server update never changes data on its own. SQLite's own
   storage steps, which only add tables and columns, stay automatic.

## Risks

- Without the validation a defect in a frame that nobody opens is not noticed. The switch, a migration
  and `validate` of a bundle still find it.
- A guard hides a bug from the user's eyes: every caught panic is logged with its place and shown in
  the tab.
- `catch_unwind` needs unwinding; a release profile with `panic = "abort"` would turn it off. A test
  checks the profile.

## Verify

```bash
cargo test -p fagent-node-memory -p fagent-storage -p fagent-scene-input -p fagent-engine-wasm
cargo test -p fagent-desktop
scripts/task19-check.sh                                # PostgreSQL, in Docker
npm --prefix web test && npm --prefix web run typecheck   # the web engine shares resolve_frame
```

By hand: open a large project twice, with the switch on and off, and look at the memory of the app;
kill the app while it opens one, and start it again.
