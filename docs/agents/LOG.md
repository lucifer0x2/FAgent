# FAgent coordination log

Append-only. Rules for entries:

- Write here only while actually doing a task (user rule, 2026-12-29): its assignment, results, blockers and stop point. Questions, lookups, small edits and housekeeping get no entry.
- One dated heading per task: `### <task> — YYYY-MM-DD`; each entry is a few lines.
- Record only decisions, final results, blockers and links to reports. Do not copy content that already lives in `docs/TASK*-REPORT.md`, `tasks/`, test output or git history; no intermediate numbers.
- Never write secrets or the user's private data paths.
- When this file exceeds ~300 lines, delete closed entries; record any technology or approach that was dropped in `docs/REJECTED-APPROACHES.md` first.

### Open points left by closed entries — 2026-12-29

- Viewer (Task 30): the `npm run test:e2e` harness is broken (`compareViewer`). Safari draws blank with WebGPU and falls back to WebGL2; the cause is unconfirmed and nothing was tried on real Safari or iOS. The gesture fixes were not tried with Mac Mouse Fix or on a real touch screen.
- Export (Task 34): waiting for the user: whether to drop the runtime `RENDER_BACKEND` override.
- Server: `navigation.out` of `get_design_context` with `instances:"expand"` lists links in slot content in another order in the full read than in the scoped one. A component frame with `fill` inside a hugging group commits, and then the frame around it fails to render (`LAYOUT_INVALID`).
- Tests that failed before the desktop and vector work too: `summary_matches_the_json_scene_the_canvas2d_path_receives`, `instances_override_readonly_inuse_and_atomic_errors`, `actual_samples_compare_complete_scope_and_paginate_complete_bounds`, `complete_scene_geometry_is_exact_between_real_chromium_and_node_free_native`. Chromium tests in a worktree need `PLAYWRIGHT_BROWSERS_PATH` of the main checkout.

### Task 47 (native desktop app) — 2026-12-29

- Phases 0–4 are merged (PR #27). How it is built, measurements and what is missing: [`docs/DESKTOP.md`](../DESKTOP.md), section "Not done yet" for the open work.
- Decided by the user: no more Codex reviews; `MallocLargeCache=0` stays off, so Activity Monitor does not go down after a project is unloaded.
- Not tried in a real window: the fixes of the final review; the delay behind the pointer with the user's mouse and trackpad; closing the window in macOS full screen, which may leave a black Space.
- Known and left: a list that fails right after an unload keeps the card's old cover until the next commit or opening; a click beside the open list on the settings page also acts on what is below it; with the library's sort menu open a click on a card opens the project; in local mode a copied link names the node but opens no page.
- Waiting for the user: whether the inspector shows authored or applied values under a breakpoint; whether an instance shows the look of its component; whether images of pages that were left stay on the GPU; whether "saved to" notices go away; search without accents; removing a stored password; moving the window while the unload question is open; whether the public viewer tells visitors the server's exact version.

### Task 61 (vector node) — 2026-12-29

- Phases 1–5 are merged (PR #32). Decisions, results and what SVG files may hold: [Task 61](../../tasks/61-vector-node.md).
- Open: not tried in a real window, nor with a real export of a drawing program. [Task 63](../../tasks/63-load-without-full-validation.md) wants its phase 3, the version of the data, done before `vector` is released.

### Scroll that moved the next card — 2026-12-29

- A scroll belongs to the surface it began on; what is still owed of it is dropped once the pointer is elsewhere (`scroll::Latch`, [`docs/DESKTOP.md`](../DESKTOP.md)). The surface left behind stops at once instead of running out as in macOS: egui only scrolls what is under the pointer.
- The user tried it in the real app and accepted it.

### App icon — 2026-12-29

- The user chose the mark: two hands that frame a view with two eyes. It replaces the `#` in the Dock, the tab bar and the menu bar or tray, with a drawing for each: [`assets/app-icon`](../../crates/desktop/assets/app-icon/README.md).
- Open: the user has not confirmed it in the real Dock, app switcher and menu bar; a dark Dock may want a light edge. The favicon of the web viewer is still the `#`.

### Task 34 phase 4 step 1 (`vello` by default) — 2026-12-28

- Decided by the user: `vello` is the default PNG backend of Docker, Compose and dev builds; `chromium` stays as `FAGENT_RENDER_BACKEND=chromium`. The Kubernetes probes run `bash`, because a `vello` image has no Node.
- Whole frames of the two backends differ in 8.34 % of the pixels, nearly all of it text and images scaled down a lot: [the comparison](../PURE-RUST-EXPORT.md#phase-4-step-1--vello-by-default-2026-12-28).
- Open, not run yet: `docker build` with either value, `docker/smoke.mjs` against the images, the probes in a cluster. `scripts/native/prepare-runtime.sh`, which now refuses a `vello` image, was tried with stand-ins for `docker` and `cargo` only.

### Task 65 (visual effects) — 2026-12-29

- Assignment (user): build the effects of `docs/research/figma-effects-list.md`; on the same day, split them into pull requests that do not need each other.
- 28 of the 32 rows are built: paints, strokes and shadows, blend modes, blurs, glass, masks, made textures, image adjustments, smoothed corners, dashes, tapers, joined shapes, turns and copies, the setting of text and text along a path. What each package built, measured and left out: [Task 65](../../tasks/65-figma-effects.md), part 9.
- Decided: a blur is a picture made once on the CPU; the scene has fields of its own for what Canvas2D would draw wrong; `capabilities` lists each key once (`capabilityVersion` 3), so no byte cap moved.
- Open: rows 22, 25, 26 and 28 wait for the user, with the advice to drop them. The desktop window was only looked at from afar, nothing was tried in Safari or in Firefox, and PostgreSQL and containers were not run; `npm --prefix web run test:preview` fails at its last step, also on `main`. The desktop app makes pictures of effects on its UI thread: a large one holds up a frame for 20 to 50 ms, once.

### Task 47 developing `vello_gpu` further — 2026-12-28

- Assignment (user): research whether developing the fork further is worth it, then build the first three findings.
- Research, in a local document that is not published: at 60 Hz nothing is needed. At 120 Hz on an M3 Pro 1 to 24 % of the frames of a pinch came one beat late, about half as many with boxes as rectangles. Glyphs on the GPU were left out: the largest upkeep, and a gain at small zooms only.
- Result: boxes and computed blurs without strips, upstream's fix for glyphs that could vanish, in a vendored `vello_common`, a depth texture without memory ([`docs/DESKTOP.md`](../DESKTOP.md), [`vendor/README.md`](../../vendor/README.md)).
- Open: the memoryless depth was drawn on an M3 Pro only; 120 Hz on an idle M5.

### Task 65 (fewer calls per design session, exact text at 2x) — 2026-12-29

- Parts A (guides), B (up to 200 generated IDs in a batch result) and D (baselines of PNGs above scale 1 where Chrome has them) are on `feat/agent-efficiency`; part C (`export_nodes` leaves its files on disk) is on `feat/export-files`, on top of it. Decisions: [Task 65](../../tasks/65-benchmark-followups.md) and the revised section of [Task 60](../../tasks/60-mcp-session-tokens.md).
- D follows a real screen of that scale and `--force-device-scale-factor`. A screenshot with an emulated `deviceScaleFactor` is laid out for 1x and now differs by up to a pixel. The viewers keep the baselines of scale 1, so text does not jump while zooming.
- Open: the user runs the benchmark. The whole server suite, PostgreSQL and containers were not run for this change.

### Task 63 (load without the full validation), phases 1 and 2 — 2026-12-29

- On `feat/load-without-validation`, not merged. A load validates nothing by default; a switch in the settings and `--validate-on-load` bring the check back as a report. A project that panics or hangs stays in its tab, or out of the next launch. Results, measurements and decisions: [Task 63](../../tasks/63-load-without-full-validation.md).
- Corrected after a code review of the same day: a project that ended the app is held back until the user opens it, and its panics no longer count as a lost GPU ("After the review" in the task).
- Not tried: the app on the user's projects, a screen reader after a panic in the shell. The settings page scrolls in a window of 1440 × 900 now.
- Open: phase 3 (the version of the data) waits for two decisions of the user. A server still expands an oversized frame before it refuses it.

### Plans waiting for the user — 2026-12-29

- [Task 62](../../tasks/62-desktop-dev-mode.md) (desktop Dev Mode): phases 1–3 are ready; phase 4 waits for three answers.
- [Task 64](../../tasks/64-overlay-frames.md) (overlay frames): phase 1 is done on `docs/overlay-frames`, not merged. Phases 2–4 wait for five decisions and for the drawing times, which are not measured yet.
- [Task 66](../../tasks/66-benchmark-third-run.md) (calls the third benchmark run still spent): written from the transcript of the run Task 65 waited for; nothing is built. The user chooses the parts; A2 (no `calt` with letter spacing), C (exported files) and F (icons by name) need a decision.

### Task 62 phase 1, block "Selected node" — 2026-12-29

- Built on `feat/desktop-node-measure`: the badge with the size and the two lines to the edges of the root frame. How it behaves: [`docs/DESKTOP.md`](../DESKTOP.md), "Size and place of the selected node".
- Decided while building: the numbers are the inspector's computed bounds, not the authored position; labels keep off frame names and each other; beside the zoom controls there is room for them too.
- Fixed after a review: numbers and outline of a node that is in two frames for a moment come from the same one; labels and the badge keep clear of each other at low zooms and at the ends of the board, and a thin node at the top of the zoom controls has its marks.
- Open: the user has not seen it in the real app; `pan_bench -- --window` and `delay_check` (AC 5 of the phase) were not run. The other blocks of phase 1 are not started.

### Release 0.1.1 — 2026-12-30

- Asked by the user: raise the version and release `main` with Tasks 47 and 65. Packaged from `52c50e6c` with `scripts/release/package.sh`, ad hoc signature, Apple silicon only.
- The MCP server said `0.1.0` from a literal, and so did `engineVersion` of a PNG. Both take the version of their crate now.
- Published the same day, tag `v0.1.1` on that commit. Not tried: opening the app after a download with a browser, Docker, PostgreSQL.
- Tried with temporary data: `docker/smoke.mjs` against the packaged server, also on a project that 0.1.0 made; 12 frames with every look of Task 65 through MCP, in the web viewer and in the packaged app.
- 0.1.0 lists a project with the new properties and cannot draw their frames. Open: phase 3 of Task 63, which would say so.

### Release 0.1.0 — 2026-12-29

- Asked by the user: package `main` as `FAgent.app` and as a server-only `fagent` command. `scripts/release/package.sh` makes both from one commit; how, and what is not done (Developer ID, notarizing, Intel): [`docs/RELEASING.md`](../RELEASING.md).
- Tried on Apple silicon with temporary data: `docker/smoke.mjs` against the packaged server, its viewer in a browser, the packaged app opening the same project and quitting. The test suites were not run on this commit.
- Published by decision of the user as `v0.1.0` (`1db2af33`), signed ad hoc, for Apple silicon only.
- Open: Task 63 wanted its phase 3 before `vector` is released; it is not done.

### Task 62 (desktop Dev Mode), phase 1 rest, phase 3 and step 4a — 2026-12-30

- Assignment (user): go on with the task. Three branches that do not need each other: `feat/desktop-measure`, `feat/desktop-agents`, `feat/commit-time`.
- Decided by the user: PostgreSQL saves the time of commits now; the public viewer shows history too, deleted content included; the first comparison is a frame against its own past, without instance against component. [Task 62](../../tasks/62-desktop-dev-mode.md), phase 4.
- Built and reviewed once: the board says distances, paddings and gaps, with a menu and a Dev Mode switch (`</>`, Shift + D; asked for by the user); the settings page connects Claude Code and Codex, and `get_selection` tells agents what is selected; PostgreSQL stores the time of commits. The review found 12 things, two of them important; all are fixed.
- Open: the user has not tried it. Nothing was tried with a real mouse or trackpad, nor with a session of an agent that is logged in; `pan_bench -- --window` and `delay_check` were not run (off screen there is no difference to before). `postgres_statements` fails, also before this.

### Vello crates in a repository of their own — 2026-12-31

- Asked by the user, so that a problem can be traced to one side and read there: `vendor/` is now [fagent-vello](https://github.com/lucifer0x2/fagent-vello), public, with its history. FAgent takes `vello_gpu`, `vello_common` and, new, `vello_gpu_shaders` from one commit of it (`[patch.crates-io]`). Chosen by the user over a fork of upstream's whole repository.
- The files are the same as before. Passed: the crates' own tests there, the desktop's and the painter's here. Docker was not built: the image now fetches from GitHub.

### Shadows without a filter from near — 2026-12-31

- Reported by the user with a recording: zooming stutters from about 600 % on, on a glass design. Every soft shadow went through a blur filter in every frame of a zoom, in a layer three deviations larger than the view.
- Asked for by the user: compute them right, in the fork. The blur of a box in `vello_gpu_shaders` and `vello_cpu` is now within 1.5 of 255 of the Gaussian, with a radius for each corner and for smoothed corners as well; it was up to 22 off. `direct/blur.rs` lets it stand in for the filter of every wide shadow, and of narrow ones that are faint. Exports still use the filter.
- A 4K view of `pan_bench --sheet wallet`, a new scene like the one in the recording, on an M3 Pro, ms of a whole pinch frame, median: 25.6 → 12.7 at 800 %, 40.6 → 14.8 at 1600 %, 81.7 → 13.8 at 4000 %. No frame was over 16.7 from 200 to 6400 % in that run. Later runs, with and without what the review changed, had medians of about 15 at every zoom and 3 to 28 % of the frames over 16.7, 24 at most: the time is the GPU's, and it varies from run to run.
- Found in review: a node with a narrow shadow, such as a bright hairline inside, kept the filter for its wide ones too. It is decided for each shadow now. The same scene with a hairline on every glass part, median: 25.0 → 15.5 at 800 %, 27.7 → 16.4 at 1600 %, 88.9 → 16.0 at 4000 %.
- Open: shadows of text and vectors still use the filter up to a deviation of 400 device px. Not tried on the user's other machine.

### The Dock icon after closing to the tray (desktop) — 2026-12-31

- Reported by the user: sometimes the app has no icon in the Dock after it was closed to the tray and opened again. Rare, and not easy to repeat.
- Found: the Dock keeps the old tile for about 550 ms after the app hides. A picture given in that time goes to the old tile and away with it, so a program without a bundle showed the system's "exec" icon until it was hidden again. In 20 rounds of hiding and showing that happened 12 times before and not once now; `dock_check` repeats it at ten delays.
- Built: the picture is given again when the old tile is gone; how: [`docs/DESKTOP.md`](../DESKTOP.md). It has 256 pixels instead of 1024, which takes 5 ms instead of 60 to 90.
- Open: whether this is what the user saw. The packaged app has an icon of its own in its bundle and did not lose it in any try.

### No hover under Mission Control (desktop) — 2026-12-31

- Assignment (user, with a recording): with Mission Control open the app still drew outlines and distances for what the pointer was over on the picture of its window. Built on `fix/hover-under-overview`; how it works: [`docs/DESKTOP.md`](../DESKTOP.md), "Whether the window is in front".
- `NSWindow.windowNumberAtPoint` alone does not find Mission Control: it names the window whose picture is under the pointer. The size the window server shows the window in does.
- On macOS 26.7 the system itself kept real moves from the window in every try, so the recorded case was only repeated with events made by `overview_check`. Not tried: the machine and the way of opening of the recording, Stage Manager, a second screen.
- A review found that the question to the window server, asked for every event, could take most of a frame. It is asked at most ten times a second now, and twice for a scroll or pinch. Its three smaller findings are fixed too: hover after a drag that ends under Mission Control, a lost press or swipe, and the resize cursor on Windows (not tried there).

### Liquid glass in the desktop app — 2026-12-31

- Reported by the user: a page with many liquid glass frames stutters from 25 % zoom on, on a 4K screen. The glass itself was not slow. Zooming drew up to 860 render passes per frame, for shadows below blend modes and for the blended fill that every glass has; panning made the blurred pictures behind the glasses anew all the time, on the thread that draws. [`docs/DESKTOP.md`](../DESKTOP.md), "Effects" to "Computed blurs".
- Decided by the user: on the board thin shadows may differ by about 20 of 255 and the outline of a glass by about 40, exports not at all; a glass may be soft for a moment after zooming in; its pictures may take 256 MiB; the web viewer stays as it is.
- Built: shadows below most blend modes, and thin ones, are computed; a thread makes the pictures of effects, as fine as they are looked at; fills that blend are in the picture of their glass. `pan_bench --sheet glass` is the page to measure with, and a test counts its render passes.
- On the page that was reported, at 4K on an M3 Pro, off screen, frames over 16.7 ms: pinching at 25 to 200 % 100 % → 0 to 2 % (median 30 to 52 ms → 11 to 13), panning 2 to 25 % → at most 1 %, from the whole page to 400 % and back 96 % → 0. Exports of eight scenes with glass are the same to the byte as before.
- Found: a computed blur is nearer to the Gaussian than the filter, which blurs chords in place of arcs. So thin shadows differ at round corners: by up to 82 of 255 for three opaque white lines on a black pane of glass, 42 in any other box; on the reported page it is 22.
- Found in review: a picture that shows another one could be made without it and stay so; a glass in a texture, dither, pattern or mask kept the pixels of the zoom that it was first seen at; a pattern painted the blended fill of a glass as a plain one, and so did a glass that was moved, until its new picture was there; pictures made ahead had no limit; a light along the outline vanished from afar. All are fixed, each with a test that fails without it.
- Open: not seen in a real window, nor on the user's machine; which Mac it is and whether its screen has 120 Hz is not known.
- The version is 0.1.2 from this branch on, which the user merges last. Nothing was released or packaged with it yet.
