# Task 65 — Fewer calls per design session, and HTML that matches the export at 2x

**Status:** Requested by the user on 2026-12-29; in progress on `feat/agent-efficiency`. One pull request, one commit or more per
part, so that a part can be left out.

## Why

A benchmark gave three MCP design tools the same brief: design three screens, then write them as HTML from the design. FAgent
was the cheapest in money, but it needed the most model calls (28 against 27 and 23), and its HTML matched its own export
least. One run per tool, so small differences are noise. What the transcripts and re-rendered copies of the HTML showed:

- Every model call reads the client's whole context again, about 72,000 tokens. A saved call is worth more than a short answer.
- Calls that FAgent caused or could have prevented: two to look up one generated ID, two to download exports by URL, one to
  resend a batch after "A page shows only frames", two on a wrong search for a half-pixel shift.
- 94 % of the differing pixels were text. Two causes: the HTML lacked `-webkit-font-smoothing: antialiased`, and FAgent rounds
  baselines to whole CSS pixels, while Chrome rounds to device pixels. At 2x, 41 of 69 texts were off by one device pixel.

| HTML of the same design, compared at 2x | SSIM | Pixels clearly off |
| --- | ---: | ---: |
| as written | 0.9768 | 1.69 % |
| with font smoothing | 0.9827 | 1.13 % |
| with baselines rounded for 2x | 0.9875 | 1.32 % |
| with both | 0.9961 | 0.31 % |

Total tokens are not a goal in themselves: they mostly count calls, and re-reads are cheap.

## Parts

### A. Guides

Files: `crates/server/skills/*.md`, `crates/server/src/instructions.rs`, tests that hold their text or size. **Only this part edits
guide text**; the others hand it their sentence.

1. `implement-frame.md`: for macOS browsers set `-webkit-font-smoothing: antialiased`; compare at the pixel ratio of the render. Keep the
   advice against nudging text by eye.
2. `ocd.md` and, where it fits, `author-frame.md`: a page holds only frames, icons and other nodes go into one.
3. Make the look at a batch through its `preview` hard to miss; the agent of the benchmark made a separate call for it.
4. What parts B, C and D change.

The caps in `crates/server/tests/discovery_workflow.rs` are never raised: a new sentence replaces an old one. Do not drop a rule that prevents an error.

### B. Generated IDs

Files: `crates/server/src/ocd/apply.rs` and its tests. Above 20 generated IDs a batch returns only their number (Task 60), and
the agent then spends calls on finding one. Weigh the size of the list, written once and read again on later calls, against one
or two extra calls, and choose what is cheaper over a session. No new request key unless nothing else works. The same rule for `apply_batch`,
`apply_batch_file`, `dryRun` and replays. Say in Task 60 what changed and why.

### C. Exports as files

Files: `crates/server/src/export/`, `crates/server/src/schemas/export.rs`, `docs/SERVER.md`. `export_nodes` returns URLs, which an agent on the same machine has to
download with a command of its own. Where the server already offers a file inbox (`inboxDir`), let it leave the exported files in a folder of
the project next to it and return their paths.

- The caller never gives a path. Names are made safe, nothing is written outside the project's folder, links are not followed, and
  a file of another export is not silently replaced by different content under the same name.
- Nothing changes for servers without an inbox, for the public viewer, or in the URLs of today.
- The files need an end: use the export retention that exists.
- Decide between always and on request by what costs fewer tokens and surprises less.

### D. Baselines at the scale of the output

Files: `crates/text`, `crates/paint-vello` and, if the measurement needs it, SVG export. `FontMetrics` and the half-leading are rounded
to whole CSS pixels (`crates/text/src/metrics.rs`, `measure.rs`). Draw a baseline where a browser puts it at the scale of the output.

- Layout, line breaks, node bounds and every number in tool results stay as they are.
- A render at scale 1 stays identical pixel for pixel.
- Viewers: text must not jump while zooming. If that conflicts, change only exports and `render_frame`, and say so.
- Check the rule against real Chrome at 1x, 2x and 3x, for several sizes, line heights and at least two fonts.
- Keep it in commits of its own: it changes how existing designs are exported at 2x, and the user may want it apart.

### E. Measurement and review

Files: a new folder in `spikes/`. An independent check, made without looking at the solutions.

1. A synthetic fixture of three screens in the bundled font, with a hand-written HTML version that follows `get_design_context`, and one command that compares the
   HTML in Chrome with the export at 1x and 2x: SSIM, share of pixels off by more than 25/255, and the offset of each text.
2. A scripted design session that counts calls and characters of requests and results, as far as no model is needed.
3. The numbers of `main` first; the same command on the finished branch later, together with a review of its diff.

## Acceptance

- [ ] Each part works by its own tests; behaviour that is not named above is unchanged.
- [ ] At 1x the PNG export of the fixture is identical to that of `main`.
- [ ] At 2x the texts of the fixture sit within half a device pixel of Chrome's.
- [ ] The scripted session needs fewer calls than on `main`.
- [ ] No cap of the guides was raised.
- [ ] `cargo fmt`, clippy with `-D warnings`, and the tests of the changed crates pass, or fail on `main` in the same way.
- [ ] `scripts/check-public-content.sh` passes.

## Not in this task

Bundling another font, shortening the guides further, and running the benchmark again, which needs three to five runs per tool under equal conditions.
