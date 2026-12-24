# Task 60 — Fewer tokens per MCP design session

**Status:** Phases 1–3 and a second round done on 2026-12-25 (PR #27, see "Results"). Open: phase 4 (needs the user's scope approval), the benchmark with 3–5 real runs, and the phase 2 check in Claude Code.
**Replaces:** items 22b (only the size cap, for exports) and 22c of [Task 22](22-design-token-efficiency.md).
**Order:** phases 1 → 2 → 3 → 4, one PR per phase. Phases 1 and 3 edit the same texts, so never run them at once.
**Owned scope:** `crates/server` (`instructions.rs`, `projects.rs`, `export/`, `mcp.rs`, `schemas/`, `ocd/apply.rs`, `props_doc*`, `capabilities.rs`, `resources.rs`, `skills/`), `crates/storage/src/backend/handle/inbox.rs`, tests, `docs/SERVER.md`, `docs/NATIVE-RUNTIME.md`. Phase 4 lists its own scope once approved.
**Authority:** code, tests and docs on a branch from `main`; temporary data roots and databases only; no new dependency, deploy or restart of a running server.

## Why

A benchmark on 2026-12-24 gave the same brief (three mobile screens, then HTML from them) to our MCP
and to another design MCP, one run each, so small differences may be noise. The design round used
2.34 M total tokens with ours and 1.68 M with the other. The HTML round used slightly fewer new
tokens with ours; its higher total was context carried over from the design round.

| Cause (design round) | Ours | Other | Share of the 667 K gap, re-reads included |
| --- | --- | --- | --- |
| Skill and reference documents | ~27 K tokens, 4 resources | ~16 K, 1 resource | ~198 K |
| Output, thinking included | 31.9 K | 22.4 K | ~139 K |
| Model calls | 17 | 15 | ~137 K |
| Loaded tool schemas | ~8.8 K | ~5.3 K | ~78 K |
| Shell results | ~7.5 K | ~2.5 K | ~68 K |

A document that loads first is re-read on every later call, so it costs most.

## Phase 1 — Connect text, inbox, batch results (S)

Findings: the client kept 4,096 of our 11,545 instruction characters, so the inbox, font import and
design-to-code guidance never arrived. On PostgreSQL `create_project` returned an `inboxDir` that did
not exist, which cost a failed copy and one more call. One batch returned about 4.9 K tokens of
`autoIds`, of which the agent used 9.

- `CONNECT` is at most 4,096 characters, pinned by a test, with the authoring, inbox, checking and
  design-to-code rules first and the project memory policy in one or two sentences. A sentence that
  leaves it moves to a skill unless a skill or tool description already says it.
- `create_project` creates `<inbox root>/<slug>/inbox` on PostgreSQL, as SQLite does. If that fails,
  the project is still created and the response has no `inboxDir`. `list_projects` creates nothing.
- Above 20 generated IDs a batch result has `autoIdCount` instead of `autoIds`; the docs point to
  `find_nodes` or an explicit `#id`. No new input field.

AC:
1. Within the 4,096 characters: `apply_batch`, `apply_batch_file`, `inboxDir`, `import_assets`, `find_nodes`, `get_design_context`, `render_frame`, `export_nodes` and every skill URI.
2. Existing assertions on the connect text hold or move with their sentence; none is dropped.
3. PostgreSQL: import by path works right after `create_project`; symlinks are not followed; an unwritable root still creates the project.
4. 20 generated IDs return the map, 21 return only the count, the same for `apply_batch`, `apply_batch_file`, `dryRun` and replays.

## Phase 2 — Inline preview from `export_nodes` (M)

Finding: the tool returns only URLs, so each review needs a second call to download and read the
files. Two such calls re-read 155 K and 168 K tokens.

- Optional `preview` (256–2048): the longest edge of one combined PNG returned as image content, the
  ready nodes side by side in request order, never upscaled. MCP only; the HTTP route rejects it.
- The structured result gains `preview: {width, height, scale, nodeIds}` and never holds base64.
  Files and URLs stay the deliverable. `PLAN.md` allows image content but not every image as base64,
  hence opt-in and one image per call.

AC:
1. Without `preview` the result is unchanged.
2. Pending and failed nodes are left out of the image; with none ready there is no image.
3. The image is at most 2 MiB; files are decoded one at a time and the peak memory is recorded.
4. Checked in one real MCP client: the image reaches the model in the same call.

## Phase 3 — Smaller documents (M)

Baseline result bytes on `main` 5c69569: `props.md` 21,588; `author-frame.md` 21,443;
`capabilities` 13,807; `implement-frame.md` 13,696.

- `props.md` keeps the common core (≤ 9 KB). Instances, animations and states become their own
  resources (≤ 4 KB each), generated from the same validator tables.
- Capabilities lists only the exceptions to "every consumer supports it" (≤ 7 KB) and gets a new
  `capabilityVersion`.
- `author-frame.md` (≤ 12 KB) drops what other resources repeat and names one resource per case
  instead of asking for props and capabilities up front.

AC:
1. Every accepted key is published in exactly one property resource; every URI we name can be read. Both are tested.
2. Every old consumer fact can be derived from the new capabilities document, checked by a test.
3. `author-frame.md`, `ocd.md` and `props.md` together drop by at least 40 %; the result lists each removed sentence and where it is still said.
4. The `discovery_workflow` cap is lowered to the new total plus the same headroom.

## Phase 4 — Vector icons (L, needs scope approval)

Finding: there is no vector node, so the agent wrote a script that builds an icon font, then rebuilt
it once. Those two calls produced about 10 K output tokens, as much as the whole output gap and
roughly half of the cost gap.

To approve before any code:
- **Recommended:** a node kind `vector` with SVG path data, a view box, `fill` and `stroke` (tokens
  included), drawn by the Vello paths, SVG export, HTML preview and design context. The Canvas2D and
  Chromium paths are frozen and report a diagnostic. It is a drawing primitive; the path editor that
  `PLAN.md` excludes stays excluded.
- **Alternatives:** import SVG files as assets (no token colors, needs a sanitizer), or only document
  how to import a ready icon font (cheap, but needs a font at hand).

After approval, split this phase into its own plan with scope, limits and AC.

## Budgets and verification (every phase)

`tools/list` stays ≤ 32,768 B and the discovery workflow < 105,000 B; caps are never raised. Baseline
on `main` 5c69569: 32,407 B and 104,970 B, so every added byte needs an offset. Record before and after.

```sh
cargo test -p fagent-server --lib
cargo test -p fagent-server --test skill_layer --test states_context --test animation_context --test navigation_context --test tool_schemas
cargo test -p fagent-server --test tools_budget --test discovery_workflow -- --nocapture
# Phase 1
cargo test -p fagent-server --test ocd_source --test ocd_edits --test batch_file_ocd --test storage_backend --test import_inbox
cargo test -p fagent-server --test postgres_batch_file_inbox --test postgres_import_inbox   # temporary database only
# Phase 2
cargo test -p fagent-server --test export_nodes --test native_exports
cargo clippy --no-deps -p fagent-server -p fagent-storage --all-targets -- -D warnings
cargo fmt --all --check
scripts/check-public-content.sh
```

After phases 1–3, repeat the benchmark with 3–5 runs per tool and record the median. One run cannot
separate a real gain from noise.

Out of scope: the `apply_batch` schema (6.5 KB), the size of `get_design_context` and `get_subtree`
results, `render_frame` previews and node crops, client-side session habits.

## Results — 2026-12-25

| | Before | Now |
| --- | --- | --- |
| Connect text | 11,545 characters | under 4,096, pinned |
| `author-frame.md` + `ocd.md` + `props.md` | | −49 % |
| `capabilities` | 13,807 B | 6,440 B |
| Discovery workflow | 104,970 B | about 86,900 B, cap 87,048 |
| `tools/list` | 32,407 B | 32,160 B, with one more tool |

Phase 2, AC 4: Codex CLI as a real client read a random number out of the preview in the same call.
Claude Code is not checked.

**Second round.** Five studies of recorded sessions and one adversarial review looked for what still
costs tokens after phases 1–3. A model call re-reads 100–140 K tokens of context, so a call saved is
worth more than text saved. Built:

- `nodeFormat:"ocd"` for `get_design_context` and `get_outline`: −71 % on three contexts. Tests
  rebuild the object form from the text.
- One call where there were several: `waitMs` while viewports resolve and when a render is enqueued,
  `inspect_layout` of a whole frame, `preview` on `apply_batch` and `apply_batch_file`.
- A preview says which text it shows cut off. A failed batch tells up to 8 independent errors.
- Lists that grow with the design: `changedCount` and `collateralIds` above 20 changed nodes, shared
  ancestors in `find_nodes`, viewport text lines that are equal said once.
- `read_guide` returns the resources to agents whose client cannot read them.

Not built: predictable generated IDs (they can collide and they invite guessing), TOON or YAML
results (smaller than JSON, larger than OCD, and one more syntax to learn).

**Measured** by replaying one scripted session, three screens and then HTML from them, against the
server before and after. Tokens of images, HTML and thinking are estimates.

| | Before | Now |
| --- | --- | --- |
| Model calls | 21 | 18 |
| New input tokens | 113 K | 55 K |
| All tokens, re-reads included | 1.51 M | 0.75 M |
| Weighted by price | 397 K | 247 K |
| Checking three screens | 5 rounds, 20 tool calls | 2 rounds, 7 tool calls |

A script always makes the best next call, so real sessions will save less. The 3–5 real runs per
tool above are still to do.
