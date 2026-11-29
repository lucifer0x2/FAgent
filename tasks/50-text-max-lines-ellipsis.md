# Task 50 — Text `maxLines` and `textOverflow` (FB-15)

**Priority (orchestrator for the user, 2026-11-30):** first item taken from the [Task 46](46-feedback-phase4-feature-backlog.md) backlog.
**Status:** Done 2026-11-30 on `feat/text-ellipsis` (not pushed). Result at the end.
**Depends on:** nothing open; built on `main` at `c1aac23`.
**Owned scope:** `crates/layout/src/model.rs`, `model/text.rs`, `util.rs`, `text_lines.rs`, `engine.rs`, `scene_builder.rs` and layout tests; `crates/text/src/measure.rs`, `wrap.rs`, `lib.rs`, text tests and `README.md`; `crates/scene-input/src/validate/text_props.rs`, `validate/properties.rs`, `instances.rs`, `props_catalog.rs` (small local edits); `crates/storage/tests/text_props.rs`; `crates/scene-wasm/tests/advisories.rs`; `crates/server/src/capabilities.rs` (small local edits), `props_doc.rs` and their tests; `renderer/types.ts` (types only); `docs/COMPONENTS.md`.
**Workspace:** branch `feat/text-ellipsis`, PR base `main`. Do not push or open a PR unless the lead asks.
**Authority:** code, tests and docs on the branch; no deploy; temporary data roots only; no new dependencies; no new features in the Chromium export worker or the Canvas2D fallback (`docs/REJECTED-APPROACHES.md`).

## Goal

Text nodes can cap their line count: `maxLines` (integer 1..10000) drops the lines after the last kept one, and `textOverflow:"ellipsis"` ends the last kept line with a marker when lines were dropped. `textOverflow:"clip"` (the default) drops the lines without a marker. A hug height becomes kept lines × `lineHeight`.

## Acceptance criteria

1. Storage accepts `maxLines` 1 and 10000 and `textOverflow` `clip` and `ellipsis` on text nodes and as instance override keys. It rejects with `VALIDATION_FAILED` and rolls back: `maxLines` 0, -1, 1.5, `"2"`, 10001 and a token reference ("maxLines must be an integer from 1 to 10000"); `textOverflow:"fade"` ("textOverflow must be clip or ellipsis"); either key in a text style or on a rectangle.
2. The layout engine rejects an out-of-range `maxLines` or an unknown `textOverflow` with `LAYOUT_INVALID`. With a measurement of more lines than `maxLines` it keeps the first `maxLines` lines, sizes a hug box to their width and `maxLines × lineHeight`, and with `ellipsis` adds a `TEXT_ELLIPSIS_UNAVAILABLE` diagnostic (only a measurer that ignores the new request fields returns that many lines).
3. The Rust measurer (`fagent-text`) returns at most `maxLines` lines; with `ellipsis` and dropped lines the last line ends with U+2026 when the font maps it, else `...`, fits the width, never splits a grapheme cluster, has trailing whitespace before the marker removed, and is the marker alone when nothing else fits. A text that fits gets no marker. Measuring again at the reported width gives the same lines.
4. A request or `Props` without the new keys serializes byte-identically to before (no `maxLines`/`textOverflow` keys), so request keys and `sourceSceneKey` of existing designs do not change.
5. The overflow advisory flags a wrapping text in a one-line-tall box without `maxLines` and does not flag it with `maxLines:1` and `ellipsis`; the scene's last line ends with "…".
6. Agent texts (`get_capabilities`, the props reference, the catalog) describe both keys, their CSS mapping and the Chromium export limit; `tools/list` and the discovery-workflow budgets still pass without raising a cap.

## Decisions

Decided while the user was away (orchestrator acting for the user, 2026-11-30); open to revision.

| # | Question | Chosen | Alternative |
| --- | --- | --- | --- |
| 1 | Where is the ellipsis computed? | In the measurer, from two optional fields on the existing `MeasureRequest` (`maxLines`, `textOverflow`) | A separate "last line + marker" request kind (more pending passes on the Chromium path, `MAX_PASSES` 6) |
| 2 | Version bump? | None: `scene-3`/`web-4` stay. The new `Props` and request fields are skipped when absent, so request keys and `sourceSceneKey` of existing designs are byte-identical and the scene shape is unchanged. `docs/ARCHITECTURE.md` and `docs/VIEWER.md` state no bump rule; the precedent is `docs/TEXT-PROPERTIES-REPORT.md` (new text props, no bump). | Bump to `web-5` (layout tests, capabilities test, paint-core validation) |
| 3 | `textOverflow` without `maxLines`? | Accepted with no effect (documented); a fixed height never triggers the ellipsis | Reject with `VALIDATION_FAILED` |
| 4 | Scope | Node prop and instance override key; not a text-style key | Allow in text styles |
| 5 | `textWrap:"nowrap"` | `maxLines` counts LF-split lines; the marker goes only on a cut last line, never as horizontal truncation; docs say "use `maxLines:1` with wrap" | Horizontal ellipsis for nowrap |
| 6 | Hug width | Widest kept line, including the last kept line before the marker (the re-measure fixpoint) | CSS-like width over all lines |
| 7 | Marker and trimming | U+2026 when the font's cmap maps it, else `...`; trimmed per grapheme cluster from the line end; trailing whitespace before the marker removed | Per word |
| 8 | Render paths | Every Rust-measured scene (Vello viewer, native export, SVG, Canvas2D viewer fallback drawing Rust lines) shows the marker; the Chromium export backend (TypeScript measurer) clips at `maxLines` and reports `TEXT_ELLIPSIS_UNAVAILABLE` | Port the ellipsis to the TypeScript measurer (rejected: no new Chromium worker features) |

## Verify

```text
cargo test -p fagent-text -p fagent-layout -p fagent-scene-input
cargo test -p fagent-storage --test text_props
cargo test -p fagent-scene-wasm --test advisories
cargo test -p fagent-server --lib capabilities
cargo test -p fagent-server --lib ocd
cargo test -p fagent-server --lib props_doc
cargo test -p fagent-server --test instances_feedback --test discovery_workflow --test tools_budget --test skill_layer --test props_reference
cargo clippy -p fagent-text -p fagent-layout -p fagent-scene-input -p fagent-scene-wasm -p fagent-server --all-targets -- -D warnings
cargo fmt --all --check
npm run check:renderer && npm run test:renderer
(cd web && npm test && npm run typecheck)
scripts/check-public-content.sh
```

Compare any failure with `main`.

## Outputs

Code and tests on the branch, updated agent texts and `docs/COMPONENTS.md`, `crates/text/README.md`, a `docs/agents/LOG.md` entry, the FB-15 row in Task 46 pointing here, and a Result section below.

## Result — 2026-11-30

- Built as decided. `ellipsize` (`crates/text/src/wrap.rs`) gallops down from the whole line, then bisects over grapheme prefixes: O(log n) shaping calls for a long glued word, the first fit from the end when widths grow with the prefix (a deviation from a per-grapheme linear scan, which was quadratic for a 64 KiB NBSP-glued word).
- Budgets: discovery workflow 104,980 B (cap 105,000; 104,602 before), `tools/list` unchanged at 32,752 B. To fit, the catalog `overrides` row no longer repeats the override key list (props.md renders it under "Components and instances", tested by `props_doc`); the capabilities text restriction and one props.md text note were shortened (tracking and decoration remain in their catalog rows).
- `get_capabilities` facts: `maxLines` supported everywhere; `textOverflow` is `diagnostic` for PNG and SVG (depends on the export backend), `supported` for the preview.
- Verified 2026-11-30: every command in "Verify" passes; `npm run test:pipeline` passes (52 tests). Not covered: no golden pixel or Chromium/Vello parity case with an ellipsis.
- Review round 1 (2026-11-30): the props reference maps `maxLines` with ellipsis to CSS `line-clamp` and with clip to `max-height` + `overflow:hidden` (text trimmed to keep the discovery workflow at 104,996 of 105,000 B); the re-measure fixpoint is documented as not holding for a cut last line that is a nonbreaking word wider than the box.
