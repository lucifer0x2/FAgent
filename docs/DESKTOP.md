# Native desktop app (Task 47)

`fagent-desktop` (`crates/desktop`) is the FAgent viewer as a native app, with an optional MCP
server in the same process. Status (2026-12-24): phases 0–4 are built and checked on macOS, with
a shell that follows the owner's design; phase 5 (memory comparison with the browser viewer) and
the items under "Not done yet" are open. Design, cases C0–C5 and acceptance criteria:
[`tasks/47-native-desktop-app.md`](../tasks/47-native-desktop-app.md).

## Run

```sh
cargo build --release -p fagent-desktop
target/release/fagent-desktop
```

Everything is on its settings page (the gear, or Cmd/Ctrl + comma). The only option is
`--hidden`: start in the menu bar or tray without a window, as the login item does. Two
environment variables:

- `FAGENT_DATA_ROOT`: the default SQLite data root (else `~/.fagent`, as `fagent-server`).
- `FAGENT_DESKTOP_CONFIG_DIR`: another directory for settings and session. Passwords are then
  kept in memory only, never in the system keychain, and launch at login is off limits. Tests
  and measurements set both.

## Modes

| Case | Settings | What runs |
| --- | --- | --- |
| C0 first run | Local, SQLite, MCP off | One in-process `Storage`; no TCP port is open |
| C1 agents on this machine | Local, MCP on | The same `Storage` behind `127.0.0.1:<port>` (API and `/mcp`) |
| C2 another server | External server | HTTP and SSE to its URL; no storage and no port here |
| C4 PostgreSQL | Local, PostgreSQL | As C0/C1 over your database |
| C5 port taken | Local, another port | As C1 |

- **One process per SQLite root.** The app and `fagent-server` share `~/.fagent`, and SQLite's
  `.instance.lock` lets one of them open it. If a server has the root, the app says so and offers
  to connect to it; while the app has it, `fagent-server` fails with `DATA_ROOT_LOCKED`. The
  app's own MCP switch replaces running `fagent-server` on that root.
- **Changing MCP or its port** restarts the server part over the same storage: tabs stay open and
  continue from their last revision. **Changing the database or mode** closes the tabs, after a
  confirmation.
- **Apply** gets the new configuration ready beside the old one, saves the settings and the
  password, and only then switches. If any step fails, also a denied keychain or a settings file
  that cannot be written, the old connection, its tabs and the saved settings stay. An MCP port
  that does not change stays open during a switch.
- **PostgreSQL is yours to manage.** Apply opens it as `fagent-server` does (it creates the
  runtime schema when missing); only "Test connection" is read-only. Commits made by other
  servers on the same database appear when a tab reloads, not live.
- **External** servers answer only loopback hosts, so reach another machine through a port
  forward to a `127.0.0.1` URL or through its public viewer (with its password). Without live
  updates the bottom bar offers Reload. The app's own MCP address is refused, because External
  mode would close it.

## Window, tabs and tray

One tab per project, each with its own engine model, page, camera and selection. Drag or scroll
to pan, pinch or Cmd/Ctrl + scroll to zoom, click to select, double-click to zoom to a frame.
The hand tool (H, or while the space bar is held) pans without selecting; V goes back to the
select tool. `+` and `-` zoom, 0 fits the page, 1 is 100%, Escape clears the selection. The zoom
percentage opens a menu with the zooms and the level of detail, which is saved at once.
Cmd/Ctrl + W closes the tab (or hides the window), Cmd/Ctrl + comma opens settings.

The shell follows the owner's design of 2026-12-24; colors, type and card sizes are in
`src/ui/{theme,fonts,layout}.rs`. It has a light theme only. On macOS the tab bar is the window's
title bar.

- **Cards** keep a size that follows the window, never their content: what does not fit scrolls
  inside the card and stops at its ends (egui's rubber-banding is off). The inspector can be put
  away.
- **Trackpad scrolling** follows the fingers step by step: `scroll` rearranges the events, because
  egui 0.37 drops the first and last steps of a gesture and pays steps out late after a rest, and
  a list that scrolled is laid out again in the same frame. Mouse wheels keep egui's smoothing.
  Shift turns a scroll at its next step; momentum keeps the direction the fingers left with.
- **Panning** draws only what comes into view, see "How it is built"; nothing is stretched or soft.
- **Tabs** keep their width and scroll sideways when they do not fit, with any scroll over the
  strip. The tab in front comes into view when it changes, and after a close the next tab's × is
  under the pointer. Only the bar's free space moves (drag) or zooms (double click) the window:
  `platform::keep_presses` stops AppKit from dragging it by the top 32 points.
- **Inspect** copies a property's value on a click, or with Enter or Space; the rows are one Tab
  stop and the arrow keys walk them. Every tab keeps its own scroll position and whether the card
  is put away. A token or style shows its name and copies its value: colors
  as `#RRGGBB` or `#RRGGBBAA`, gradients as text.
- **Icons** are one bundled subset of Material Symbols Rounded (fill 1, weight 400, optical size
  24) with only the icons in `src/ui/icons.rs`; a new icon needs a new subset that keeps the `rclt`
  feature.
- **Layers** start closed and open one level at a time; closing a row forgets what was open below
  it. A selection on the board opens the rows around it and scrolls to it. A click on a row moves
  the camera there.
- **The selection outline** is a plain rectangle on the node's edge, as in the web viewer.
- **Pages** show all their frames, in rows in the authored order. The web viewer's packing into
  free space is off, and there is no All pages view (owner's decisions, for now).
- **Text** is in the font browsers show for the web viewer's CSS: on macOS the system's San
  Francisco, with its own spacing and optical sizes, elsewhere the bundled Noto Sans. Designs on
  the board never use a system font.
- **Copy link** gives the web viewer's address of a node: on the external server, or on this
  app's own port while MCP is on. The app serves no web viewer, so there the link only names the
  node for an agent.
- **PNG and SVG** export through the server's own export code; the backend is the one the build
  uses for exports.
- **The library** shows up to three frames of a project's first page. Pictures are made one at a
  time in the background; projects over 48 MB, or whose frames take over 5 s, keep a drawn cover.

Closing the window hides it: the process, the MCP port and every tab stay. Changes that arrive
meanwhile are computed when the window is shown again, only for the frames that changed. Quit is
in the tray menu and the app menu; it stops the port, releases the storage and saves the open
tabs for the next launch. A second launch brings the running window to the front.

## Files and passwords

| Where | What |
| --- | --- |
| Config directory (`~/Library/Application Support/FAgent` on macOS) | `desktop.json` (settings), `session.json` (tabs), `recent.json` (when each project was last opened), `covers/` (pictures for the project library, at most 500 files and 64 MB; safe to delete), `instance.lock`, `focus.sock`; JSON files and covers are readable by the user only |
| System keychain, service "FAgent Desktop" | The PostgreSQL URL when it has a password, and one viewer password per server origin |
| Login items, only while "Launch FAgent at login" is on | macOS: `~/Library/LaunchAgents/org.fagent.desktop.plist`; Linux: `org.fagent.desktop.desktop` in the XDG autostart folder |

The settings file holds the PostgreSQL URL without its password. Percent-encode `#`, `/`, `?`,
`@` and `%` in a password: a URL that the PostgreSQL driver and the URL syntax read differently is
refused before it is opened or saved. An external URL with a password in it is never saved,
whichever mode is active. A stored password is used only
for the exact URL or origin it was saved with. A viewer password is sent only over HTTPS or to
this machine. Plain HTTP to a host outside private networks shows a warning.

## How it is built

- `source`: the `Source` trait. `LocalSource` calls `fagent_server::embed::LocalViewer` (no HTTP,
  one `NodeMemory` for MCP and viewer); `RemoteSource` speaks the documented HTTP API and SSE.
- `service`: opens, restarts and switches configurations; `backend`: the tokio thread that owns it
  and follows open projects. The UI thread never waits for I/O.
- `tab`, `board`: one project without GPU or window types. The loader computes frames on the UI
  thread for at most 8 ms per redraw (4 ms while the board moves), reusing every frame whose
  content digest is unchanged. New frames and their images enter the model together, at most every
  100 ms while more are on their way, and the board is drawn whole when they do. In between the
  model is exactly what the board shows, so a pan can add strips to it. A reload, or a connection
  that comes back, asks again for images that failed, without computing anything. The
  board layout fills rows (`Arrange::Rows`); `Arrange::Packed`, unused for now, is a port of
  `web/src/scene/frameLayout.ts`, checked against boards computed by it.
- `render`, `ui`, `core`, `app`: Vello into a texture, egui over it, the state behind both, and
  the winit window. `layers` holds the open rows of the layers card, `covers` and `recent` what the
  library shows, `login` the login item. `lod` ports the screen-based threshold of `web/src/engine/lodSetting.ts`
  (Task 52); a test compares the constants.
- `render/sheet`, `render/board`: the board's texture is a little larger than the canvas and its
  edges meet. While the zoom stays, the window moves over it by whole device pixels, and new strips
  of at least 64 px are encoded into the part that left the view. A new zoom, size, tab, level of
  detail or content draws the whole view. The camera keeps to whole pixels while it only moves, so
  frame names and the selection outline stay exactly on the board. An egui callback
  (`render/picture`) paints the texture, because its place is known only after the pass has moved
  the camera. Blurred shadows may differ from a direct render by up to 5/255, as two direct renders
  at different camera positions do. The texture follows the device's size limit; what a larger
  canvas has beyond it stays empty. Images longer than that limit are averaged down before upload.
- **Fewer layers.** A clip or a blurred shadow normally makes Vello draw into a texture of its own:
  that part is cleared, drawn, and copied into what is under it. The board asks the encoder for
  `direct` drawing instead (`crates/paint-vello/src/direct.rs`). A clip cuts each part that reaches
  its edge, a computed blurred rect stands in for the blur filter, and a clip whose edge is out of
  view is no work. A layer stays where the difference would show: parts that overlap at the edge of
  a clip, group opacity, shadows over 30 % opaque or on a box with uneven corners. The result is
  not byte-identical, so it is on only while the level of detail is; `Off` draws every layer.
  Exports, covers and the web viewer never use it.
- **Depth.** A whole redraw has a depth texture as large as the board's: Vello then draws opaque
  parts first, front to back, and skips what they hide. It changes no pixel. Panned strips go
  without: clearing all of it costs more than it saves there. It takes 4 bytes per pixel (33 MiB at
  4K) and is released with the board's texture.
- Layer textures may grow to 8192 px. Vello draws nothing at all when a layer is larger than its
  limit, and at the default of 4096 px a filtered shadow emptied a 4K board from about 800 % on.
- **A lost GPU** (driver restart, unplugged) is replaced through the path that makes it at launch,
  at most once a second. Tabs, scenes and cameras stay; images, covers and egui's textures are sent
  again. After eight tries within a minute the app saves its tabs, closes and says why.

On a synthetic board of 30k nodes at 3840 × 2160 (Apple M5, paced at 60 Hz, 2026-12-24) a pan frame
takes 6–13 ms at p95 including the GPU, against 15–20 ms before, and under 1 % take over 16.7 ms,
against up to 42 % of the frames at 100 % zoom. Not better than before: panning while a board loads,
which draws the whole board every 100 ms. These are offscreen numbers;
frame pacing in a visible window is not measured yet (`pan_bench -- --window`).

**Zooming** draws the whole view in every frame. Before layers were left out and the depth texture
was added, a frame at 100 % took 92 render passes: 30 million pixels into the board for the 7
million in view, half of them card shadows under opaque frames, 24 million into layers, 24 million
of layer clears and 9 million of blur. Now it takes 2. GPU time of the board in ms, p50 / p95, all
variants interleaved in one process (60 screens, 2026-12-25), scaled to one GPU clock because the
GPU slows down when it has less to do:

| Zoom | Before | Depth only | Fewer clip layers only | Computed shadows only | All |
| --- | --- | --- | --- | --- | --- |
| 6 % | 1.8 / 3.3 | 1.0 / 2.0 | 1.4 / 2.0 | 1.7 / 3.1 | 0.6 / 1.9 |
| 16 % | 2.7 / 4.7 | 1.8 / 2.3 | 2.1 / 2.6 | 2.7 / 4.7 | 1.0 / 1.2 |
| 50 % | 6.8 / 12.5 | 6.1 / 9.5 | 4.6 / 5.6 | 4.4 / 5.6 | 0.9 / 1.1 |
| 100 % | 6.7 / 10.4 | 6.5 / 8.9 | 5.5 / 6.9 | 4.8 / 6.2 | 1.0 / 1.1 |

The parts need each other: what is in a layer cannot be hidden by depth. Whole frames of
`pan_bench`, old and new build in turn, medians of the p50 / p95 of 3 or 4 runs in ms, on a machine
with other work (load average 7 to 23):

| Pinching at | 10 screens | 60 screens | 240 screens |
| --- | --- | --- | --- |
| fit | 14.0 / 19.7 → 8.9 / 12.6 | 16.8 / 19.6 → 17.1 / 19.7 | 13.4 / 17.0 → 13.9 / 16.9 |
| 16 % | 15.6 / 17.4 → 14.2 / 16.3 | 22.3 / 31.2 → 21.4 / 24.2 | 25.5 / 31.8 → 17.5 / 21.4 |
| 50 % | 15.7 / 16.5 → 11.3 / 15.9 | 21.0 / 28.9 → 13.6 / 15.2 | 25.6 / 30.4 → 11.0 / 13.8 |
| 100 % | 14.3 / 20.5 → 10.2 / 13.6 | 25.1 / 31.4 → 8.4 / 11.7 | 20.5 / 22.1 → 10.4 / 15.7 |

At fit and at 16 % the CPU decides: glyph outlines and strips. The bench's cards have soft shadows.
The `paint_bench` board gains less, because its card shadows are fully opaque and keep their filter:
leaving out layers saved 14 to 34 % of the GPU time at 10, 16, 30, 100 and 200 %, and nothing at fit
and at 50 % (one run, not scaled to one clock). The process takes about 155 MB less, as most views need no
layer textures. Against the layers the render tests find at most 4/255, and no pixel further than
8/255 at the six zooms they try from 27 % to 330 %; against `vello_cpu` it is as close as before.

## Checks

```sh
cargo test -p fagent-desktop                                        # headless: sources, service, tabs, state
scripts/task19-check.sh cargo test -p fagent-desktop --test postgres -- --ignored   # C4, disposable database
cargo run -p fagent-desktop --example shell_snapshot -- "$TMPDIR/fagent-shell"      # the shell as PNG files
cargo run --release -p fagent-desktop --example window_check -- 224                 # real window: hide, show, quit
cargo run --release -p fagent-desktop --example pan_bench                           # panning a large board
cargo run -p fagent-desktop --example title_bar_check                               # macOS: presses in the tab bar reach the app
```

Results on macOS (Apple M5, Metal, 2026-12-24): all pass. The release app is 52 MB, uses about
104 MB resident at first run (C0) and opened no TCP socket (`lsof`). `window_check` with 224
synthetic screens (small ones, about a dozen nodes each) used about 148 MB with the window open and
hidden, and computed each frame once across hide and show. These are single runs, not the
phase 5 comparison.

## Not done yet

- **Zoom smoothness**: options A–C of [native zoom options](research/native-zoom-options.md) wait
  for the owner. The board is encoded on the UI thread, as in the spike.
- **Phase 5**: memory for C0/C1/C2 with 1 and 5 tabs against `fagent-server` with the browser
  viewer on one fixture, and whether a typed shared snapshot is worth it. The snapshot is parsed
  twice today (document and engine).
- **By hand on macOS**: tray menu clicks, Cmd+Q and logout saving the session, Vietnamese Telex in
  the settings fields, a real keychain entry.
- **Launch at login**: not on Windows (the switch says so). The login item was checked as a file,
  not by logging in. If it was turned off in macOS System Settings, the page still shows it on.
- **Shell**: a dark theme; the file dialogs, trackpad feel and screen readers were not tried by
  hand.
- **Viewer**: an All pages board, notes, interaction states, playing motion; a font fallback chain
  for CJK and emoji and a monospace face.
- **No `vello_cpu` fallback**: egui needs a GPU device as well, so without an adapter the app
  reports the error and exits.
- **Linux and Windows** were not built. The tray needs `libappindicator` or the `ksni` feature on
  Linux, and a second launch on Windows cannot raise the first window yet.
- `docs/REJECTED-APPROACHES.md` says `vello_gpu` "runs only in the browser viewer"; rewording it
  for the native window needs the owner's approval.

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
  `vello_gpu` layer textures start at 2048 px (see "Zoom band").
- `render.rs`: per frame, the board (only when tab, camera or canvas size changed), then
  egui into the surface. `tabs.rs`: tabs with their own `Model` and camera.
- `app.rs`: the winit handler; `hide` / `show` / `quit` are the only paths for the close
  button, the tray menu and the self-test. `tray.rs`, `session.rs`, `ime_log.rs`, `ui.rs`;
  `ui_fonts.rs`: egui's fonts (the repository's bundled Noto Sans, see "UI text").
- Measurement modes: `sweep.rs` (`--zoom-sweep`, headless), `frame_log.rs` (`--frame-log`,
  one timing line per window redraw), `auto_zoom.rs` (`--auto-zoom`, the window zooms
  itself from Fit to 400%); `--text outlines|glyph-run|atlas` and
  `--layer-texture-min PX` change the GPU text mode and the layer texture minimum.
  `--auto-zoom` neither reads nor saves the session (it always starts at Fit on the first
  tab), so unlike `--self-test` it does not need `FAGENT_DESKTOP_CONFIG_DIR`.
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
target/release/desktop-shell --zoom-sweep                  # per-scale draw cost, headless
target/release/desktop-shell --auto-zoom --frame-log       # per-frame cost in the window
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
| Release binary (`target/release/desktop-shell`) | 28.7 MB; 24.7 MB stripped (26.6 / 22.6 MB before the UI font). Includes 4.1 MB of fixture fonts that the app will not embed, and the 2.0 MB UI font, a second copy of the fixture's Noto Sans in the spike. |
| RSS, window open, no board (`--empty`) | 85–86 MB |
| RSS, both tabs loaded and drawn (229 + 12 frames) | 395–431 MB (peak while loading 400–424 MB) |
| RSS, window hidden (surface and board target released) | 298–511 MB; unstable on macOS, re-measure in phase 5 |
| Draw at Fit (229 frames, 31,330 nodes, scale 0.023; `vello_gpu` default 512 px layer textures, before 5634bfd) | p50 15.9 ms, p95 17.2 ms (encode p50 8.6 ms) |
| Draw at 100% (DPR 2, first frame; 512 px layer textures, before 5634bfd) | p50 7.8 ms, p95 8.4 ms (encode p50 0.9 ms) |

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

Since 5634bfd the renderer, `--parity` included, starts its layer textures at 2048 px
(see "Zoom band"). That removes the zoom band's warm-up cost but costs the same to about
10 ms more render submit at Fit in noisy sweeps, so the Fit row above (measured at 512 px)
is a lower bound for the current code. Gate 4 was not re-measured: the machine stayed
under load (load average up to about 50) after the change.

### Findings from the first manual run (2026-11-30)

#### UI text

Every egui string (tabs, buttons, IME field and panel, bottom bar) drew as tofu boxes;
the board text drawn by Vello was correct (headless `--parity` images at 100% read
normally and match `vello_cpu`). Cause: egui 0.37 has no default features, so without
`default_fonts` `FontDefinitions::default()` is `FontDefinitions::empty()` and no family
has a font. Fix: `ui_fonts.rs` installs `renderer/fonts/NotoSans.ttf` (OFL, already the
bundled fallback face) for the proportional and monospace families; a unit test checks
glyph coverage for the UI strings and Vietnamese (`tiếng Việt`, `Đường`, `ỹ ậ ữ`). Not a
system font, as the portability rule requires. Limits: there is no fallback chain, so CJK
or emoji typed into the IME field still draw as tofu, and the "monospace" family is the
proportional Noto Sans, so the code-point column does not align (phase 3 items).

#### Zoom band

Reported: zooming is smooth at small zoom, stutters past some zoom, and is smooth again
further in. `--zoom-sweep` (2880 × 1800, DPR 2, zoom steps of 10% around the canvas
center, Fit 1.17% to 400%) locates it between about 5% and 45% zoom (device scale
0.1–0.9), where the board first fills the canvas: 3–56 frames, 80–2,600 clip layers and,
from about 9.5% (text above the 4 device px greeking threshold), 2,600–28,000 glyphs in
view.

Two causes, measured separately:

1. **`vello_gpu` layer textures that only grow (spike-side, fixed).** `vello_gpu`
   starts its intermediate layer textures at 512 px and grows them to the largest layer
   drawn so far (`LayersConfig::min_texture_size`). Zooming in from Fit, the band's
   many layers do not fit 512 px pages, so `Renderer::render` schedules many rounds per
   frame until a later, larger zoom has grown the pages. The proof is that the same view
   costs more before the pages have grown than after: in one process, a second sweep over
   the same scales, with the same draw stats, is cheaper (512 px, band mean of repeats
   67–72 ms in pass 1 and 40 ms in pass 2, about 1.7× in total time), and at 8.6% zoom
   eight repeats cost render submit + GPU 36–44 ms in pass 1 (11–13 + 25–31) against
   6–9 ms in pass 2 (2.5–3.5 + 3.4–5.7), about 5×. The first draw at a newly reached size
   also reallocates the pages: 137–410 ms spikes at 5.9% and 9.5%. Fix: the renderer
   bridge builds the renderer with `Renderer::new_with` and a 2048 px minimum (in a
   probe, 1024 px halved the effect and 4096 px was slower again).
2. **Encode cost of what is in view (engine-side, not fixed here).** What remains in the
   band is `draw` encode (CPU): glyph outlines for 10,000–28,000 glyphs and the nodes of
   the frames in view, 20–52 ms at 12–30% zoom on a loaded machine. The glyph atlas
   (`--text atlas`) roughly halved encode there in an earlier sweep; node LOD is Task 52's
   subject.

Pass 1 of `--zoom-sweep`, median of three repeats (total = encode + render submit + GPU
wait, ms), two runs each on the same machine with load average 17–20 (other agents
building), so absolute values are high and noisy; compare columns, not with gate 4:

| Zoom | Frames / layers / glyphs | 512 px (before): first, repeat | 2048 px (after): first, repeat |
| --- | --- | --- | --- |
| 1.17% (Fit) | 229 / 11,857 / 0 | 56–92, 45–73 | 100–109, 66–77 |
| 5.9% | 48 / 2,377 / 1,263 | 137–178, 53–61 | 29–35, 28–33 |
| 9.5% | 32 / 1,541 / 3,335 | 393–410, 89–96 | 29–36, 26–46 |
| 12.7% | 30 / 955 / 21,915 | 87–98, 85–103 | 60–63, 53–65 |
| 22.4% | 8 / 372 / 17,306 | 69–86, 61–71 | 45–59, 51–64 |
| 43.7% | 3 / 80 / 2,635 | 33–41, 35–36 | 18–20, 19 |
| 103% | 2 / 19 / 354 | 19–21, 12–21 | 10, 10 |

Band 5–45% (23 steps): mean repeat 67–72 → 37–44 ms, worst first draw 393–410 → 76–84
ms, steps over 33 ms 23 → 11–16. At Fit the 2048 px pages cost the same to about 10 ms
more render submit in these noisy runs (a 512 px renderer that has once zoomed in has
grown its pages and pays the same there). In the window (`--auto-zoom --frame-log`, 3%
steps, 203 frames; the window was on another Space, so the surface was occluded and these
are CPU times only): 5–45% mean frame interval 19.2 → 11.5 ms (render submit 9.5 → 2.1
ms), frames over 33 ms 1 → 0; board texture reallocations stayed at 3 (the initial 1 × 1
target and two canvas sizes while the first layout settled), so the board texture is not a
cause. Memory cost, computed: an Rgba8 layer page is 16 MiB at 2048 × 2048 against 1 MiB
at 512 × 512; with a page in each of the two parity pools, plus the scratch texture when
a frame needs it, that is about 32–48 MiB of GPU memory from the first layered frame
(more if a frame needs more pages). 512 px pages grow to similar sizes after a deep zoom
anyway (toward the 2880 × 1800 canvas, about 20 MiB a page). Peak RSS was not a usable
measure (568 MB at 512 px, 458 MB at 2048 px in single runs). Parity is unchanged (same
diff numbers as gate 1). Evidence logs stay outside the repository.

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

Added by the app: `keyring` =4.2.0 (MIT OR Apache-2.0; OS keychain), and `reqwest`,
`async-stream`, `futures-util` and `tokio`, which `fagent-server` already uses. Single instance
needs no crate: `File::try_lock` and a Unix socket from the standard library.

Cost of egui in the tree: `epaint` brings its own text stack (`harfrust` 0.12,
`skrifa` 0.44, `vello_cpu` 0.2 for glyph rasterizing) beside ours (`harfrust` 0.15,
`vello_cpu` 0.4), plus two `objc2` majors through `winit` 0.30 and `accesskit_macos`.
egui 0.37 bundles no font by default; the spike gives it the repository's Noto Sans
(see "UI text"), never a system font.

### Manual checks of the spike (macOS)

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
4. UI text and zoom: every label, the IME field (with Vietnamese text) and the bottom bar
   read as text, not boxes. Pinch-zoom from Fit to about 50% on the large board with the
   window in front: the 5–45% band should no longer hitch on first reach; start with
   `--frame-log` to see per-frame times, and with `--layer-texture-min 512` to compare
   with the `vello_gpu` default.
