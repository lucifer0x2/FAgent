# Vectors against exact coverage and Chromium

Compares, for the 14 icons of `crates/vector/fixtures` at 24 px and scales 1 and 2:

- the PNG export (`paint-vello-export`, the server's `vello` backend) with exact coverage, which is
  Chromium's picture supersampled 16×16, and Chromium's own picture with it as well;
- the SVG export (`scene_to_svg`) in Chromium with the same path data as plain SVG, and the PNG with
  exact coverage of the exported file: all icons in one frame, and each icon alone;
- the PNG with exact coverage of the exported file for one picture per rule: fill rule, placement,
  caps, joins, dashes, dots, group opacity, gradients.

The limits are those of AC 4 and AC 7 of `tasks/61-vector-node.md`, per icon: at most 3 % of its box
off by more than 8/255 from exact coverage, ink within 1 %, and never worse than Chromium. The
exported SVG may differ from the original in Chromium by 8 % (1x) or 5 % (2x) and 2 % ink, because
Chromium rounds edges by where they lie. `pictures.mjs` has the comparison;
`web/tests/vector-scenes.mjs` uses it for the HTML preview.

**Last run (2026-12-28, Chromium 156.0.8078.4).** Everything is within the limits. See "Results" in
the task for the numbers.

```sh
node spikes/vector-parity/run.mjs          # exits with 2 when something is over a limit
node spikes/vector-parity/run.mjs --keep   # leaves scenes, PNGs and SVGs in the temporary folder
```

`session.mjs` checks the whole way instead (AC 7 of phase 2): one MCP session on a real server draws
the 14 icons with OCD, looks at them with `preview`, renders, inspects, exports and reads them back.
A `vello` server draws all of them; a `chromium` server says `VECTOR_NOT_DRAWN` once in every place
that hands out a picture. It needs the built server (`cargo build -p fagent-server`), and for
`chromium` also `cargo build -p fagent-layout` and `npm run build:renderer`; data root and port are
temporary.

```sh
node spikes/vector-parity/session.mjs vello
node spikes/vector-parity/session.mjs chromium   # --keep leaves the PNG and the SVG
```

`files.mjs` checks SVG files (AC 1 of phase 4): a real `vello` server draws the 14 files of
`crates/server/src/vector/fixtures` and those of `own-files.mjs` from its inbox with `svg=<file>`, one
batch for all. Their PNG exports at scales 1 and 2 are compared with exact coverage of the **original
file**, under the limits of AC 4 above; the exported SVG is compared with it as well, both exact. The
own files have what Google's icons do not: every cap and join, dashes, each kind of transform, colors,
opacities, even-odd, polygons, rounded rectangles, `style`, dots, and what drawing programs write
around a picture: a clip that cuts nothing off, notes of Inkscape, a `<!DOCTYPE>`. It needs the built
server and Playwright's Chromium; data root and port are temporary.

```sh
node spikes/vector-parity/files.mjs          # half a minute; exits with 2 when something is over a limit
node spikes/vector-parity/files.mjs --keep   # leaves the PNGs and SVGs in the temporary folder
```

The 14 files are drawn with `fill=#000000`, as a browser does: they give no color, and a vector then
has that of text. In two cases Chromium is not exact however finely it is sampled: `dot-stroke-only`
and `dot-two-colors` are compared with what the standard asks for, because Chromium leaves a hole in a
stroke that is wider than its circle, and files with one opacity around everything are drawn without it and faded by
arithmetic, because Chromium rounds such a layer by a level of 255. The run also hands over three files
that would become another picture, two with an `opacity` and one with a clip that cuts a stroke, and
checks that they are refused.

**Last run (2026-12-28, Chromium 156.0.8078.4).** 67 of 75 files are within the limits: at most 2.2 % off
and 0.8 % ink. The exported SVG equals the original (at most 0.6 % ink). 8 are over a limit:

| Over a limit | By how much | Cause |
| --- | --- | --- |
| `palette-twotone`, `savings-twotone` | 8.0 % and 5.2 % off at 1x, 4.5 % and 2.5 % at 2x | Two shapes share an edge, and each covers its part of a pixel there. Blended one after the other they leave too little. Exact coverage of each shape blended the same way is 8.7 % and 5.0 % off, Chromium 13.7 % and 5.7 % |
| `home-twotone` | 1.4 % off, Chromium 0.3 % | The same |
| `stroke-defaults`; `opacity-of-each-paint`, `opacity-fill-and-stroke` | Ink 1.6 %; 0.7 % off, Chromium 0 % (1x only) | Inside a corner the outline of a stroke overlaps itself, and Vello counts that part of a pixel twice |
| `star-evenodd` | Ink 1.7 % (1x only) | Edges that cross inside one pixel are counted the same way |
| `dash-round` | Ink -1.1 % (1x only) | At a tolerance of 0.08 px the lines of a cap with a radius of 1 px enclose 1.1 % less than it |

`KNOWN` in `files.mjs` has these causes, so that the run names anything else `NEW`; they count as over
all the same. The user accepted the three two-tone icons as they are on 2026-12-28.

`run.mjs` needs `node_modules`, Playwright's Chromium in `.runtime/browsers` (or
`PLAYWRIGHT_BROWSERS_PATH`) and a Rust toolchain; it starts no server. The hashes in
`crates/paint-vello/src/vector_tests.rs` pin the pictures of the last run: when they change, run this
again and compare the numbers with the ones above before pinning new ones.
