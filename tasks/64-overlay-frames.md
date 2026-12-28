# Task 64 — Overlay frames: a popover or modal without a copy of the screen behind it

**Status:** Planned on 2026-12-28, no product code. Phase 1 approved by the user on 2026-12-28 with a wider scope (all MCP texts, for Claude Opus 5.6); phases 2–4 wait for the decisions below. The drawing times are **not measured yet** (see "Not measured yet"); phase 3 does not start without them.
**Depends on:** nothing for phases 1 and 2. Phase 3 touches the engine and the desktop app of [Task 47](47-native-desktop-app.md) (PR #27). The new stored key of phase 2 is a case for the version number of [Task 63](63-load-without-full-validation.md), phase 3.
**Order:** 1 → 2 → 3 → 4, one commit series each. Phase 1 is text only and useful alone.
**Owned scope:** phase 1: every text an agent gets from the server: `crates/server/skills/`, `instructions.rs`, tool and field descriptions in `schemas/`, `props_doc/`, `capabilities.rs`, and the tests that pin them. Phase 2: `crates/scene-input` (`props_catalog.rs`, `links.rs`, `validate/`, `scoped/`), `crates/node-memory` (reference index, delete cascade), `crates/server` (reads, OCD keys, batch result). Phase 3: `crates/engine-wasm/src/{model,draw}.rs`, `crates/desktop/src/{board,render}`, `web/src/engine`, `crates/server/src/{export,preview}`. Phase 4: the board overlay of both viewers and `web/src/preview`. Not owned: `vendor/`, the Canvas2D and Chromium painters (frozen), instances and slots.
**Workspace:** a branch from `feat/native-desktop` (or from `main` once PR #27 is merged), in `<project_dir>/.claude/worktrees/<name>`.
**Authority:** code, tests and docs on that branch; temporary data roots and databases only. No new dependency. Push when the user asks.

## Problem

An agent had to design a popover and a confirmation modal over an existing screen. It duplicated the
screen for each and drew on top. The project went from 1,616 to 2,916 nodes; about 1,190 of the new
ones are copies.

**Drawing the copies cost few tokens; reading them costs many.**

The designing session made 22 model calls: 3.82 M tokens with every re-read, 840 K when weighted by
price (output × 5, cache write × 1.25, cache read × 0.1). Its context ended at 234 K.

| Part of the designing session | Weighted tokens | Share |
| --- | --- | --- |
| Full-size pictures of the three new screens (4,877 tokens each) | 31 K | 3.7 % |
| Crops of the popover and the modals | 9 K | 1.1 % |
| Writing the copies: three `duplicate_subtree` per frame in a script | about 4 K | 0.5 % |
| Moving one status bar item in nine frames instead of six | under 0.5 K | under 0.1 % |

With overlay frames the same pictures cost 2,091 tokens instead of 14,631, so this session would have
been about 4 % cheaper. That part is sure within a few percent: usage and picture sizes come from the
transcript. An agent without a shell pays about the same for the copies, as a duplicate is one line.

The other side is an agent that implements the design. The project was rebuilt in a temporary data
root in three forms and each new frame read with `get_design_context`, `nodeFormat:"ocd"`:

| | Copy (today) | Overlay frame | Screen as a component |
| --- | --- | --- | --- |
| The modal with one tab | 69 KB | 4 KB | 65 KB |
| All three new frames | 212 KB | 19 KB | 197 KB |
| The same in the default JSON form | 682 KB | 76 KB | fails |
| The screen behind them, read once | 59 KB | 59 KB | 57 KB |
| Nodes in the project | 2,916 | 1,727 | 1,816 |
| Snapshot | 782 KB | 455 KB | 473 KB |

This design text has 2.0–2.4 characters per token (calibrated on the transcript), so one modal costs
about 30 K tokens as a copy and 2 K as an overlay frame, and all three cost about 95 K against 9 K, or
35 K with the screen behind them. The bytes are exact; the tokens are an estimate. One project was
measured, so the ratio depends on how large a screen is beside its modal.

**Why the agent copied.** It had read the guide, which says that dialogs are their own root frames
opened with `action:"overlay"`. Three things spoke against it:
1. Its brief said "a copy of the screen", written by an agent that had not read the guide.
2. The guide does not say where such a frame sits, and `implement-frame.md` says that overlay
   placement is not in the design. A lone modal loses its position and the dimmed window.
3. No view shows a modal over its screen: the preview answers `overlay` with "not supported", and no
   viewer draws links. The copy was the only way to show the user the result.

A text alone fixes the first two. The third needs drawing.

## Options

| | Nodes and reads | In place | When the screen changes | Verdict |
| --- | --- | --- | --- | --- |
| A. Copy | Grow with every overlay | Yes | Every copy has to be edited | Only for a screen that really differs |
| B. The screen is a component, its instance the background | Few nodes, but every read brings the master | Yes | Follows | No, see below |
| C. Overlay frame and link, as today | Smallest | No | Nothing to do | Phase 1 |
| D. A reference that the resolver expands into virtual nodes | Smallest | Yes, in every painter | Follows; every frame over it is computed again | No, see below |
| **E. A reference that is drawn under the frame** | Smallest | Yes, in the Vello painters | Follows; only the screen is computed again | **Recommended**, phases 2–4 |

- **B** fails on real screens. A component must not hold `links`, `flowStart` or `animations`, so the
  screen would lose its navigation. The default read of a frame over it fails with
  `CONTEXT_ITEM_TOO_LARGE` (the master is 178 KB, a page holds 64 KB).
- **D** needs no change in a painter, but every frame gets its own computed copy of the background,
  and that copy counts toward the limit of 2,048 render nodes per frame.
- **E** joins the user's two directions: the frame holds only what is new, and it names the frame
  behind it. Read from the code, not measured: the engine keeps one scene per frame, so the background
  is drawn again but neither resolved, laid out nor stored again.

Other tools: Figma, Penpot, Sketch, Adobe XD and Subframe all keep an overlay as a frame of its own
and refer to the screen. Figma stores position and backdrop on the overlay frame, Penpot on the link,
Sketch on the frame with an override per link. Penpot draws the overlay over its source for a selected
link with a manual position. draw.io has pages that show another page as a background that cannot be
selected. In Figma people still duplicate screens for static pictures and ask for a frame that mirrors
another one, which is the gap that phase 3 closes.

## Data model (phase 2)

One new property on a root frame. It says that the frame is shown over another root frame, and where:

```json
{"over": {"frame": "<root frame ID>", "at": "bottom-right", "x": -18, "y": -44, "scrim": "#20232C66"}}
```

- `frame` is required. `at` is `center` (default), a corner or the middle of an edge; `x` and `y` move
  the frame from there. `scrim` is a color or color token over the whole background; none by default.
- It belongs to the frame, not to the link: one modal opened from six buttons has one position. A
  popover that sits elsewhere for another trigger is out of scope.
- The frame behind may be an overlay itself (a modal over a popover over a screen), up to 4 levels.
  `at` always counts from the lowest one, the window.
- Cycles, a missing frame and one that is not a root frame fail at the end of the batch, by the rules
  of `links[].to`. Deleting the frame behind drops the key and lists the overlay in `changedIds`, as
  for links. `duplicate_subtree` keeps it.
- The background has its authored size and its own `theme`; a render in another theme or viewport
  applies to both.
- The background cannot be changed from the overlay. A highlighted button is drawn on top. A screen
  with other content (one more tab) is a screen of its own, and a copy is right there.
- Bundles need no new format. An older server rejects a project that uses the key, as it did with
  `links`.

## Phase 1 — Guidance, and shorter texts for the current model (M)

**Overlay rules**

- `author-frame.md`, "Links between screens": a menu, popover, dialog or sheet is a root frame of its
  own size with only the new nodes. Never copy the screen behind it, also when a brief says "a copy of
  the screen with …"; say so in the report. Copy a screen only when its own content differs, or when
  the user asks for one picture of both.
- Until phase 2: a note on that frame says which frame it lies over, where, and how the window is
  dimmed.
- `implement-frame.md`: placement is in that note; build the overlay from its own frame and read the
  screen behind it once, only if it is not known yet.

**All MCP texts.** Task 60 tuned them for Claude Opus 5.5; the user's agents run Claude Opus 5.6, which
needs less guidance. An agent pays for these texts again on every later call.

- Goes: how to plan or work step by step, advice a capable model follows anyway, the same rule said in a
  second text, a prohibition nobody can trace to a failure, and what an error message says when it matters.
- Stays: every fact about this product that cannot be guessed (keys, defaults, limits, units, what a
  renderer lacks, IDs, retries), safety rules, and rules that differ from CSS.
- Not the goal: short for its own sake. A removed fact costs a failed call, which costs more than the text.
- Other clients read the same texts (Codex, smaller models), so a fact is never dropped because one model
  knows it.
- The byte caps of the tests are lowered to the new sizes, never raised.

**AC**
1. The guide tests, `tools_budget` and `discovery_workflow` pass, with caps lowered to the new sizes.
2. A table of bytes per text, before and after, and a list of every removed rule with its reason.
3. Fresh agents design a screen and implement one with the old and the new texts on a synthetic project:
   no more failed calls, no worse result, fewer tokens. Few runs, so only a clear loss counts.
4. Three runs of a neutral brief ("add a confirmation dialog to this screen") and three of a brief that
   asks for "a copy of the screen with a dialog", each by a fresh agent on a synthetic project. Record
   how many copied the screen, before and after the change.

## Phase 2 — `over` (M)

- The key in the catalog, both validators (full and delta), the reference index, the delete cascade,
  OCD and the property guide.
- `get_design_context`: `navigation.over {frame, name}` on the overlay and `navigation.under
  [{frame, name}]` on the screen. Never the nodes of the other frame.
- `export_nodes`, `preview` and `render_frame` draw the overlay alone, as today.
- A batch whose duplicates put at least 80 % of a root frame (and 50 nodes or more) into another root
  frame returns one line of advice that names the guide. It also comes with `dryRun`. It never fails
  the batch.

**AC**
1. Cycles, five levels, a nested target and a deleted one give the errors and changes above, on SQLite
   and PostgreSQL; the differential tests of node memory cover the key.
2. A context read of an overlay grows by at most 200 bytes over the same frame without `over`.
3. The advice appears for a copied screen and not for copied cards or rows, or for a second language or
   theme of a whole page.
4. `tools/list` stays within 32,768 B.

## Phase 3 — Draw it in place (M)

- `engine-wasm`: for a frame with `over`, draw the scene behind it clipped to its box, then the scrim,
  then the frame at its position. No second scene. If the frame behind is on another page, the engine
  loads it without placing it on the board.
- The desktop app and the web viewer place such a frame in the box of its background. A click on the
  background selects nothing.
- `export_nodes`, `render_frame` and the batch `preview` get `inPlace:true` (`vello_cpu`). The cache
  key of such a picture includes the frames behind it.
- Canvas2D, the Chromium export and SVG show the overlay alone and say so in a diagnostic.
- An error in the frame behind leaves the overlay drawn alone, with that error in its label.

**AC**
1. The picture equals the same screen built as a copy, pixel by pixel, on synthetic fixtures: popover,
   modal with scrim, three levels, a background with `hug` height.
2. After an edit of a screen with 12 overlays, exactly one frame is computed.
3. Thirty overlays of one screen of 360 nodes add no scene of the background, and drawing the board
   takes at most 10 % longer than with thirty copies.
4. A cached export is not reused after the background changed.

## Phase 4 — See the relation (M)

- The label of an overlay says "over <name>"; a click on that name goes to the frame. The inspector has
  the same row, on the screen a list of its overlays.
- Lines between frames only for the selected frame: from each linking node to the frame it opens, in
  both directions.
- The web preview opens an `overlay` link over the current screen at its position, closes the topmost
  one with `close`, and shows `on:"hover"` overlays while hovered.

**AC**
1. With nothing selected the board looks as before.
2. Preview: open, open a second one on top, close both, and go back, in a browser test.

## Not measured yet

The user asked for a quick result while the machine was busy, so no timing was taken. The benchmark is
written but was never compiled or run. It uses a synthetic screen of about 360 nodes under 3, 12 and 30
dialogs, as copy, instance, overlay frame and reference, and records: node memory, memory of the scenes, time
of the first load, time and computed frames after an edit of the background, and encode and raster
times on `vello_cpu` for the whole board and for one frame at 200 %. It lies in the notes of the
planning sessions, outside the repository. It does not cover the GPU: the time of `vello_gpu` in the
desktop app and in the browser is a second step.

If a reference turns out clearly slower to draw than a copy, phase 3 falls back to drawing the
background only for the selected overlay. Phases 1 and 2 stay as they are.

## Decisions for the user

1. **What does the board show?** Recommended: overlays in place, over their screen, as the copies look
   today. The alternative is the small frame alone, with the background only while it is selected.
2. **What do agents get by default?** Recommended: the overlay alone, about 700 tokens a picture instead
   of 4,900, and `inPlace:true` for one check at the end.
3. **Lines between frames:** recommended only for the selected frame. All at once, as in Figma's
   prototype mode, would need a switch.
4. **When may `over` be stored?** Recommended: together with the version number of Task 63, phase 3, so
   that an older app says what is missing. Without it, an older app rejects the project with a
   validation error.
5. **The three copied screens of the existing project:** convert them after phase 3, not before, so
   that the picture over the window is never lost.

## Risks

- A brief can still ask for a copy, and the agent may follow it. That is why phase 2 also answers at
  the moment of copying.
- An overlay that relied on a changed background (another active tab) shows the plain screen.
- The savings in reading come only when agents read overlays with `get_design_context`. One that gets a
  written report and a picture saves little.
- Drawing the background under many overlays costs draw time like the copies do today; it saves memory
  and computing, not painting.

## Verify

```bash
cargo test -p fagent-scene-input -p fagent-node-memory -p fagent-storage -p fagent-engine-wasm
cargo test -p fagent-server --test skill_layer --test tools_budget --test discovery_workflow --test navigation_context
cargo test -p fagent-desktop
npm --prefix web test && npm --prefix web run test:preview
scripts/check-public-content.sh
```

How the numbers above were taken: usage per model call and picture sizes (width × height / 750) from
the transcript of the designing agent; reads from a release build of this branch's server on a
temporary data root, summing the text of all pages of `get_design_context`.
