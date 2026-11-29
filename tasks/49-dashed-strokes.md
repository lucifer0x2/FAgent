# Task 49 — Dashed strokes (FB-39)

**Priority (orchestrator acting for the user, 2026-11-30):** first item taken from the [Task 46](46-feedback-phase4-feature-backlog.md) backlog (item 2).
**Status:** Done 2026-11-30 on `feat/dashed-strokes` (not committed by the worker; the lead commits, pushes and opens the PR). Result at the end.
**Depends on:** `main` at `c1aac23` (Task 44 merged). No other task.
**Owned scope:** `crates/scene-input/src/validate/stroke.rs`; `crates/layout/src/model/stroke.rs` and `stroke_tests.rs`; `crates/paint-core/src/validation.rs` (stroke check); `crates/paint-vello/src/stroke.rs`, new `dash.rs`/`dash_tests.rs`, `export_tests.rs`; `crates/server/src/jobs/states.rs`; one line each in `crates/scene-input/src/props_catalog.rs` and `crates/server/src/capabilities.rs` (another worker edits them); `renderer/types.ts` (type only); `web/src/preview/paintStyle.ts`; tests in `crates/storage/tests`, `crates/server/tests` and `crates/server/src/ocd`; docs `CONTRACT.md`, `ARCHITECTURE.md`, `VIEWER.md`, `INTERACTION-STATES.md`, `COMPONENTS.md`; skills `implement-frame.md`, `author-frame.md` (not `ocd.md`, at its byte cap).
**Workspace:** branch `feat/dashed-strokes` from `main`; PR base `main`. The lead commits and pushes.
**Authority:** code, tests and docs on the branch; no deploy; temporary data roots only; no new dependency; no new feature in the Chromium export worker or the Canvas2D/Konva fallback (`docs/REJECTED-APPROACHES.md`).

## Goal

A box stroke can be dashed: `stroke: {color, width?, align?, dash: [on, off]}`. The Vello viewer and the `vello` export draw the dashes; every other renderer keeps drawing a solid stroke, and the published capabilities say so.

## AC

1. `stroke.dash` accepts exactly two finite JSON numbers, each `> 0` as the `f32` the scene carries (so `1e-46` fails) and `<= 10000` px, or `[]` (solid). Anything else (`[4]`, `[4,2,1]`, `[0,2]`, `[-1,2]`, `["4",2]`, a token reference, `[10001,1]`) fails `VALIDATION_FAILED` at field `stroke.dash`; in a state at `props.states.<state>.stroke.dash`.
2. A dashed stroke needs one width and one color on every side: per-side widths or colors with `dash` fail at `stroke.dash` with "one width" / "one color". `width:[2,2,2,2]` with `dash` is accepted.
3. `style:"dashed"`, `dashed`, `dashArray` and similar keys fail at `stroke.<key>` with a hint to use `dash:[on, off]`; the unsupported-key message lists `color, width, align and dash`.
4. Instance overrides merge `stroke` per key: `{stroke:{dash:[4,2]}}` on a uniform master stroke is accepted, on a per-side master width rejected; `dash:[]` removes the dash, also through `update_node` `merge:true` and OCD `@set` (a merge patch deletes a `null`, so `dash:null` only works from a replacing write).
5. The scene carries `stroke.dash` only when authored and not `[]`; a scene without dash serializes byte-identically to before, and bounds/insets are equal to the solid stroke.
6. `fagent-paint-core` scene validation rejects a dash that is not two finite positive numbers, or that comes with per-side widths/colors (`SCENE_INVALID`); a raw scene `dash:[]` is solid.
7. Vello paints dashes inside the solid ring's outline: no pixel is more opaque than the solid stroke; the first dash starts at the end of the top-left corner (`x0 + r_tl` on the top edge) and runs clockwise; coverage is about `on / (on + off)`; corners whose centreline radius is below half the width stay sharp, and that choice and the dash positions do not depend on the device scale (only the 2-device-px overshoot does); a dash at least as long as the centreline draws the solid ring; a pattern finer than 2 device px per period (or more than 4096 periods) draws a solid ring at reduced alpha; per-side widths in a raw scene draw solid.
8. Interaction states keep the dash in the rendered state scene; `@set n stroke.dash=4,2` and a JSON `stroke={…,"dash":[4,2]}` compile in OCD.
9. The HTML preview uses `border-style: dashed`; Chromium export, the Canvas2D fallback and `?scene=server` draw solid; SVG export still omits strokes (`SVG_STROKE_NOT_EXPORTED`). Capabilities and the props catalog state this.

## Decisions

Decided while the user was away (orchestrator acting for the user, 2026-11-30); open to revision.

| # | Chosen | Alternative |
| --- | --- | --- |
| 1 | `dash: [on, off]`: exactly 2 literal numbers, `0 < v <= 10000` px, no tokens | Even-length list up to 8 (SVG `stroke-dasharray`) |
| 2 | No `dashOffset` (possible follow-up) | `dashOffset` modulo the period |
| 3 | Uniform width and color required, else `VALIDATION_FAILED` at `stroke.dash` | Per-side colors through the wedge clips of `sides()` |
| 4 | Phase: clockwise from the end of the top-left corner arc, pattern on the centreline (SVG `<rect>` convention); the last dash may be cut where it meets the start | CSS-like symmetric fitting at corners |
| 5 | Dashed centreline stroked to a fill, drawn through a clip to the existing ring (ring edges and radii stay exact; butt ends make dash ends radial on corners) | Plain dashed kurbo stroke without a clip |
| 6 | No scene/renderer version bump (`scene-3`/`web-4` stay): the field is optional and skipped when absent, so existing scenes are byte-identical; no stored design contains `dash` yet; cache identities hash the input scene and the executable/WASM content | Bump to `scene-4`/`web-5` |
| 7 | Chromium export, Canvas2D/Konva fallback and `?scene=server` draw solid; documented, no diagnostic | A `STROKE_DASH_SOLID` diagnostic on Chromium jobs |
| 8 | HTML preview: `border-style: dashed` (CSS dash lengths, approximate) | Keep solid |
| 9 | OCD grammar unchanged: positional `stroke=c,w,a` stays 3 fields; use JSON `stroke={…}` or `@set n stroke.dash=4,2`; `ocd.md` untouched (byte cap) | A fourth positional field |
| 10 | `dash: []` is a solid stroke in every validator and the scene build (no scene `dash`), like SVG `stroke-dasharray: none`; it is how an override clears a master dash through merge writes. Decided while the user was away (review round 1, 2026-11-30); open to revision | `dash: null` only (deleted by merge patches, so merge writes cannot clear a dash) |

## Verify

```
cargo test -p fagent-scene-input -p fagent-layout -p fagent-paint-core
cargo test -p fagent-paint-vello --features export
cargo test -p fagent-storage --test stroke_props --test instance_schemes
cargo test -p fagent-server --lib ocd ; cargo test -p fagent-server --lib capabilities
cargo test -p fagent-server --test states_render --test stroke_context --test instance_overrides
cargo test -p fagent-engine-wasm ; cargo check -p fagent-paint-vello --features gpu
cargo clippy -p <touched crates> --all-targets -- -D warnings ; cargo fmt --all --check
web/: npm test && npm run typecheck ; root: npm run check:renderer && npm run test:renderer && npm run test:pipeline
scripts/check-public-content.sh
```

Compare any failure with a base checkout of `main`.

## Outputs

Code and tests on `feat/dashed-strokes`, the docs listed in "Owned scope", the Task 46 FB-39 row pointing here, a `docs/agents/LOG.md` entry, and a "Result" section below.

## Result

- All AC met. `stroke.dash` is validated in `scene-input` (`validate/stroke.rs`), carried by `StrokeInput`/`SceneStroke` (`SceneStroke::uniform_dash`, `valid_dash` shared by layout, `paint-core` and `paint-vello`), drawn by the new `crates/paint-vello/src/dash.rs`, kept by interaction states (`jobs/states.rs`) and previewed as `border-style: dashed`.
- Decision 6 confirmed: `docs/ARCHITECTURE.md` and `docs/VIEWER.md` state no version-bump rule; the viewer cache keys include the WASM content fingerprint (`docs/VIEWER-PROGRESSIVE-CACHE.md`), the `vello` export identity hashes the executable, and additive props kept `scene-3`/`web-4` before (`docs/PAINT-PROPERTIES-REPORT.md`). No bump.
- Deviations from the plan: an override merges `stroke` keys as given (`instance_paint.rs` keeps `null`), so `dash: null` is validated as "no dash" instead of being removed by the merge; `author-frame.md` gets no dash line and the capabilities/catalog texts are short, because the discovery workflow is capped at 105,000 B (now 104,869 B); the state test is a unit test in `jobs/states.rs` (the `states_render` fixture uses per-side widths); the LOD period count uses the centreline rect's perimeter.
- Engine WASM grows by about 3 KB brotli (1,302,144 → 1,305,171 B). One extra clip layer per dashed node (not counted in `EncodeStats.layers`, like per-side colors).
- Open: `dashOffset`, per-side dashed colors, dashes in Chromium export/Canvas2D (by design); `npm --prefix web run test:engine` times out waiting for "Scene r7" on this branch and on the base alike.
- Review round 1 (2026-11-30): `dash: []` is solid (Decision 10) in `scene-input`, layout, `paint-core`, state scenes and docs; centreline corners and dash positions depend on the width only, not the device scale; all three validators check lengths as `f32` (`fagent_layout::valid_dash`); a dash covering the whole loop draws the solid ring (kurbo left a hole at a rounded start corner).
- Review round 2 (2026-11-30): a ring without a hole (box under twice the inside width) draws the solid square; the HTML preview treats `dash: []` as solid. Left as is: OCD `@set n stroke=c,w,a` replaces the whole stroke and so drops a dash, as `ocd.md` documents for every `@set` value; colours must match as resolved strings (`#000` and `#000000` count as different), the same in layout.
