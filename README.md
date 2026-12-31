<p align="center">
  <img src="docs/assets/readme/desktop-canvas.png" width="100%" alt="The FAgent desktop app: three screens of a hiking app on the canvas, the pages and layers on the left, and the inspector with the size, fill and animation of the selected frame on the right.">
</p>

<h1 align="center">FAgent</h1>

<p align="center">
  <b>Not another design tool rebuilt for humans — a design tool built for agents.</b>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#connect-an-agent">Connect an agent</a> ·
  <a href="docs/GETTING-STARTED.md">Guide</a> ·
  <a href="docs/SERVER.md">MCP reference</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="docs/PERFORMANCE.md">Benchmarks</a>
</p>

<p align="center">
  <img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white">
  <img alt="MCP over Streamable HTTP" src="https://img.shields.io/badge/MCP-Streamable%20HTTP-6E56CF">
  <img alt="Viewer: Vello on WebGPU" src="https://img.shields.io/badge/viewer-Vello%20%C2%B7%20WebGPU-22D3EE">
</p>

FAgent gives AI agents a real design surface. Agents create, read and edit designs through
[MCP](https://modelcontextprotocol.io); you watch the result live in a browser or in the native
desktop app, inspect any node, play its motion and share it. There is no mouse editor, chat or
terminal inside the product: **the agent is the author, and the viewer is where you review its work.**

Every frame on this page was authored by an agent through FAgent's own MCP tools. That includes the
pictures of the desktop app: they are its design, not screenshots.

## How it works

1. **The agent writes.** About twenty MCP tools read, write, render and export. Writes are atomic,
   idempotent batches — JSON operations or the compact OCD line DSL — guarded by the revision they
   were based on.
2. **The server owns the design.** A Rust backend keeps pages, frames and stacks, tokens with
   themes, styles, components and instances, states, links and animations. Every read is one
   consistent revision, stored in SQLite (default) or PostgreSQL.
3. **You watch it live.** A GPU viewer powered by [Vello](https://github.com/linebender/vello)
   shows each commit as it lands, with deep links to any element, a motion preview and PNG/SVG
   exports.

## See it in action

<table>
  <tr>
    <td width="50%"><img src="docs/assets/readme/desktop-library.png" alt="The project library of the desktop app: six projects, each with a cover, its number of pages, its revision and when it was last opened."></td>
    <td width="50%"><img src="docs/assets/readme/desktop-settings.png" alt="The settings of the desktop app: local or external server, the MCP server with its port, and SQLite or PostgreSQL."></td>
  </tr>
  <tr>
    <td><b>Every project at a glance.</b> Open several in tabs; each one follows its agent live.</td>
    <td><b>One switch for agents.</b> The desktop app runs the MCP server itself, or connects to yours.</td>
  </tr>
  <tr>
    <td><img src="docs/assets/readme/all-pages-board.png" alt="The All pages board in the browser: an Effects page with one frame and a Motion page with three frames, each in a tinted section."></td>
    <td><img src="docs/assets/readme/motion-preview.gif" alt="An FAgent frame playing its load animation: render tiles light up in a diagonal wave, a scan beam sweeps down and the FAGENT wordmark assembles letter by letter."></td>
  </tr>
  <tr>
    <td><b>All pages in the browser.</b> Every root frame of every page on one canvas.</td>
    <td><b>Motion preview.</b> Declared animations, states and links play in the browser.</td>
  </tr>
</table>

## Highlights

- **MCP-first authoring** — `apply_batch` takes up to 500 ordered operations or OCD source, with
  `expectedRevision`, an `idempotencyKey`, page-scoped guards and `dryRun`.
  [Tools →](docs/SERVER.md)
- **Token-efficient by design** — depth-limited outlines, `find_nodes`, compact scoped context,
  inbox file imports instead of base64, and renders that omit the scene unless asked.
- **Design-system building blocks** — color, dimension and number tokens with aliases and
  themes, styles, components with instance overrides (sizes, layout, nested instances), interaction
  states, prototype links and animations. [Tokens →](docs/RESOLUTION.md) · [Components →](docs/COMPONENTS.md)
- **Built to be implemented** — `get_design_context` returns authored references beside resolved
  values, so code is written against tokens, not raw colors.
- **GPU viewer** — one WASM engine in a Worker computes scenes with the server's Rust core and
  paints with Vello: WebGPU, then WebGL2, `vello_cpu`, Canvas2D. [Viewer →](docs/VIEWER.md)
- **Native desktop app** (macOS, in development) — the same Rust core and Vello without a browser:
  tabs, a project library, and storage, MCP and viewer in one process. [Desktop →](docs/DESKTOP.md)
- **Live, linkable, shareable** — Server-Sent Events updates, **Follow agent**, deep links to any
  node, and an opt-in read-only public viewer (optional password) for projects marked `public`.
- **Exports and fonts** — PNG/SVG from the Inspector or `export_nodes` (SVG embeds the exact
  font bytes); TTF/OTF/WOFF2 fonts live in the project, never in the OS.
  [Fonts →](docs/FONTS.md)
- **Self-contained backups** — export, import and restore project bundles with a checksummed
  manifest. [Backups →](docs/BACKUP.md)

## Quick start

**Docker** — no local toolchain; the image holds the server and the viewer:

```sh
docker build -t fagent:local .
docker compose up -d
```

**From source** — Rust 1.99, Node 24 and npm 11:

```sh
npm ci && npm --prefix web ci
npm run build:engine-wasm   # Vello viewer engine (needs wasm32-unknown-unknown + wasm-bindgen)
npm run build:release
npm start
```

Open the viewer at <http://127.0.0.1:3847>. Starting the server creates no demo project; your
agent creates the first one. Build profiles, storage, Docker volumes, PostgreSQL and Kubernetes
are covered in the [getting started guide](docs/GETTING-STARTED.md).

**Desktop app** — in development, and **only for macOS for now**; Windows and Linux are neither built
nor tested:

```sh
cargo build --release -p fagent-desktop && target/release/fagent-desktop   # docs/DESKTOP.md
```

> **Activity Monitor can show more memory than FAgent uses.** The app frees a project's memory at
> once when the project is unloaded, but macOS keeps those pages counted for the app and gives them to
> the next project it loads. The number can therefore stay high after you unload a project. This is
> not a leak: the status bar shows an estimate of what the loaded projects take.

## Connect an agent

Point any MCP client at the **Streamable HTTP** endpoint (an HTTP URL, not a stdio command):

```json
{ "url": "http://127.0.0.1:3847/mcp" }
```

Then ask your agent to design something. A typical session calls `create_project`, writes a page
and frames with `apply_batch`, checks itself with `render_frame`, and reads frames back with
`get_design_context` when it is time to implement them. A batch in OCD source looks like this:

```text
@token ink #111827
@style h1 font=font_bundled size=24/32 fill=$ink

page#login
  frame#screen 1280x800 fill=#F3F4F6 col align=center justify=center
    frame#card w=400 h=hug fill=#FFFFFF r=16 col p=32 gap=16
      text .h1 "Sign in"
```

Agents can read the authoring guides as MCP resources (`skill://fagent/author-frame.md`,
`skill://fagent/ocd.md`, `skill://fagent/props.md` and more). The full workflow is in
[Connect an agent](docs/GETTING-STARTED.md#connect-an-agent).

## Compared with other design tools

Three tools got the same brief: design three mobile banking screens through the tool's own MCP server,
then write them as HTML from that design. One Claude Code session per tool, with Claude Opus 5.6, the
same instructions and nearly the same context at the start.

| Design and HTML together | FAgent | [OpenPencil](https://github.com/open-pencil/open-pencil) 0.19.0 | [FigCraft](https://github.com/storytold/figcraft) 0.21.0 |
| --- | ---: | ---: | ---: |
| Model calls | **22** | 27 | 23 |
| All tokens, cache reads included | **3.06 M** | 3.89 M | 3.49 M |
| New tokens: input, cache writes, output | **179 K** | 198 K | 231 K |
| Output tokens | **35.1 K** | 42.7 K | 53.3 K |
| Cost at API prices | **$2.43** | $2.83 | $3.14 |
| Cost of the design alone | $1.47 | **$1.46** | $1.66 |
| Cost of the HTML alone | **$0.96** | $1.38 | $1.48 |
| HTML against the tool's own export, SSIM (1 = identical) | **0.9979** | 0.9916 | 0.9857 |
| Pixels clearly off in that comparison | **0.24%** | 0.84% | 1.40% |

Read the table with these limits in mind:

- It is **one run per tool**, made by the authors of FAgent, so small gaps can be chance.
- FAgent was improved between runs of this same brief and the other two were not. OpenPencil and
  FigCraft ran on 2026-12-24, FAgent (`82d6d48`) on 2026-12-29.
- The last two rows say how closely the HTML repeats the design, not how good the design is. They are
  averages of the three screens at 2x; a pixel is clearly off when a channel differs by more than 25 of 255.
- About 72,000 tokens of every call are the client's own context, so all tokens together mostly count
  calls. Prices are USD per million tokens: input 4, cache write 8, cache read 0.20, output 20.

## Performance at a glance

With **node-memory**, hot projects stay in RAM with indexes updated per operation, while the
database remains the source of truth. On a 200k-node project (PostgreSQL, release build):

| Measurement | Database-only path (former) | Node-memory (always on) |
| --- | --- | --- |
| `get_design_context`, whole MCP call on one frame, median / p95 (SQLite) | 156 ms cached; 207 ms right after a write (storage read, PostgreSQL) | **2.8 / 3.0 ms** warm; **3.6 / 4.1 ms** right after a write |
| Commit of a props edit on a master child (929 instances), median of 30 | 988 ms | **21 ms** |
| Commit of a props edit on a plain node, median of 30 | – | **2.1–2.5 ms** (validation 0.01 ms) |
| Full snapshot of the latest revision, median of 30 | 178–243 ms (database read) | **42–53 ms** (memory copy) |
| First access to a cold project, with the full validation that a load no longer runs by default | – | **1.2–1.4 s** |
| RAM per authored node | – | **~1.25 KB** |

A commit validates only what it changes and what depends on that, and every read of the latest
revision comes from memory. The numbers are medians on a generated fixture under moderate load,
measured on `bf4beaf` and not rerun since: read them as orders of magnitude. Method, and the backend
and viewer benchmarks: [Performance](docs/PERFORMANCE.md).

### Memory of the desktop app

What Activity Monitor shows for the whole app, with the server core, the database and the viewer in one
process. One project is open in a 1200 × 800 window on an Apple M5 (release build, SQLite, MCP off):

| Open in the app | First frame | Most while it opens | At rest |
| --- | ---: | ---: | ---: |
| The library, no project | – | 217 MB | **~140 MB** |
| 4.6k nodes, 2k of them instances | 0.25 s | 278 MB | **~185 MB** |
| 45k nodes, 20k of them instances | 0.28 s | 333 MB | **~230 MB** |
| The same with larger components (425k nodes as drawn) and 4 themes | 0.28 s | 366 MB | **~270 MB** |

The projects are synthetic, with one or two runs each; images and fonts of a real one come on top. The
setting "Check a project when it opens" is off here: while it runs it needs much more, 1.3 GB for the
last row. To measure again:
`cargo run --release -p fagent-desktop --example open_check -- [runs] [parts] [themes] [pages]`.

## Documentation

| Topic | Document |
| --- | --- |
| Build, run, connect, storage, Docker, public viewer, tests | [docs/GETTING-STARTED.md](docs/GETTING-STARTED.md) |
| Architecture, crates, render and export backends | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Benchmarks and node-memory | [docs/PERFORMANCE.md](docs/PERFORMANCE.md) |
| MCP tools, HTTP API, jobs, SSE, public viewer | [docs/SERVER.md](docs/SERVER.md) |
| Viewer ↔ HTTP API contract and data types | [docs/CONTRACT.md](docs/CONTRACT.md) |
| Browser viewer, Vello engine, All pages, motion preview | [docs/VIEWER.md](docs/VIEWER.md) |
| Native desktop app (in development; macOS only for now) | [docs/DESKTOP.md](docs/DESKTOP.md) |
| Tokens, aliases and themes | [docs/RESOLUTION.md](docs/RESOLUTION.md) |
| Components and instances | [docs/COMPONENTS.md](docs/COMPONENTS.md) |
| Fonts | [docs/FONTS.md](docs/FONTS.md) |
| Project bundles, backup and restore | [docs/BACKUP.md](docs/BACKUP.md) |
| Native macOS runtime and PostgreSQL backups | [docs/NATIVE-RUNTIME.md](docs/NATIVE-RUNTIME.md), [docs/NATIVE-BACKUP.md](docs/NATIVE-BACKUP.md) |
| Packaging a release: `FAgent.app` and the `fagent` server | [docs/RELEASING.md](docs/RELEASING.md) |
| Product requirements and acceptance criteria | [PLAN.md](PLAN.md), [docs/ACCEPTANCE.md](docs/ACCEPTANCE.md) |

## Contributing

Read [PLAN.md](PLAN.md) for the product requirements and [AGENTS.md](AGENTS.md) for the working
rules. Enable the hooks with `git config core.hooksPath .githooks` and install
[gitleaks](https://github.com/gitleaks/gitleaks): commits are then scanned for private data and
secrets, and lose the lines AI tools add about themselves. Tests and the live E2E run are described
under [Verification](docs/GETTING-STARTED.md#verification).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.

Bundled fonts keep their own licenses: Noto Sans ([renderer/fonts/OFL.txt](renderer/fonts/OFL.txt))
and Lato ([fixtures/fonts/Lato-OFL.txt](fixtures/fonts/Lato-OFL.txt); test fixtures only) are under
the SIL Open Font License 1.1. The desktop app's icons are a subset of Material Symbols under the
Apache License 2.0
([crates/desktop/assets/icons/LICENSE.txt](crates/desktop/assets/icons/LICENSE.txt)). What it draws
with are changed copies of three [Vello](https://github.com/linebender/vello) crates, under their own
licenses in [a repository of their own](https://github.com/lucifer0x2/fagent-vello).
