# Task 57 — Export frames above 16 Mpx (FB-49, FB-13)

**Priority (orchestrator, 2026-11-30):** item 7 of the [Task 46](46-feedback-phase4-feature-backlog.md) feature backlog (FB-49), packaged 2026-11-30.
**Status:** Implemented on feat/agent-feedback-backlog (lead review pending). Decisions below were decided by the lead; open to revision.
**Owned scope:** `crates/paint-core/src/{api.rs,validation.rs,encode.rs,lib.rs}`, `tests/png_bands.rs`; `crates/paint-vello/src/export.rs`, new `export_bands.rs` and `export_band_tests.rs` (not `encode.rs`, `cull.rs`, `text.rs` or `export_tests.rs`); `crates/server/src/jobs/{png.rs,painter.rs,export.rs,input.rs,input_tests.rs,runner.rs}`, `schemas/{export.rs,render.rs}`, `tests/budget_errors.rs`; `docs/SERVER.md`, `docs/ARCHITECTURE.md`, `docs/PURE-RUST-EXPORT.md`, `tasks/46`, `docs/agents/LOG.md`.
**Workspace:** branch `feat/agent-feedback-backlog` from `main`; one PR with the other Task 46 items. The lead commits and pushes.
**Authority:** code, tests and docs on the branch; temporary data roots only; no new dependency (`png` 0.18.1 is already a `fagent-paint-core` dependency); no discovery cap raised.

## Goal

Agents asked for frames above the 16,000,000 px budget (a 1440×6000 page at 2x is 34.56 Mpx). `export_nodes` PNGs on the `vello` backend now hold up to 64,000,000 device px (any frame inside the layout budget at 2x), with memory bounded by row bands and a streaming PNG encoder; everything up to 16 Mpx is byte-identical.

## Design

- Up to 16 Mpx with both sides ≤ 65,535: today's single pass and `encode_png` (cache identity, parity worker and Task 53's "export PNG byte-identical" rule hold).
- Above: full-width row bands keeping about 4 Mpx each (rows a multiple of 4, vello's tile height); one `RenderContext` per band, camera `translate(0, -top) * scale`, `EncodeOptions.viewport` = the band (conservative culling). Rows are unpremultiplied and written through a `png` `StreamWriter` into a byte-capped buffer (cap = what remains of the 48 MiB job). Width stays ≤ 65,535 (u16); height is no longer u16-limited.
- Blurred shadows: `vello_cpu` sizes a filter layer's pixmap from the shape's bounding box clipped to the target and blurs through a decimation pyramid aligned to that pixmap. Clipped by a band edge, the pyramid is aligned differently and the blur drifts by a few levels (measured: 5/255 on thousands of pixels with an overlap of 3 sigma). So each band grows to hold every blurred shadow whose reach touches its kept rows whole, as in one pass, up to 16 Mpx per band; past that it falls back to an overlap of `ceil(1.5 × max blur × scale) + 4` rows (that drift accepted). Code: `crates/paint-vello/src/export_bands.rs`.
- Memory: one band (≤ 16 Mpx, usually ~4 Mpx) plus vello internals plus ≤ 48 MiB of output, never more than today's 16 Mpx single pass.
- `render_frame` stays at 16 Mpx (PNG kept in 32 job records; budget shared with `check_viewport` and `get_design_context` viewports). Larger output goes through `export_nodes` on the root frame. Chromium stays at 16 Mpx (`docs/REJECTED-APPROACHES.md`: no new Chromium features).

## Decisions

Decided by the lead; open to revision.

| Question | Chosen | Alternative |
| --- | --- | --- |
| How | Row bands and a streaming PNG | Automatic downscale to 16 Mpx reporting the actual scale (never yields > 16 Mpx; `PIXEL_BUDGET.maxScale` from Task 43 already gets that in one retry; the file name would say "@2x" for another scale). A single 64 Mpx pass (peak > 512 MiB, still u16 height) |
| Budget | 64,000,000 px per `vello` export PNG; ≤ 16 Mpx keeps the single pass and its bytes; width ≤ 65,535 | 16 Mpx everywhere |
| Other surfaces | `render_frame`, `get_design_context` viewports, scene-input `check_viewport` and the layout CSS-px budget stay at 16M | Raise them too (job records and inline images grow 4×) |
| Chromium | Keeps 16M; `maxPixels` reports the active budget | Tile in the worker (rejected approach) |
| Bytes | 48 MiB per export job unchanged; the banded encoder stops at the remaining bytes with today's message | A separate per-file cap |
| PNG settings | Those of `encode_png` (RGBA8, sRGB chunk, default compression) | `Compression::Fast` on the banded path |
| Shadows at seams (changed during implementation; the plan had the overlap only) | A band holds its blurred shadows whole up to 16 Mpx, else the blur overlap | Overlap only (5/255 drift on every blurred shadow crossing a seam) |

## AC

1. Native export of a 1440×6000 frame at scale 2 is ready: 2880×12000 PNG, meta scale 2, decodes, every row (band seams included) has the expected solid fill.
2. 2100×2100 at scale 4 on native fails `PIXEL_BUDGET` with `maxPixels` 64000000, `requestedPixels` 70560000, `maxScale` 3.8.
3. `render_frame` errors unchanged (1440×6000@2 → `maxPixels` 16000000, `maxScale` 1.36; hug-root `maxHeight` 11111).
4. Chromium export budget stays 16,000,000 (`Painter::export_limits`); `png::decode` keeps its 16M check.
5. Banded output equals the single pass (forced small bands) on a scene with fills, radii, strokes, text, an image, gradients, opacity groups, clips and blurred drop/inner shadows crossing seams (target 0; actual in Result).
6. Any surface ≤ 16 Mpx: `render_png` bytes == `encode_png(render())`; existing SHA tests unchanged.
7. A 100×70,000 device-px surface (height > u16) renders; width 65,536 fails `PIXEL_BUDGET`.
8. Band rows fit the band budget (unit test); cancellation is checked between bands (`CANCELLED` at every check); byte cap hit → `PIXEL_BUDGET` "Export files exceed 48 MiB…".
9. `tools/list` and `discovery_workflow` bytes do not grow; the export description states 64,000,000 and 16,000,000 (chromium).
10. Release run: a 64 Mpx export finishes well inside the 45 s job timeout; time recorded in `docs/PURE-RUST-EXPORT.md`.

## Verify

```
cargo test -p fagent-paint-core
cargo test -p fagent-paint-vello --features export
cargo test --release -p fagent-paint-vello --features export large_export -- --ignored --nocapture
cargo test -p fagent-server --lib jobs::
cargo test -p fagent-server --test budget_errors --test tools_budget --test discovery_workflow -- --nocapture
cargo clippy -p fagent-paint-core -p fagent-server --all-targets --no-deps -- -D warnings
cargo clippy -p fagent-paint-vello --features export --all-targets --no-deps -- -D warnings -A clippy::needless_range_loop  # baseline lint at groups.rs:138, also on main
cargo fmt --all --check; scripts/check-public-content.sh
```

No web or parity change: the viewer is untouched and ≤ 16 Mpx bytes are identical.

## Out of scope

`render_frame`/viewports above 16 Mpx; raising the layout CSS-px budget; widths > 65,535 device px; column tiling; Chromium/Canvas2D; a downscale mode; the 48 MiB job and export-store budgets (Task 48); exporting non-authored breakpoint sizes.

## Result

Implemented 2026-11-30 (lead review pending).

- `RenderOptions.max_pixels` (default 16,000,000) replaces the literal in `validate`; `encode_png_bands` streams premultiplied rows through a byte-capped `StreamWriter` (`PIXEL_BUDGET` `PNG_BYTES_EXCEEDED` past the cap); `encode_png` bytes unchanged.
- `fagent_paint_vello::export::render_png` (single pass ≤ 16 Mpx, else bands) and `EncodedPng`; `render` keeps its signature and output. `opacity_layers` of a banded export is the most any band pushed.
- Server: `Painter::export_limits` (64M native, 16M Chromium) and `Limits::FRAME`; `check_pixels`/`max_scale`/`pixel_budget`/`explain` take the budget; an export passes the bytes left in its job to the encoder and maps `PNG_BYTES_EXCEEDED` to the existing 48 MiB error.
- Descriptions: export "Max 64,000,000 px per PNG (16,000,000 on chromium);" (+25 B); render_frame "Poll using jobId; pass waitMs (0–10000, default 0)" → "Pass waitMs (default 0)" (−29 B). `tools/list` 32,407 → 32,403 B, discovery workflow 104,992 → 104,988 B.
- Seams (AC 5): on the test scene at 2x (240×600) with band heights 80–520 rows, at most 2/255 on 9 antialiased edge pixels of 144,000 when bands hold blurred shadows whole (float rounding of translated outlines and glyphs, not 0); with the overlap only, 5/255 on 3,558 pixels. The test asserts ≤ 2/255 on ≤ 16 pixels.
- Release (AC 10): a 4000×16000 export of 2,003 nodes in 2.33–2.46 s, 9,527,159 B PNG, peak RSS 131 MiB ([PURE-RUST-EXPORT.md](../docs/PURE-RUST-EXPORT.md#task-57--exports-above-16-mpx)). Server AC 1: the 2880×12000 export is ready and every row decodes to the expected fill.
- Verify: every command above passes. `cargo clippy -p fagent-paint-vello` needs `-A clippy::needless_range_loop` for a lint at `groups.rs:138` that also fails on `main` with the current clippy (not owned here).
- Review round 1: a fallback band (rows plus both overlaps) never passes the 16 Mpx span; when not even one strip fits (very wide target, very large blur) the export fails `PIXEL_BUDGET` before drawing. Side limits: `png::Budget` (`FRAME`: 16M, both sides ≤ 65,535; `EXPORT`: 64M, width ≤ 65,535) drives `check_pixels`/`explain`/`max_scale`, so a too-long side gets `maxSide` and a `maxScale` that fits; frames keep one pass (enqueue still checks the area only, sides fail at paint). The banded PNG buffer reserves at most its byte cap.
- Review round 2: the plan also fails `PIXEL_BUDGET` (same blur message) when its bands would draw more than 4× the target's pixels, overlaps included (a wide target whose fallback bands keep one strip each); shadows on hidden nodes or with an empty source rectangle add no overlap and no band growth.
- Open: AC 5's target 0 is not met (2/255 on edge pixels); a band wider than 16 Mpx falls back to the overlap and its seams drift by up to 5/255 under blurred shadows; Chromium and `render_frame` stay at 16 Mpx by decision.
