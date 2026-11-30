# Native desktop app (Task 47)

Status: phase 0 (technology decision and spike) done; the app itself (`crates/desktop`,
binary `fagent-desktop`) is not built yet. The full design, cases C0–C5 and acceptance
criteria are in [`tasks/47-native-desktop-app.md`](../tasks/47-native-desktop-app.md).
Modes, settings, security notes and build/run instructions are added here in phase 5.

## Toolkit decision

**egui 0.37** through `egui-winit` + `egui-wgpu` on our own `winit 0.30` event loop (not
`eframe`), with `vello_gpu` drawing the board into a texture on the same wgpu device.
The spike below confirmed it: gate 1 passes on the three headless views and at Fit in the
window, with one marginal failure in a window view at 0.74 device scale (see "Gate
results"); tabs, cameras and the hide/show/quit paths pass; IME and tray clicks still need
a manual check. egui failed neither gate 2 nor gate 3, so the Slint fallback was not run.

Why egui: `egui-wgpu 0.37` resolves to the workspace's `wgpu =30.0.2` (one wgpu in the
tree), so Vello and the UI share one `Device`/`Queue` and the board is never copied
through the CPU; our own event loop controls hide-on-close, surface release and (later)
single instance; pure Rust, MIT/Apache, AccessKit, IME events from winit.

| Option | Verdict |
| --- | --- |
| egui 0.37 (`egui-winit` + `egui-wgpu`) | **Chosen.** Same wgpu major, own event loop, MIT/Apache. |
| Slint 1.19 (`unstable-wgpu-30`) | Fallback only. Its wgpu API is unstable across minors (pin `~1.19`); GPL-3 or royalty-free with attribution, against this MIT/Apache repo. |
| iced 0.14 | Eliminated: wgpu 27; 0.15 still in development. |
| gpui | Eliminated: not wgpu; crates.io release lags Zed by about 11 months; Windows unclear. |
| Xilem/Masonry, Dioxus Native | Eliminated: alpha. |
| Tauri 2 | Eliminated: webview with JSON/IPC instead of an in-process engine; WebGPU in WKWebView uncertain; WebKitGTK weak on Linux. |

`docs/REJECTED-APPROACHES.md` rejects `vello_gpu` **for server export** (determinism,
readback cost). Drawing a native window with `vello_gpu` is a different use and is not
covered by that entry; export stays on `vello_cpu`.

## Spike (phase 0b): `spikes/desktop-shell`

A winit window with egui and the engine's `Model` → `draw` → `vello_gpu` path, using only
the public native API of `fagent-engine-wasm` and `fagent-paint-vello` (`gpu`). `View` is
built with `..Default::default()` so engine fields added later keep their defaults.

- `gpu.rs`: one instance/adapter/device/queue, native backends only (Metal, Vulkan, DX12).
- `vello_target.rs`: the renderer bridge; `draw` into a `vello_gpu::Scene`, rendered into
  an `Rgba8Unorm` texture that egui samples as a native texture; readback for parity.
- `render.rs`: per frame, the board (only when tab, camera or canvas size changed), then
  egui into the surface. `tabs.rs`: tabs with their own `Model` and camera.
- `app.rs`: the winit handler; `hide` / `show` / `quit` are the only paths for the close
  button, the tray menu and the self-test. `tray.rs`, `session.rs`, `ime_log.rs`, `ui.rs`.
- `platform/`: `cfg(target_os)` code only (macOS `Accessory` activation policy while hidden).
- Fixture: the engine's `paint_bench` port of `web/tests/engine-load-fixture.mjs`, read
  through `#[path]` (224 screens + 5 masters = 229 root frames, 31,330 scene nodes, four
  bundled fonts, one image). Synthetic content only. The `#[path]` reuse is spike-only (it
  reads a Task 52 path); the phase 3 app gets its own generator or a shared dev-fixture
  crate after Task 52 merges.

Run (from `<repo root>`; evidence images go to a directory outside the repository):

```sh
cargo build -p fagent-desktop-shell --release
target/release/desktop-shell --parity --runs 60 --out "$TMPDIR/desktop-spike"   # gates 1 and 4
export FAGENT_DESKTOP_CONFIG_DIR="$TMPDIR/desktop-spike/config"   # never the real config dir
target/release/desktop-shell --self-test --pause-ms 4000   # gates 2–4 (scripted; refuses without the variable)
target/release/desktop-shell                               # by hand, same variable
```

### Gate results (Apple M5, Metal, macOS, 2026-11-30)

| Gate | Result | Evidence |
| --- | --- | --- |
| 1. `vello_gpu` on Metal draws the 229-frame board into a texture egui shows; matches `vello_cpu` | **Pass on the three headless views and at Fit in the window; one window view at 0.74 device scale failed marginally (0.5046%, translucent shadow pixels only)** | Headless (`--parity`, 2880 × 1800, DPR 2), straight RGBA8, a pixel fails when a channel differs by > 8, a view passes below 0.5% (the `spikes/native-paint-parity` gate): Fit 0.0007% (max 76), 100% 0.0000% (max 4), 37% 0.4511% (max 85). Composited over white: 0.0000% in every view (max 4–5). In the window (`--self-test`, the texture egui samples, read back, 2466 × 1659): 0.03–0.07% at Fit; 0.5046% (fail) in one run whose restored session left the camera at 74% (device scale 0.74). |
| 2. Two tabs with independent cameras; Vietnamese Telex in a text field | Tabs **pass**; IME **needs a manual check** | Self-test: tab switch plus a probe camera, hide, show; active tab and both cameras equal, `compute` delta 0. IME: the screen was locked during the run, so no input could be driven; the input path (winit `Ime` events into egui's `TextEdit`) is built and every `Ime::Preedit` / `Ime::Commit` is printed to stderr and shown in the "IME events" panel. |
| 3. Close hides, process keeps running, tray reopens the same tab and camera, Quit exits | Code paths **pass**; tray clicks **need a manual check** | Self-test through the same `hide` / `show` / `quit` the close button and tray use: window invisible, surface released, board target shrunk to 1 × 1, loop alive while hidden, same tab/cameras after show without recompute, Quit saves the session (restored and compared on the next launch: pass). The menu-bar item itself was not clicked (screen locked). |
| 4. Numbers | Measured | See below. |
| 5. `cargo check` for `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` | **Not verified** | Only `aarch64-apple-darwin` and `wasm32-unknown-unknown` targets are installed; none were added. |

Every straight-RGBA miss above 8 comes from pixels whose alpha is below 128 in both images
(at 37% all 23,384 of them): the viewer backdrop's soft drop shadow on the transparent
board, where unpremultiplying amplifies a one-step premultiplied difference of the blur
filter. On screen the board is composited over an opaque background, where the difference
is at most 5, but the gate (`visibleStraight` in `spikes/native-paint-parity/compare.mjs`)
has no composite-over-white rescue, so the 0.5046% window view counts as a failure. Two
limits of this check: the reference harness marks text cases `REVIEW_TEXT` rather than
`PASS`, and a whole-board fraction dilutes local differences, most at Fit, where a
few wrong frames would hide among 229.

### Numbers (gate 4)

| Measure | Value |
| --- | --- |
| Release binary (`target/release/desktop-shell`) | 26.6 MB; 22.6 MB stripped. Includes 4.1 MB of fixture fonts that the app will not embed. |
| RSS, window open, no board (`--empty`) | 85–86 MB |
| RSS, both tabs loaded and drawn (229 + 12 frames) | 395–431 MB (peak while loading 400–424 MB) |
| RSS, window hidden (surface and board target released) | 298–511 MB; unstable on macOS, re-measure in phase 5 |
| Draw at Fit (229 frames, 31,330 nodes, scale 0.023) | p50 15.9 ms, p95 17.2 ms (encode p50 8.6 ms) |
| Draw at 100% (DPR 2, first frame) | p50 7.8 ms, p95 8.4 ms (encode p50 0.9 ms) |

Draw time is CPU wall time from the start of `draw` until `device.poll(wait)` returns after
the submission (encode + `vello_gpu` render + GPU completion), 60 runs after 3 warm-ups,
2880 × 1800; no timestamp queries. The table is the quietest run; other agents were
building on the same machine during later runs (load average 11–18), which gave Fit p50
24–41 ms and 100% p50 11–19 ms. RSS is `ps -o rss`, sampled every 250 ms during held
self-test phases; Metal allocations count in RSS on Apple silicon. Closest browser
reference: `docs/VIEWER.md` "Measurements — 2026-11-30 (prepared paint cache, Task 37)",
browser table: pan at Fit draw p50 14.0 ms, at 100% 6.9 ms, on the 2026-11-26 synthetic
fixture (225 screens + 4 masters). Machine (M3 Pro),
metric (worker encode + submit during a pan, no GPU wait) and fixture differ from this
spike, so the numbers are not directly comparable.

### Dependencies added by the spike

Checked against `docs/REJECTED-APPROACHES.md`: none is listed there; `vello_gpu` is used
for a window, not for export (see above).

| Crate | Version | License | Use |
| --- | --- | --- | --- |
| `egui`, `egui-winit` (`accesskit`, `clipboard`, `wayland`, `x11`), `egui-wgpu` | =0.37.0 | MIT OR Apache-2.0 | UI, winit input, wgpu painting |
| `winit` | =0.30.13 | Apache-2.0 | Window and event loop |
| `wgpu` (`metal`, `vulkan`, `dx12`, `wgsl`) | =30.0.2 | MIT OR Apache-2.0 | Shared device (already a workspace pin) |
| `vello_gpu` (`wgpu`, `text`) | =0.4.0 | Apache-2.0 OR MIT | Already used by the browser engine |
| `vello_cpu` | =0.4.0 | Apache-2.0 OR MIT | Parity reference (already used) |
| `tray-icon` (+ `muda` 0.22.0) | =0.27.0 | MIT OR Apache-2.0 | Tray/menu-bar icon and menu |
| `directories` | =6.0.0 | MIT OR Apache-2.0 | Config dir (pulls `option-ext`, MPL-2.0) |
| `pollster` | =1.0.3 | MIT OR Apache-2.0 | Blocking adapter/device requests |
| `objc2` / `objc2-app-kit` (macOS only) | =0.6.5 / =0.3.2 | MIT / Zlib OR Apache-2.0 OR MIT | Activation policy |
| `png`, `sha2`, `serde`, `serde_json` | workspace pins | MIT OR Apache-2.0 | Evidence images, fixture |

Planned for phase 3, not added yet: `keyring` 4.2.0 (MIT OR Apache-2.0) for the OS
keychain; single instance through a lock in the config dir (for example `fs4` 1.1.0,
MIT OR Apache-2.0) or a platform crate.

Cost of egui in the tree: `epaint` brings its own text stack (`harfrust` 0.12,
`skrifa` 0.44, `vello_cpu` 0.2 for glyph rasterizing) beside ours (`harfrust` 0.15,
`vello_cpu` 0.4), plus two `objc2` majors through `winit` 0.30 and `accesskit_macos`.
egui uses its own bundled fonts, not system fonts.

### Open items for phases 2–4

- `docs/REJECTED-APPROACHES.md`: its `vello_gpu` entry says it "runs only in the browser
  viewer"; rewording it for the native window needs the user's approval (not changed).
- Phase 3: tray menu actions (status line, Copy MCP URL, MCP toggle, Settings), check that Cmd+Q
  and logout save the session (the spike saves it in `exiting`; not exercised), single instance, keychain, launch at login, the locked-root
  flow; feed our bundled fonts to egui so UI text uses the same faces; hit test and
  inspector on the existing `Model` API; `vello_cpu` fallback when no adapter is found.
- Phase 3: decide the hidden-window memory policy from phase 5 numbers (the spike only
  releases the surface and the board target).
- Phase 4 (after Task 52 PR 1 is on `main`): rebase; LOD fields in `View`; port the
  screen-based LOD threshold from `web/src/engine/lodSetting.ts`; any `engine-wasm`
  change for a native host boundary; re-run the parity gate with LOD on.
- Later port: tray on Linux needs `libappindicator` (GTK) or the `ksni` feature; check
  the spike for Linux and Windows once those targets are available.
- Manual checks still owed on macOS (see the next section).

### Manual checks (macOS)

1. Unlock the screen, then run `target/release/desktop-shell` with
   `FAGENT_DESKTOP_CONFIG_DIR` set to a temporary directory and wait for the window.
2. IME: select an enabled Vietnamese Telex input source (Apple's marks text while composing; some third-party input methods commit without marked text, which the panel also shows), click the
   "Text field (IME)" field and type `tieesng Vieetj`. While composing, the field shows
   underlined marked text and the "IME events" panel lists `preedit …` lines; after each
   word, a `commit "tiếng"` / `commit "Việt"` line appears and the code points beside the
   field read `U+0074 U+0069 U+1EBF U+006E U+0067 …` (precomposed).
3. Tray: close the window with the red button; the Dock icon disappears and the process
   keeps running (`event hidden` in the output). Pick "Open window" from the menu-bar ring
   icon: the same tab and camera come back. Pick "Quit FAgent spike": the process exits
   and `spike-session.json` appears in the config directory.
