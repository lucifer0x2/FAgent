# Vendored crates

`[patch.crates-io]` in the workspace's `Cargo.toml` replaces the published crates with these. A
workspace of its own that builds one of our crates needs that as well (`spikes/native-icc-parity`).

## `vello_gpu`

Version 0.4.0 from crates.io (upstream commit `b7e8f523b45c07a5edb806bb7241ef5afe34a882`,
`Apache-2.0 OR MIT`, licence files in the directory), without its example and lock file.

**Why.** The desktop app draws the board anew for every zoom step. Turning about 23,500 glyph
outlines into sparse strips took most of that time, all of it on the UI thread. `vello_cpu` can do
this on several threads, `vello_gpu` cannot (0.5.0 neither). See "Zoom band" in
[docs/DESKTOP.md](../docs/DESKTOP.md).

**What is different.** Most of it is for native callers that turn on the feature `multithreading`.
Without the feature, as in the web viewer, scenes are recorded the way upstream does, but for the
bounds of paths, and for the boxes and blurs that `src/boxes.rs` makes rectangles of.

| Where | What |
| --- | --- |
| `src/parallel/` | New. Batches of commands, the threads that generate their strips and those of the clips around them, and the join in recording order, with tests. |
| `src/path_run.rs` | New. `PathRun`: paths that are drawn together (a line of text), placed by whichever thread generates them. |
| `src/boxes.rs` | New. Finds the straight part of a box with round corners, and rectangles in the areas of computed blurs, and rounds what their sides cover as strips do, with tests. |
| `src/scene.rs` | Hands commands to `parallel` if there are threads. `fill_path` and `fill_blurred_rounded_rect_in` record those parts as rectangles, without strips, where they cover the same pixels. New: `set_strip_threads`, `strip_threads`, `strip_batches`, `flush`, `fill_path_run`, `coverage_bytes`, `recorded` (for tests). The paths of a run share one paint of any kind, encoded once. A recorded path knows its bounds, with and without threads. Upstream computes them later, and only for paths in layers, so for all others this is one more pass over their strips. |
| `src/render/common/scene_preparer.rs` | Refuses a scene that was not flushed. Remembers the layer size a scene needed. |
| `src/schedule/execute.rs` | With wgpu, the opaque strips and the first other ones of the target are drawn in one pass (`Backend::ONE_ROOT_PASS`), not in two. WebGL keeps upstream's order. |
| `src/schedule/round.rs`, `src/schedule/mod.rs` | `Rounds::root_draws` counts the rounds that draw into the target, for the one pass above. `texture_count` is visible to the renderer, for `layer_memory` below. |
| `src/render/wgpu/` | New: `Renderer::layer_memory` and `Renderer::release_layer_textures`. Upstream only grows layer textures, and frees them together with everything else (`reset_and_shrink`). A blend pass whose clips have no strips is left out (`passes/blend.rs`): wgpu panics for it, also upstream. New: `Renderer::create_transient_depth_texture_view`, a depth texture without memory where the GPU has such, and `Renderer::depth_memory` and `Renderer::release_depth_texture` for the one that takes its place in scenes with several passes over the target and something opaque there. Without that, a scene is drawn without depth. The last pass discards the depth. |
| `src/lib.rs`, `Cargo.toml` | The modules and the feature. The example, the development dependencies and one test that needs a font from upstream's repository are gone. |

Everything that is upstream's keeps upstream's formatting and lints; `cargo fmt` and `cargo clippy` of
the workspace do not look in here. To see the difference to upstream:

```sh
curl -sL https://static.crates.io/crates/vello_gpu/vello_gpu-0.4.0.crate | tar xz -C "$TMPDIR"
diff -ru "$TMPDIR/vello_gpu-0.4.0" vendor/vello_gpu
```

**Tests.** `cargo test --release -p vello_gpu` runs upstream's unit tests and those of `parallel`,
which compare scenes recorded with and without threads: commands, paints, strips and alphas. Those of
`boxes` compare what boxes cover with and without strips.
`cargo test -p fagent-desktop --lib strip_tests` does so for the board, and compares its pixels;
`box_tests` there compares those of boxes and blurs, and `depth_tests` those with every kind of depth
texture.

**License.** The MIT notice has to be in every copy of a program that contains the crate.
`scripts/package-engine-wasm.mjs` puts it beside the web viewer's module, and so into Docker images
and native releases. `scripts/release/third-party.mjs` puts it into the `THIRD-PARTY-LICENSES.txt` of
the packaged desktop app and server.

**Update.** Replace the directory with the new version in one commit, without its example and lock
file. Apply the difference above in the next one, set the versions in the crates that use it, and run
the tests. `vello_common`, `vello_cpu` and `glifo` have to be of the release that goes with it. That can
change exported pixels, so it is a decision of its own: 0.5.0 clips filter layers, as those of blurred
shadows are, to what can reach the view (linebender/vello#2094), and 0.4.0 does not.

**Drop.** When upstream generates strips on several threads: remove the directory and the patch,
call upstream's API in `crates/desktop/src/render/vello_target.rs`, and let `GpuPainter` in
`crates/paint-vello/src/gpu.rs` use the default `fill_outlines` or what upstream has for it.

## `vello_common`

Version 0.4.0 from crates.io (upstream commit `b7e8f523b45c07a5edb806bb7241ef5afe34a882`,
`Apache-2.0 OR MIT`, licence files in the directory), without its lock file. `vello_gpu`, `vello_cpu`
and `glifo` all use this copy, so it is also what exports and the web viewer draw with.

**Why.** A path with a nearly straight cubic could vanish as a whole, at some sizes and not at
others: its flattening divided by zero, and a path with a point that is not a number is left out.
Glyphs of OpenType fonts with cubic curves could get lost that way, on boards and in exports. Vector
nodes reach Vello as lines and never did. Upstream fixed it in linebender/vello#2104, which is in
0.5.0. That version flattens curves as this copy does, but clips filter layers in another way than
0.4.0, which can change exports.

**What is different.** The two lines of that fix, in `estimate_subdiv_simd` of `src/flatten_simd.rs`.
Ordinary shapes stay as they are: 1.2 million random boxes, ellipses and curves gave the same lines
bit for bit. Of 400,000 gentle curves on half pixels, 16 were lost before and none is now, and 2 got
other lines.

```sh
curl -sL https://static.crates.io/crates/vello_common/vello_common-0.4.0.crate | tar xz -C "$TMPDIR"
diff -ru "$TMPDIR/vello_common-0.4.0" vendor/vello_common
```

**Tests.** `cargo test --release -p fagent-paint-vello --features gpu gentle_curve` draws three such
shapes with `vello_cpu` and `vello_gpu`. `cargo test --release -p vello_common@0.4.0` runs upstream's.

**License.** Its MIT notice is the one of `vello_gpu`, which goes with the web viewer's module (above).
`web/tests/engine-package.test.mjs` fails if they ever differ.

**Drop.** With 0.5.0 of all Vello crates: remove the directory and its lines in `Cargo.toml` and
`spikes/native-icc-parity/Cargo.toml`, and keep the test.
