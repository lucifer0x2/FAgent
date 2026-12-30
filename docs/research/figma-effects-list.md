# Effects that Figma has and FAgent lacks

**Date:** 2026-12-28. **Kind:** a list to choose from; nothing is decided, built or tried. It continues the
[visual effects gap report](visual-effects-gap.md) of 2026-11-30, which explains the most useful ones in detail. The
effect model has not grown since, except for multiple strokes ([task 55](../../tasks/55-multiple-strokes.md)); it is the
same on `main` and `feat/native-desktop`.

**Engine:** *V* Vello 0.4.0 can draw it already; *M* mostly scene and tool changes; *O* needs a shader, an offscreen
pass or baked pixels of our own. Size, use and order are judgements; no data on use was found.

| # | Effect | In Figma | FAgent | Engine | Size | Use | Task |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Gradient or image fill, shadow, outline on text | Fills, strokes and effects on text | Missing | V | M | Common | – |
| 2 | Image fill on boxes, tiles included | An image as a fill: fill, fit, crop, tile | Partial | V | M | Common | – |
| 3 | Layer blur | Blurs the layer | Missing | V | M | Sometimes | – |
| 4 | Background blur | Blurs what is behind | Missing | O | M–L | Common | 40, phase 1 |
| 5 | Angular gradient | Colours sweep round a centre | Missing | V (feature is off) | S | Sometimes | – |
| 6 | Layer blend modes | 19 modes | Missing | V, except one | S–M | Sometimes | – |
| 7 | Gradient or image stroke | Any paint on a stroke | Missing | V | S–M | Sometimes | – |
| 8 | OpenType features, variable axes | Tabular figures, sets, width, slant | Missing | M | M | Sometimes | – |
| 9 | Vector shapes, icons, ellipse, arc, line, arrow | Editable paths with caps, joins, miter | Missing | V | L | Common | 60, phase 4 (icons) |
| 10 | Multiple fills, opacity and blend per fill | Stacked paints | Missing | V | M–L | Sometimes | – |
| 11 | Masks | Alpha, vector, luminance | Missing | V, with a workaround | M | Sometimes | – |
| 12 | Rotation, flip | Rotates or mirrors a layer | Partial | V | L | Sometimes | – |
| 13 | Corner smoothing | "Squircle" corners, 0–100 % | Missing | M | M | Sometimes | – |
| 14 | Underline options | Dotted, wavy, thickness, offset, colour, skip ink | Partial | M | S–M | Rare | – |
| 15 | Dash caps, longer patterns | Round and square caps, own lists | Partial | V | S | Rare | – |
| 16 | Shadow options | Blend mode; show behind transparent areas | Partial | V | S–M | Rare | – |
| 17 | Image adjustments | 7 sliders, exposure to shadows | Missing | O (bake on the CPU) | M | Sometimes | – |
| 18 | Noise | Grain in one, two or many colours | Missing | O (tile) | M | Rare | – |
| 19 | Free gradient handles, diamond gradient | Any start and end, rotated radial, diamond | Partial | V; diamond by 4 clips | S–M | Rare | – |
| 20 | Progressive blur | Blur grows along a line | Missing | O | L | Sometimes | – |
| 21 | Glass | Refraction, depth, dispersion, light, frost, splay | Missing | O | L | Sometimes | 40, phases 2–3 |
| 22 | Motion on the canvas | Timeline and keyframes | Partial | V | L | Sometimes | – |
| 23 | Boolean operations | Union, subtract, intersect, exclude | Missing | M, after 9 | M–L | Rare | – |
| 24 | Pattern fill | Another layer repeated as a fill | Missing | O (render to a tile) | M–L | Rare | – |
| 25 | Display P3 colour | Wide-gamut files and export | Missing | O | L | Rare | – |
| 26 | 3D transform, perspective | X, Y, Z rotation, depth (beta) | Missing | O | L | Rare | – |
| 27 | Shader fills and effects | Mesh gradient, halftone, dither, bloom, own code | Missing | O | L | Rare | – |
| 28 | Video or GIF fill | A moving image as a fill | Missing | O (upload of frames) | L | Rare | – |
| 29 | Texture | Roughens edges | Missing | O | L | Rare | – |
| 30 | Text on a path | Text follows a vector | Missing | V, after 9 | M | Rare | – |
| 31 | Brush, dynamic and variable-width strokes | Hand-drawn or tapered strokes | Missing | M or O, after 9 | L | Rare | – |
| 32 | Linear and radial repeat | Live copies in a line or ring | Missing | M | M | Rare | – |

**There already:** solid, linear and radial fills; outer and inner shadows with spread, up to 8; multiple strokes;
strokes per side; stroke align; simple dashes; radius per corner; group opacity; clip; image fit, contain, cover, crop.

## Evidence

Everything a scene node can paint is in `crates/layout/src/model.rs:140-175`: no blend, blur, mask, transform or smoothing.
The painter offers clip, opacity and filter layers only (`crates/paint-vello/src/painter.rs:48-59`).
H is `https://help.figma.com/hc/en-us/articles/`, D is `https://developers.figma.com/docs/plugins/`.

1. H`360039956434`. Refused in `crates/scene-input/src/validate/paint.rs:68` and `validate/prop_keys.rs:40`. Text goes to
   the strip threads only with a solid colour (`vendor/vello_gpu/src/scene.rs:588`), so gradient text takes the slower way.
2. H`360040028034`, D`api/Paint/`. Only `image` nodes hold images, without tiles (`crates/paint-vello/src/image.rs:55-56`).
3. H`360041488473`, D`api/Effect/`. The Gaussian filter layer draws shadows already (`crates/paint-vello/src/shadow.rs`).
4. As 3. Vello has no input for the backdrop. Drawing the backdrop again in a blurred layer may do; not tried.
5. H`34208860210199`. `crates/layout/src/model/fill.rs:49-61` has linear and radial; the feature `gradient_sweep` is off
   (`vendor/vello_gpu/src/scene.rs:1431`).
6. H`360040667874`, D`api/BlendMode/`. `push_blend_layer` exists (`scene.rs:1149`); "plus darker" has no mode in Vello.
7. H`360049283914`. Colours have to be solid (`crates/layout/src/model/stroke.rs:116`).
8. H`360039956634`. Only `liga` and `clig` are switched, by letter spacing (`crates/text/src/shaping.rs`).
9. H`360040450133`, H`360049283914`. Seven node kinds, none a vector. Do the fix for vanishing paths first
   ([vello-gpu-next.md](vello-gpu-next.md)).
10. H`360041003694`, D`api/Paint/`. One paint per node (`crates/layout/src/model/fill.rs:7-10`).
11. H`360040450253`. Mask layers panic in `vello_gpu` (`scene.rs:1069-1071`), `vello_cpu` has them. A `DestIn` layer may
    do; not tried.
12. H`360039956914`. Rotation is only an animation key (`crates/scene-input/src/animation_catalog.rs:51`). Bounds, hit tests and
    culling are the work.
13. H`360050986854`. Corners are circular (`crates/paint-vello/src/geometry.rs`).
14. H`360039956634`. Underline and line-through only (`crates/layout/src/text_lines.rs:11`).
15. H`360049283914`. One pair of on and off, butt caps (`crates/paint-vello/src/dash.rs:64-65`).
16. H`360041488473`. The part under the box is always cut (`crates/paint-vello/src/shadow.rs:205-207`).
17. H`360041098433`. Vello's colour matrix is not implemented. Adjusted pixels made on the CPU serve board and export alike.
18. H`360041488473`. Turbulence is not implemented; a made tile and 6 would do.
19. H`34208860210199`. Linear takes an angle, radial a centre and radii without rotation.
20. H`360041488473` (beta). Vello's blur has one deviation per axis.
21. As 20. Task 40 has no depth and no splay.
22. Figma Motion (beta). Our animations play in the HTML preview only (`crates/server/src/capabilities.rs:52`).
23. H`360039957534`. 24. H`31616030150167` (beta). 25. H`360039825114`.
26. H`44568893374999`. Vello's transforms are affine. The gap report rejected 3D; Figma has shipped it as a beta since.
27. H`41409034424215`. Export would need a twin for the CPU.
28. H`360040028034`. 29. H`360041488473`. 30. H`360039956434`. 31. H`31440438150935`. 32. H`31440427042839`.

**Limits.** Every new effect needs a message where it is not drawn: Chromium export and Canvas2D are frozen, SVG export leaves
out strokes and shadows. The pages of Figma for 17 and 25 were read as search summaries only, and whether shaders are still a
beta is unclear.
