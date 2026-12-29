# Task 66 — Calls and tokens the third benchmark run still spent

**Status:** Proposed on 2026-12-29 from the transcript of the benchmark run on the build of `feat/agent-efficiency`
([Task 65](65-benchmark-followups.md), parts A, B and D). Nothing is built. The user chooses the parts and their order.
**Follows:** [Task 60](60-mcp-session-tokens.md) and Task 65. Their rules hold: no cap of the guides or of `tools/list` is raised, and
no new request key unless nothing else works.
**Owned scope:** `crates/server/skills/`, `crates/server/src/instructions.rs`, `crates/server/src/schemas/`,
`crates/server/src/reads/`, their tests, `docs/SERVER.md`; `crates/text/src/shaping.rs` for part A2 only.
**Authority:** code, tests and docs on a branch from `main`; temporary data roots only; no new dependency. Nothing that changes how an
existing design is drawn without the user's word (part A2).

## Why

The run: the same brief as before (three screens, then HTML from them), 22 model calls, 3.06 M tokens, USD 2.43, and HTML that
matches the export at SSIM 0.9979. The other two tools needed 27 and 23 calls. One run, so every number below is an estimate.

Most of the total is not FAgent's:

| Share of the 3.06 M tokens (the three overlap) | Tokens | |
| --- | ---: | ---: |
| The client's own context, about 72,000 tokens, read by each of the 22 calls | 1.58 M | 52 % |
| Two closing calls the client asks for at the end of each round, four in all | 0.65 M | 21 % |
| The history of the design round, read again by the 10 calls of the HTML round | 0.68 M | 22 % |

By price: output 29 %, cache writes 47 % (a fifth of them the client's context in the first call), cache reads 24 %. A token that
enters the context is paid once at the write price and then at a fortieth of it per later call, so a saved call still counts most.

Six of the 22 calls were caused by FAgent or could have been prevented by it:

| Call | What it did | Context it read again | Part |
| ---: | --- | ---: | --- |
| 6 | Read `instances.md`, alone, before writing the batch | 107 K | D |
| 10 | Downloaded the three exported PNGs by URL | 138 K | C |
| 15 | Downloaded the SVG of the icon frame and printed it, to get the path data | 161 K | B |
| 18–20 | Two correction rounds of the HTML, both for text | 541 K | A |

Together 946 K tokens, 31 % of the total, and about USD 0.3 of 2.43.

What FAgent wrote into the context, by the growth of the context after each call: five guides, 40.9 K characters, about 17 K tokens
(2.3 characters per token, where the plain brief has 3.2); the schemas of ten loaded tools, 21.8 K characters, about 10.8 K tokens.
The caps count bytes, so they understate tables and JSON.

## Parts

### A. Text that needs no correction round

The first HTML had the layout right and reached SSIM 0.94 to 0.96. Both correction rounds were text; after them it was 0.996 to 0.999.

1. The page had `font-optical-sizing: none`. FAgent sets `opsz` of a variable font to the font size, as a browser does by default
   (`crates/text/src/optical.rs`, `Font::shaping_font_at_size`). The agent had to find that out from the pixels.
2. With letter spacing FAgent turns off `liga` and `clig` and keeps `calt` (`crates/text/src/shaping.rs`). The agent found that
   Chrome drops `calt` there too: brackets and a minus sign sat lower in the HTML until it set `font-feature-settings: "calt"`.

No guide, tool description or capability names optical sizing or contextual alternates.

- **A1, guide.** `implement-frame.md`, rows "Any text" and `letterSpacing`: leave `font-optical-sizing` at its default; with letter
  spacing say what to set for `calt`. One sentence each, in place of an old one.
- **A2, renderer, the user decides.** Turn `calt` off with letter spacing, as the comment in `shaping.rs` ("as in Blink") promises.
  First confirm what Chrome does, at 1x and 2x, with two fonts that have `calt`: the finding is the agent's, from one font. It
  changes how existing designs with tracked text are drawn, so it gets commits of its own, like part D of Task 65. With A2 the
  second sentence of A1 is not needed.

### B. Path data in the read that implements a frame

`get_design_context` leaves path data out (`// path=156B`), and `implement-frame.md` names an SVG file from `export_nodes` as the way
to a `vector`. For inline SVG the agent exported the icon frame, downloaded the file, printed it (5.9 K characters, about 3.9 K
tokens for 17 icons) and wrote a regular expression to cut the paths out. With `path` in `properties` a line has its path data
whole, but `properties` also narrows every line to the keys it names, so one read cannot be both.

- **B1, guide.** For inline SVG: read the frame of the icons with `get_subtree`, `nodeFormat:"ocd"` and `properties` naming `path` and
  the keys that draw it, in the same message as the `get_design_context` of the screens. Try it against a real project first, and
  keep the SVG file as the way for icons that code uses as files.
- **B2, only if B1 does not hold.** A way to read a frame with all its keys and the path data of small vectors.

### C. Exported files, the user decides

With `feat/export-files` the files are on disk, but `savedAs` carries eight digits of the content's hash, so the name is known only
from the result and the copy stays a call of its own: `cp` in place of `curl`, the same number of calls. Saving that call means a
name the agent knows before the answer, which Task 65 ruled out on purpose (no caller path or name, no later version over an earlier
one). Recorded here so that the next measurement does not expect a call less from that branch.

### D. What a `use` can override, where a batch is written

`ocd.md` shows the syntax of an override (`ph="x"`, `ph.fill=`, `b/t=`) but not which keys of a descendant take one. The agent read
`instances.md` in a call of its own, then overrode sizes, fills, strokes and `layout`. Why it read it is inferred: the transcript
holds no thinking. One line in `ocd.md`, in place of an old one: the keys a descendant takes, and that fonts, `x`/`y` and structure
take none.

### E. Smaller fixed costs

1. **`apply_batch` schema.** 7.4 K characters, of them 5.6 K the schema of one JSON operation. The run sent only `source`. Replace
   the items by a plain object and point to `json-operations.md`; the server validates as before. About 2.8 K tokens per session,
   and 5 KB of room under the `tools/list` cap. Weigh it against clients that write JSON operations from the schema alone.
2. **Three frames read at once.** Of 17.6 K characters of `source`, 22 % were lines the other two reads also had (tokens, styles,
   masters). Each read also had a `fonts` list with two hashes per face (2.2 K characters in all). 83 generated IDs took 1.9 K
   characters and are of no use to code. Find the cheapest form that sends shared lines once and leaves out what an implementer
   does not read, without a new key if possible.
3. **`import_assets` result.** 1.4 K characters for three faces: the asset with both hashes is repeated for every face of a file.

Seen and left: `inspect_layout` and `render_frame` were loaded with the first tools (the connect text names them) and never called,
about 1.8 K tokens.

### F. Icons by name, the user decides

The agent drew 17 icons as path data and computed a gear and the stars and stripes of two flags with a script: about 2.3 K output
tokens, the most expensive kind, and part of 4.7 K tokens of thinking in that call. A bundled set of outline icons, placed by
name, would save them and draw better icons. It is a new bundled asset with a licence and a size, and a product decision.

## Order

A1, B1 and D are guide text and go in one change: they edit the same files, and each new sentence takes the place of an old one.
Then E1, then E2 and E3. A2, C and F wait for the user.

## Acceptance

- [ ] No cap was raised (`tools_budget`, `discovery_workflow`); every sentence that left a guide is still said somewhere.
- [ ] A: a page written from the guides alone, with a variable font that has `opsz` and with text that has letter spacing, matches
      the export at 2x in real Chrome without a correction of its text.
- [ ] B: one message of reads returns what inline SVG needs; a test holds the read.
- [ ] E1: `tools/list` is smaller by the size of the operation schema; invalid operations fail as before.
- [ ] `cargo fmt`, clippy with `-D warnings`, the tests of the changed parts and `scripts/check-public-content.sh` pass.

## Measuring

The user runs the benchmark. Three to five runs per tool are still needed. A client with a small context and no closing calls would
show the difference between tools better: here more than half of every total is the client's own context.

## Not in this task

Predictable generated IDs (Task 60 decided against them), another bundled font (Task 65), the client's context and closing calls.
