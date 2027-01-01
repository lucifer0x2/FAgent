# Local backend

Project font import, exact original-file downloads, MCP metadata and rendering
portability limits are documented in [Project fonts](FONTS.md). The viewer font
POST reuses the `import_asset` transaction; project font download URLs also serve
the worker's validated font bytes. SQLite stores uploaded font files alongside
the project database.

For changes/history, notes, consistency, mutation responses, layout and animations,
see [Server operations](SERVER-OPERATIONS.md). Interaction variants and state render
semantics are specified in [Interaction states](INTERACTION-STATES.md).

The Rust process serves the official `rmcp` 3.4.0 Streamable HTTP endpoint at `/mcp`, the viewer HTTP API at `/api/v1`, and built viewer files from `web/dist`. It listens on `127.0.0.1` by default. In SQLite mode it owns one data-root lock, and `create_project` creates `<data-root>/<slug>/db.sql` and `assets/`.

## Build and launch

From the repository root, install the locked Node dependencies once, then build the app:

```sh
npm ci
npm --prefix web ci
npm run build -- --offline
```

`--offline` assumes Cargo dependencies were fetched already; omit it or use `cargo fetch` when setting up a new machine. `npm run build` builds the debug server and the viewer; `npm run build:release` builds the optimized Rust profile with the same viewer. The server computes layouts and draws PNGs in its own process and needs neither Node nor Chromium.

With `FAGENT_RENDER_BACKEND=chromium` in the environment both commands also build the renderer bundle and `layout-step`, and the server renders through a worker instead: a persistent NDJSON Node child that launches one headless Chromium, which has to be installed once (`PLAYWRIGHT_BROWSERS_PATH="$PWD/.runtime/browsers" npx playwright install chromium`). There the Rust layout-step executable handles layout and the shared renderer handles text measurement and pixels. See [Render backends](#render-backends-render_backend).

For an isolated project root:

```sh
FAGENT_TEST_ROOT="$(mktemp -d)"
npm run dev -- --data-root "$FAGENT_TEST_ROOT" --port 0
```

Use the printed URL. `npm run dev` launches the existing debug build; `npm start` launches the existing release build. Both serve compiled viewer files, forward server options, and never rebuild. `CARGO_TARGET_DIR` must match the build environment; relative paths resolve from the repository root. The launcher passes that profile's layout-step through `FAGENT_LAYOUT_BIN`, also used by the startup pipeline fingerprint. Direct server and Docker invocation retain `target/debug/layout-step` as the default worker path.

The local port defaults to 3847. Set `PORT` or pass `--port`, which takes precedence. Port 0 binds an available port and prints the actual URL. Stop the process with Ctrl-C.

SQLite is the default storage provider. Use `DATABASE_PROVIDER=postgresql` and supply `DATABASE_URL` in the environment to use [PostgreSQL](POSTGRES-BACKEND.md). `FAGENT_DATABASE_SCHEMA` selects the PostgreSQL schema for the runtime tables (default `fagent_runtime_v1`; for example `public` for a database of its own); an invalid name (anything but 1–63 lowercase letters, digits or `_` starting with a letter or `_`, or a `pg_*`/`information_schema` name) stops startup and names the variable. In SQLite mode, `--data-root` takes precedence over `FAGENT_DATA_ROOT`, and the default is `~/.fagent`. A second SQLite process using the same data root receives a lock error. Keep the selected root when restarting to retain project IDs, revisions, nodes and resources. Tests use isolated storage and available ports.

`FAGENT_VIEWER_OVERSCAN` sets the Vello viewer's overscan: how far it draws beyond each viewport edge, as a percent per side from 0 to 50 (integer or decimal, for example `10` or `12.5`). It defaults to 0 (off); an empty variable is unset and any other value (sign, exponent, `%`, spaces, over 50) stops startup and names the variable. Both listeners report it as a ratio in `GET /api/v1/viewer` (`overscan: 0.1` for `10`); see "Overscan" in [`VIEWER.md`](VIEWER.md). The same response names the server, `server: {name: "FAgent", version}`; see [`CONTRACT.md`](CONTRACT.md).

Note limits can be raised, never lowered, through the environment; an empty variable is unset and any other value (sign, spaces, below the default, over the ceiling) stops startup and names the variable. A server started with raised limits prints them once.

| Variable | Limit | Default | Ceiling |
| --- | --- | --- | --- |
| `FAGENT_MAX_NOTES` | Notes per project | 20000 | 1000000 |
| `FAGENT_MAX_NOTE_TEXT` | Characters of one note or reply text | 2000 | 100000 |
| `FAGENT_MAX_NOTE_REPLIES` | Replies per note | 100 | 1000 |
| `FAGENT_MAX_NOTE_AUTHOR` | Characters of one author | 64 | 256 |

The `apply_batch` schema publishes the text and author limits in use, `get_edit_context` returns the project's `noteCount` and the `noteLimit` in use, and project bundles are checked against the same note count. A server with lower limits (the variables removed again, or a rollback to an older release) still admits and serves a stored project over them, as node memory does for any invalid stored data; it judges a batch that writes such a note, or raises the note count, by its own limits and rejects bundles over them.

`--export-ttl-secs` / `FAGENT_EXPORT_TTL_SECS` (seconds, default 86400, from 60 to 604800) and `--export-budget-mib` / `FAGENT_EXPORT_BUDGET_MIB` (MiB, default 512, from 48 to 8192) set how long and how many bytes of export download files the server keeps in memory; see "Retention" under `export_nodes`.

`--validate-on-load on|off` / `FAGENT_VALIDATE_ON_LOAD` (default off; also `1`/`0`, `true`/`false`; the flag overrides the variable, an empty variable is unset, anything else stops startup) checks every rule of a project after it was loaded into node memory. Loading indexes the project and refuses only a broken structure (a missing parent, a duplicate ID); any other invalid stored data is served, a batch is judged on what it changes, and a frame that cannot be drawn fails on its own. With the switch on, the full validation runs on a thread of its own, one project at a time: it delays neither the read nor a batch, needs several times the memory of the project while it runs, and ends early when a batch commits to the project or the project leaves memory. What it finds is logged as one line, `{"event":"node_memory_admission","project","code","field","node"}`, with IDs and codes only, and counted in the `admissions` and `admission_failures` of the node-memory counters. A project whose structure is refused has nothing to validate: with the switch on, the refusal is logged as `{"event":"node_memory_refused","project","code"}`, once for each load that is not tried again. The desktop app has the same switch in its settings and shows the message as well ([`DESKTOP.md`](DESKTOP.md)).

`--host` takes `127.0.0.1` (default) or `0.0.0.0`, which listens on every interface for a container whose port is published on host loopback only; Host/Origin checks are unchanged, and worker callbacks and `imageUrl` still use `http://127.0.0.1:<port>`, so no other address is accepted. See "Docker" in `README.md`.

The backend serves the built viewer. For frontend development, `npm --prefix web run dev` proxies `/api` to port 3847. No frontend call mutates design data.

## Embedding the server: `fagent_server::embed`

The `fagent-server` binary and other in-process hosts (the desktop app, [DESKTOP.md](DESKTOP.md)) use the same library API; the binary only adds flag and environment parsing, startup messages and Ctrl-C handling.

- `StorageOptions::Sqlite { data_root }` or `StorageOptions::Postgres { config, data_root }`, with `open()` returning the `Storage` exactly as `fagent-server` opens it (SQLite creates and locks the root; PostgreSQL initializes the runtime schema when it is missing).
- `probe_sqlite(data_root, open)` reports `Missing`, `Available { projects }`, `Locked` or `InUseByThisApp { projects }` (the root the host has open, answered from its live `Storage`). It creates no root, lock file or project and opens no SQLite connection; it only takes and releases a shared lock on an existing `.instance.lock`. A backend opening the root in that instant fails with `DATA_ROOT_LOCKED`; a host that opens a root right after probing it should retry the open once.
- `probe_postgres(config)` connects once with the configured limits and runs catalog and count queries in a read-only transaction, all under one deadline (`DATABASE_OPERATION_TIMEOUT_MS`, at most 10 s; a server that accepts but never answers is dropped then): `Ready { server_version, projects }` or `Uninitialized { server_version, schema_exists }`, or a client-safe error that never echoes the URL but tells a refused user or password, an unknown database, a missing password and a connection that requires TLS apart. It never creates a schema, table or project.
- `ServerHandle::start(state, bind)` (or `serve` on an already bound listener, `serve_public` for the public viewer router) serves on the caller's tokio runtime; `local_addr()` reports the bound port; `stop()` begins shutdown of the `AppState` (its event streams end) and waits up to `SHUTDOWN_GRACE` (3 s) for open requests, so an MCP tool call in flight still gets its answer; it then ends the state's MCP Streamable HTTP streams (an idle MCP session stream stays open until then) and waits up to 0.5 s for connections to close. Last, it closes the MCP sessions, which would otherwise keep the `AppState` and the storage's lock until their idle timeout (minutes). It reports `Drained` when every connection closed before that, `Aborted` otherwise, or the listener's own error; with an MCP client connected a stop therefore takes about 3 s. The port is closed when it returns. `Aborted` stops only the accept loop: a request still running keeps its connection and its `AppState` clone until it ends. After `Drained` too a tool call that took longer than the grace period may still run: its answer is cut off, but it keeps the state and the storage until it ends, and can commit. Dropping a handle without `stop` leaves the listener running. `fagent-server` does not use `stop`: on Ctrl-C it begins shutdown and exits once requests finish or after the grace period, as before.
- `AppState::replacing(&old, config)` makes the state that follows `old` over the same `Storage` (another port, MCP off). Both send events to one channel, so a commit of a tool call that outlived the stop of `old` reaches who follows the project on the new state; with `AppState::new` nobody would be told until a later commit.
- `AppState::stop_jobs(grace)` stops the render-job runner before a host replaces its `AppState` over the same `Storage`: new and queued renders fail with `RENDER_STOPPED` (503, retryable) and the running job finishes or fails at its own deadline. `fagent-server` never calls it.
- `LocalViewer::new(state)` reads projects, designs, fonts and assets for a viewer in the same process, and follows changes. `view(project, version)` answers the latest revision as the immutable `ReadView` that node memory publishes (no JSON, no second copy), or `Unchanged` when it still is `version`. `follow(project, revision)` replays the durable log after `revision` and then streams commits, from the same typed events the SSE routes send. It ends when the `AppState` shuts down; the host continues from the last revision on the next one. The state's timer for idle projects ends then too, and keeps neither the state nor the storage open. `resident_memory()` lists the projects node memory holds (`ResidentMemory { projects: [{ project_id, bytes }], total_bytes }`, by ID) from counters alone, so a host may poll it; `unload_project(id)` drops one and reports whether it was there. A batch in flight still commits, a held view stays valid for its holder, and the next access loads the project again.
- `port_probe(port)` reports `Free` (a bind on `127.0.0.1:<port>` succeeded and was released, and nothing accepts there), `InUse { fagent }` or `Denied`. `fagent` is set when the listener answers `GET /api/v1/viewer` with `server: {name: "FAgent", version}`, or with the older shape (a boolean `readOnly`, `version` unknown). A public viewer listener on the port shows as `InUse { fagent: None }`, because it rejects the loopback `Host`. Only IPv4 loopback is checked: the listener binds `127.0.0.1`, so a listener on `[::1]` alone does not conflict. It never signals or stops the owning process.

## Page scene batches

`GET /api/v1/projects/{project}/scenes?pageId=<id>&revision=<n>&offset=0&limit=4`
returns `{projectId, revision, pageId, jobs, nextOffset, total}`. `jobs` contains
normal render job records, pending or cached ready; poll `/api/v1/jobs/{jobId}`
until every job leaves pending before requesting `nextOffset`. Following pages
reaches every direct child frame, including pages with more than eight frames.
Frames sort by numeric `sortKey`, then ID; nested frames and other pages are excluded.

Each batch reads one immutable snapshot and requires its exact revision. `pageId`
must identify a page. `offset` defaults to zero and may equal `total` (empty final
batch), but cannot exceed it. `limit` defaults to four and must be 1–4; oversized
values are rejected. Unknown or malformed query fields return `INVALID_REQUEST`.
Omit both `width` and `height` to use each frame's authored positive numeric size
(fallback 800×600 per missing/non-numeric dimension; a root `height:"hug"` always
follows its content), or supply both for a shared viewport. Existing render viewport/pixel budgets apply; theme/state are default,
scale is one. The scene routes serve the latest revision only; another revision returns `REVISION_UNAVAILABLE` with `currentRevision` (`render_frame` renders past revisions; see "Past revisions" below).

All selected frame inputs validate before queue admission. If the requested queue
or retained job capacity cannot fit the batch, admission returns retryable
`QUEUE_FULL` (HTTP 503, `retryAfterMs` and `Retry-After`) without partially enqueuing
the batch. Retry the same batch after that delay. Public requests share the usual
password/privacy gates and generated resource URL projection. The single-frame
`/scene` route is unchanged.

## Render backends: `RENDER_BACKEND`

`RENDER_BACKEND=chromium|vello` selects the job backend at startup; `--render-backend` wins
over the environment. Values are exact; anything else (including the removed `rust`) fails
startup with `RENDER_BACKEND must be chromium or vello`.

| Value | Compute | Frame/node PNG | SVG | Runtime needs |
| --- | --- | --- | --- | --- |
| `chromium` | Node worker: `layout-step` + Chromium text measurement | Canvas2D `renderer/` in Chromium | Rust `export_svg` | Node, Playwright, Chromium, `layout-step`, `worker/`, `renderer/dist` |
| `vello` | In-process `native::compute` | `vello_cpu` (`fagent-paint-vello` export), the viewer's encoder | Rust `export_svg` | the server binary only |

### Build-time default: `FAGENT_RENDER_BACKEND`

The default backend is fixed when the server is built. `FAGENT_RENDER_BACKEND=chromium|vello`
(unset or empty = `vello`) is read by every build entry point and compiled into the binary
(`RenderBackend::BUILD_DEFAULT`, `option_env!`); any other value fails the build.
`fagent-server --help` ends with the build's default. It also decides what is built and
packaged:

| Entry point | `vello` (default) | `chromium` |
| --- | --- | --- |
| `npm run build` / `npm run build:release` (`scripts/app.mjs`) | server and `web/` only | also `build:renderer` and `layout-step` |
| `scripts/native/build-release.sh` | server and viewer (Node only for `verify-runtime.mjs`) | also packages `worker/`, `renderer/`, Playwright, the browser, `layout-step` |
| `Dockerfile` (build ARG, from `compose.yaml` `FAGENT_RENDER_BACKEND`) | `debian:trixie-slim` runtime: server + `web/dist`, no Node or Chromium | Node runtime image with Playwright's headless shell |

Node is still needed to build `web/` in both cases. `RENDER_BACKEND`/`--render-backend` can
still pick the other backend at startup: `vello` always works, while `chromium` needs its worker
runtime. If `worker/cli.mjs`, `renderer/dist/index.js` or `layout-step` (`FAGENT_LAYOUT_BIN`, else
`<workspace>/target/debug/layout-step`) is missing from the workspace, startup fails with a
message naming `RENDER_BACKEND` and `FAGENT_RENDER_BACKEND` instead of failing at the first
render. Compose passes `RENDER_BACKEND` through only when it is set.

**`vello` is the default since 2026-12-28**; before, only the native release was built with it. To go
back, build with the other value, for Docker `FAGENT_RENDER_BACKEND=chromium docker compose build`.
Setting only `RENDER_BACKEND=chromium` is not enough on a `vello` image: that start fails as above.
Nothing stored depends on the choice, since computed scenes and PNGs live in the server's memory.
A `chromium` PNG leaves out vectors and dashes, draws only the first stroke of a list and holds at
most 16,000,000 pixels.

### `vello`

The scene contract, validation, strict resources (hash, shared image decode with EXIF
orientation and ICC→sRGB, readiness, `MISSING_GLYPH`/`.notdef`, color-font rejection), error
codes, draw counters, SVG readiness and PNG encoding live in `crates/paint-core`. `vello` paints
with fixed export options: glyph outlines (never the viewer's glyph atlas), Gaussian filter
shadows, no greeking/LOD, no culling. Its provenance `engineVersion` is
`fagent-paint-vello-0.1.2/vello_cpu-0.4.0`; its cache identity (`fingerprint::vello_pipeline`)
differs from `chromium`'s, so cached PNGs never mix. `vello_cpu` runs single-threaded
(`RenderSettings::default()` without the `multithreading` feature, SIMD level auto-detected)
inside the native lane; the multi-threaded raster needs the `ordered-channel` crate, which is
not vendored yet. Its pixels differ from Chrome's (text up to ~6.6% of pixels, 44/75 non-text
parity cases pass the strict gate); see
[PURE-RUST-EXPORT.md § Task 34](PURE-RUST-EXPORT.md#task-34--export-vello_cpu). The former
`rust` backend (tiny-skia, `crates/render`) was removed on 2026-11-17.

Native startup fingerprints compiled engine/lock/executable inputs without probing Node. It reads
the whole executable, which is why `Cargo.toml` optimizes `sha2` in debug builds too.
Native compute, frame PNG and node PNG/SVG exports do not start the browser worker.
Use a separate data root and the built binary, for example:

```sh
cargo build --locked --offline -p fagent-server
target/debug/fagent-server --render-backend vello --port 0 --data-root /path/to/separate-data
```

Exact project font bytes are required; missing glyphs use `.notdef` plus `MISSING_GLYPH`,
never implicit OS fallback. Unsupported color fonts/ICC spaces fail explicitly. A computed
scene can be ready while strict PNG fails; no image/file is supplied on that failure. Resource
readiness retains storage/decode observations. Original resource bytes are shared within an
export job; paint preparation still runs per scale. Native CPU work uses a single lane retained
until work ends, even after timeout; cancellation is cooperative, not a hard wall-clock kill
guarantee. Stable failure codes: `PIPELINE_MISMATCH`, `PIXEL_BUDGET`, `RESOURCE_NOT_READY`,
`SCENE_INVALID`, `CANCELLED`, `UNSUPPORTED_FEATURE`, `RESOURCE_LIMIT`, `TEXT_SHAPING_FAILED`,
`VALIDATION_FAILED`, `ENCODE_FAILED`. See [text parity](../spikes/native-render-parity/PARITY.md)
and [pixel parity](../spikes/native-paint-parity/README.md).

## Public viewer through Tailscale Funnel

Public sharing is disabled by default. Opt in with **both** `--public-viewer-port`
and `--public-viewer-origin`. The public port is a separate router sharing the
same projects and jobs; live event streams are opt-in (see
[Public live updates](#public-live-updates)). It has no MCP, project creation or
font import handlers. It permits GET/HEAD reads and POST to the sign-in route
and `/api/v1/projects/{project}/exports`, which creates files without changing
the authored revision. Other mutation methods and ambiguous encoded paths fail
closed, including requests carrying spoofed loopback or forwarded headers.
The local listener keeps its existing MCP and write access.

The public listener only serves projects marked `public`, including their
notes, assets, fonts, events and generated exports. A shared password, when
enabled, gates this public subset. Public viewers share rendering capacity with
local agents.

### Project visibility

Every new or existing project starts as `private` unless explicitly published.
On the local listener, use MCP `update_project` or
`PATCH /api/v1/projects/{project}` to set `privacy_status` to `public` or
`private`. The MCP arguments are `{"projectId":"<id>","privacy_status":"public"}`.
Project list, creation, metadata and HTTP snapshot responses include
`privacy_status`. Changing visibility leaves the authored design revision intact.

The public listener omits private projects from its list and returns 404 for
direct links, their resources and their render or export jobs. A viewer password
only grants access to projects marked public.

### Start the public listener

First identify your machine's HTTPS Funnel origin (for example
`https://machine.tailnet-name.ts.net`), then run an updated build:

```sh
npm run build -- --offline
FAGENT_PUBLIC_TRUSTED_PROXY_IP=127.0.0.1 npm run dev -- --public-viewer-port 3848 \
  --public-viewer-origin https://machine.tailnet-name.ts.net
# In another terminal; requires Tailscale Funnel enabled for your tailnet:
tailscale funnel --bg http://127.0.0.1:3848
```

Use the actual HTTPS origin with no path, query or credentials. To serve another
domain on the same public listener, set `FAGENT_PUBLIC_ALLOWED_ORIGINS` to a
comma-separated list of additional exact HTTPS origins, for example
`https://alternate.example.invalid`. The primary flag remains required. The list accepts at
most eight distinct origins including the primary; empty entries, wildcards and
invalid origins fail startup. Duplicate origins are ignored.

Public Host must match an allowed origin's exact authority (including any port);
a supplied Origin must match the origin selected by that Host. Cross-domain
Host/Origin pairs are rejected even when both domains are allowed. Navigation
and downloads may omit Origin; sign-in requires it. Both public flags must be
supplied together; nonzero public and local
ports must differ and fit in 16 bits. Port `0` is supported for isolated checks;
startup prints both actual bound ports. Both listeners use `--host` (loopback by
default) and shut down together on Ctrl-C, including open SSE streams.

**Point Funnel only at 3848, never at the local MCP port 3847.** The public
listener's route graph defines read-only access; Host, Origin, forwarding
headers and loopback peer addresses never grant local mutation privileges.
Public responses project generated scene font/asset, PNG, export and font
download links onto the request's matched HTTPS origin. Viewer sessions are bound
to that same origin; each domain signs in separately using a host-only cookie,
and adding another domain preserves existing primary-domain sessions.
Worker callbacks, cached jobs
and local MCP responses retain their loopback URLs. Viewer and HTML preview use
those public resources directly; authored strings are preserved.

### Public live updates

Public live updates are **off by default**. The public listener then refuses both
event streams (`GET /api/v1/events` and `GET /api/v1/projects/{project}/events`)
with 403 `PUBLIC_LIVE_DISABLED`, and `GET /api/v1/viewer` reports
`liveUpdates:false`, so the viewer opens no `EventSource`, shows no reconnect
warning and hides "Follow agent". A public page shows the revision current when
it loaded; reloading shows newer changes. The status bar reads "Reload for
latest". Snapshots, scenes, resources, exports and job polling are unchanged.
The local listener always serves live updates.

To restore live public updates, set `FAGENT_PUBLIC_LIVE_UPDATES=on` or pass
`--public-viewer-live-updates on` (the flag overrides the variable). Accepted
values are `on`/`off`, `1`/`0` and `true`/`false`; an empty variable means off and
any other value fails startup. The flag also requires both public viewer options.
Startup prints `live updates on|off` on the public viewer line. Native runtimes read
the variable from their server environment file, and `compose.public-viewer.yaml`
passes it through from the host; Kubernetes needs it added to the container
environment.

### Public viewer password

Use the MCP tools on the local listener (3857 with PostgreSQL Compose).

| Tool | Arguments | Effect |
| --- | --- | --- |
| `set_public_viewer_password` | `{"password":"<shared password>"}` | Requires the new password and revokes existing sessions. Pass `{"password":null}` to return to open access and revoke existing sessions. |
| `list_public_viewer_sessions` | `{}` | Lists active session IDs, IP addresses, browser user agents, and issuance and expiry times in Unix seconds. |
| `revoke_public_viewer_session` | `{"sessionId":"<id from list>"}` | Revokes that browser session. |

The sign-in form sets an HTTPS-only, HttpOnly cookie containing a signed JWT
for 90 days. SQLite and PostgreSQL persist session records and a token digest.
The password is stored as a salted hash. If a valid cookie is used from a
different IP, the server revokes its session and requires sign-in again. This
also applies when a device switches networks and its public IP changes.

For a direct connection the server uses the TCP peer IP. Behind Funnel, set
`FAGENT_PUBLIC_TRUSTED_PROXY_IP` to the single proxy peer address **as seen
by FAgent**. The listener accepts a single valid `X-Forwarded-For` address
from that peer. Tailscale's HTTP reverse proxy replaces the incoming header
with the original client IP. Keep the host port on loopback and restrict
access to the proxy hop. For Docker, follow the [Compose runbook](COMPOSE-POSTGRES.md#public-viewer).

For Docker, the default `compose.yaml` remains local-only. Opt in with the
additional override file and rebuild the image to include this feature:

```sh
FAGENT_PUBLIC_ORIGIN=https://machine.tailnet-name.ts.net \
  docker compose -f compose.yaml -f compose.public-viewer.yaml up -d --build
tailscale funnel --bg http://127.0.0.1:3848
```

`FAGENT_PUBLIC_PORT` changes the public host/container port together (default
3848); `FAGENT_PORT` continues to set the local port (default 3847). Both
ports publish on host loopback only. The override replaces the container command
and adds the public mapping while retaining the local mapping and existing data
volume. Do not start another native/container instance on the same data root.
The commands above change the running service only when you explicitly run them.
Funnel setup, tailnet policy and DNS/TLS are managed by Tailscale; see its
[Funnel CLI reference](https://tailscale.com/docs/reference/tailscale-cli/funnel).

## Connect an MCP client

Configure a Streamable HTTP server URL, for example the following client-neutral JSON shape (the surrounding configuration key varies between clients):

```json
{"type":"http","url":"http://127.0.0.1:3847/mcp"}
```

Clients initialize the MCP session, send `notifications/initialized`, retain the returned `Mcp-Session-Id`, and use `tools/list` / `tools/call`. The SDK transport supports JSON and SSE results; SSE starts with an empty priming event which is not a JSONRPC result. Concurrent JSONRPC requests must use distinct IDs. The server advertises its tools with explicit schemas and validates those schemas at runtime. The tool count grows between releases, so `tests/tool_names` and `docker/smoke.mjs` check `tools/list` by name, never by count. Every published `inputSchema` is a plain top-level `"type":"object"` with no top-level `oneOf`/`anyOf`/`allOf`/`not`: MCP requires the object type and the Anthropic API rejects top-level combinators, so one such schema makes clients like Claude Code drop the whole tool list (`tests/tool_schemas.rs` guards this). A schema rejection is `INVALID_REQUEST` naming the first failing field as a path in the message and in `error.field` (`idempotencyKey`, `operations[3].kind`), with `opIndex` for a batch operation (a batch lists its further failures too, see "Several failures of one batch" below); this also covers the operations read from an `apply_batch_file` JSON file, so a bad operation in the file is not mistaken for bad call arguments. When no variant of a strict multi-form schema matches (`apply_batch` operations or source, `render_frame` modes, `import_asset` sources, operation kinds), the report comes from the variant of the operation `op` the caller named, then the variant that accepts the most of the fields sent, then the one that failed deepest; variants that tie list the accepted operation kinds, types, field sets (`send one of operations, source`) or conflicting fields (`send only one of base64, path`); a field no tied form accepts is reported as unknown on its own. A field every tied form needs is named as the field (`projectId`). Key names are echoed at most 64 characters long, values never; an empty key or one containing `.`, `[`, `]`, `"` or a control character is quoted (`["a.b"]`), with control characters escaped (`\n`, `\u0085`). `import_assets` item rejections use the request path (`items[1].mediaType`). A request-level rejection with no single failing field (neither `operations` nor `source`) omits `error.field`; clients then rely on the message. Domain failures are tool results with `isError:true` and `structuredContent.error`; protocol failures remain MCP JSONRPC errors.

Protocol 2026-07-28 is also supported (`server/discover` lists every version rmcp knows). It has no `initialize` and no session: each POST carries the `MCP-Protocol-Version: 2026-07-28` and `Mcp-Method` headers (plus `Mcp-Name` with the tool name or resource URI for `tools/call` and `resources/read`) and `params._meta` with `io.modelcontextprotocol/protocolVersion` and `io.modelcontextprotocol/clientCapabilities`. That revision requires SEP-2549 cache hints on list and read results, and clients such as Claude Code reject the whole catalog without them. `tools/list`, `resources/list`, `resources/templates/list` (always empty) and `resources/read` therefore return `ttlMs: 300000` and `cacheScope: "private"` (`src/cache_hints.rs`): the catalog is fixed for the process lifetime and the server answers one local user, so a client may reuse it for five minutes. The hints are sent on every protocol version, because older revisions accept extra result fields; rmcp still strips `resultType` for them (`tests/protocol_2026.rs`).

Every session pays for the whole `tools/list` before its first call. `tests/tools_budget.rs` is the one size budget for it (total and per tool, both printed with `--nocapture`) and also checks that `tools/list` publishes exactly the catalog (`fagent_server::catalog_tool_names()`). A change that adds or grows a tool records the bytes before and after; feature tests measure only what their feature adds.

### `get_selection` (desktop app only)

A host with a window adds this tool with `AppState::with_selection(provider)`; `AppState::replacing` keeps it. `fagent-server` has no window: its `tools/list` stays the same to the byte and a call is `UNKNOWN_TOOL` (`tests/selection_tool.rs`). It takes no arguments and answers `{projectId, projectName, pageId, frameId, nodeId, name, revision}` of the tab in front. Every field is always there: with nothing selected `frameId`, `nodeId` and `name` are `null`, with the project library in front or no tab all of them are. `nodeId` may be a node inside an instance (`card/title`), with the name it has in its component. `revision` is the one on screen; it can be behind the latest one while the window is hidden. The tool adds 475 bytes at the end of `tools/list`.

### `apply_batch` concurrency (Task28 I3)

`apply_batch` and `apply_batch_file` take `{projectId, idempotencyKey, operations|source|path,
expectedRevision?, strict?, pageIds?, dryRun?}`. Commits apply in writer order and the last
writer wins per property: a top-level props key (`merge:true` still deep-merges inside it),
and a node's `(parentId, position)` as one property. `expectedRevision` is optional and names
the revision the batch is based on; a stale one never rejects. When it is older than the
current revision the success result adds `concurrent` (≤20 `{nodeId, key, revision}` sorted
by node and key: writes of later commits that this batch overwrote; `key` is a props key,
`placement`, `created` or `deleted`, or `token`/`style`/`note` for those ids) and
`concurrentTotal`, computed from durable commit history so every engine and commit path
reports the same pairs (history keeps no id map, so another commit's `duplicate_subtree`
lists only its copy root as `created`, plus `placement` without `parentId` or with `index`);
history no longer retained (or over 1,000 commits / 8 MiB) gives `concurrentUnknown: true` instead. Renumbered siblings are a side effect, never a pair.
Only invalid batches reject: missing/deleted nodes or parents, cycles, components in use,
schema/props/validation errors, virtual-child writes and limits; their errors name the node,
field and current value. `strict:true` (requires `expectedRevision`) keeps the optimistic
check: without `pageIds` the revision must be current, with `pageIds` the page guard of
`docs/PAGE-CONCURRENCY.md` applies; both reject with `REVISION_CONFLICT` and
`changedSince` (with `conflictKeys`, the keys the later commits wrote that this batch also
writes; see `docs/SERVER-OPERATIONS.md`). Without `strict`, `pageIds` is recorded but
guards nothing. A revision ahead of the project is a conflict in both modes. Idempotent
replay precedes every check and returns the stored result, `concurrent` included.
`import_asset` keeps its exact
`expectedRevision`. Storage stages every batch in the in-memory project (`NodeMemory`, always
on), checks the page guard and history on its views, and persists only the rows that changed
before publishing; a cold project is loaded on first access. A batch
is validated from its delta only: each operation is checked right after it applies (op index
kept), then the end-of-batch rules (notes, links and flows, properties under every theme,
animation triggers, components and instances, expanded-node limit) run on the changed rows
and the nodes that depend on them, never on the whole project. Accept/reject equals the full
validator on a valid project. When a batch has several end-of-batch errors, which one is
reported first may differ from the full validator; per-op errors keep their op index. Stored
data that fails validation is still served, and a defect in it rejects a batch only when the
batch changes it or a node that depends on it; `--validate-on-load` reports it. Latest-revision full snapshots (`/snapshot`,
export, `get_edit_context`) are copies of the resident project when its revision matches the
database identity; a cold project is loaded on that read. `get_changes` reads the database; a past revision (Task 39) rewinds the latest full snapshot with before-images read from the database. A PostgreSQL identity carries no
asset readiness, so a binary deleted directly in the database stays "ready" for a resident
project until it is reloaded (idle time, import, restart).

A resident project leaves RAM after 60 minutes without a read or a batch, or earlier, least
recently used first, while the resident projects together exceed 2 GiB. One whose current view is
held, such as a project open in a tab of the desktop app, is in use: both rules pass over it, the
budget does not count it, and its 60 minutes start when the last holder lets go (to within a
minute). Reads and batches apply the two rules at most once a minute, and every `AppState` runs a
timer that does so while there are none. Node ids are never reused, so an agent that creates and
deletes nodes leaves dead ids behind (about 170 bytes each): once they outnumber the live nodes by
4096, the next batch builds the indexes again without them. It shares every node with the view it
replaces, so an open project is never held twice for it.

Start with `create_project`, then `apply_batch`, and read `get_outline` before requesting a scoped `get_subtree` or `get_design_context`. Use `find_nodes` to locate a node by name, text, kind, ID or parent in one call; `get_outline {nodeId:<page>, depth:1}` or `find_nodes {parentId:<page>, kinds:["frame"]}` lists a page's root frames in one call; add `properties:["x","y","width","height"]` to the outline to get those authored props on each entry as `props` (the outline carries no props without `properties`). Text requires explicit font/style properties as described by storage validation; the bundled font ID is `font_bundled`. Mutations require a stable `idempotencyKey` and ordered operations; send `expectedRevision` from the read the batch is based on (see "`apply_batch` concurrency" above). Retry exactly the original body after a lost response. A changed body with the same key receives `IDEMPOTENCY_KEY_REUSED`; with `strict:true`, a stale revision with a new key receives `REVISION_CONFLICT` and `currentRevision`, plus `changedSince` (see "Changes since a revision" below). `apply_batch` takes JSON `operations`, OCD `source` (`skill://fagent/ocd.md`), or both: the compiled source runs first in the same atomic batch, within the 500-operation and 2 MiB limits, and the result lists up to 200 generated node IDs as `autoIds` (`{"<line>":"<id>"}`); above 200 it has only their number, `autoIdCount`, so give a node to edit later an explicit `#id` or look it up with `find_nodes`. `update_node` sets top-level props; with `merge:true` its `props` are a JSON merge patch (RFC 7386: objects merge, `null` deletes, other values replace; an object holding `tokenId`, `styleId` or `type` replaces as one value).

### Batch files and multi-asset imports

Every MCP write is a round trip, so large or iterative work should move its payload through
the project's inbox (`<data-root>/<slug>/inbox`) instead of the conversation.
Over MCP only, `list_projects` and `create_project` add each project's absolute, canonical
`inboxDir` when an inbox root is configured (SQLite data root, or PostgreSQL `--data-root`);
creating a project creates the directory on both engines. If that fails (a read-only root) the
project is still created and `create_project` returns no `inboxDir`. `list_projects` creates
nothing, so a client creates the directory if it is absent (a PostgreSQL project from before
this), and leaves `inboxDir` out where the server would refuse to create it: behind a symlink
or a file, or below a directory it may not write. The HTTP API and the public viewer listener
never return it. Both engines may use one data root: for SQLite a slug whose directory holds
nothing but an inbox is free, and a project made there keeps the files in it.
`apply_batch_file {projectId, idempotencyKey, path, expectedRevision?, strict?, pageIds?, dryRun?}`
reads one file from that inbox: `path` is inbox-relative or absolute inside the inbox;
traversal, symlinks and special files are rejected (`PATH_REJECTED`), and the file is capped
at 2 MiB. A name ending in `.ocd` (any case) is read as UTF-8 OCD source (a leading BOM is
ignored) and handled exactly like inline `source`: `SOURCE_PARSE_FAILED` and errors on a
compiled operation carry the file's `line`/`column`. Results list the generated IDs as
`autoIds` `{line: id}`, above 200 only their number as `autoIdCount`, also for `dryRun` and replays. Every other
name is read as a pure JSON operation array (1–500 operations), as before; there is no
extension allow-list, so existing `ops.json`-style callers are unchanged. The idempotency hash
covers the canonical request (for `.ocd`, the compiled operations), never the filename: the same
key with the same content replays, with changed operations it returns
`IDEMPOTENCY_KEY_REUSED`; an edit that compiles to identical operations (a comment) replays.
The recommended loop is: write the file, call the tool, and on an error fix the reported line
and call again. A dry run is not part of it: it runs the same validation as the commit, and an
invalid batch commits nothing and leaves its idempotency key unused on both engines.
`dryRun:true` is for seeing which IDs a destructive or uncertain edit would change (above 20,
its `collateralIds` name what the edit does not); its `diagnostics` is always empty, and it
never reports `concurrent`. Storage-level `read_batch_file_operations` stays
JSON-only. Both engines read the same inbox: SQLite under its data root, PostgreSQL under
`--data-root` / `FAGENT_DATA_ROOT` (`Storage::with_inbox_root`), with identical request
checks, containment, cap and parsing; only a `Storage` built without an inbox root returns
`STAGING_UNSUPPORTED`. The server binary always has one: PostgreSQL, like SQLite, refuses to
start without a data root and prints the inbox location at startup. Each `STAGING_UNSUPPORTED`
message names `--data-root` / `FAGENT_DATA_ROOT`, and each `PATH_REJECTED` inbox message says
to copy the file into `inboxDir` from `list_projects`.

Image assets record their natural `width` and `height` (PNG, JPEG and WebP `VP8`, `VP8L` and
`VP8X` headers, parsed by `fagent_storage::image_size`); an import over 40 million pixels fails
at `bytes`. A JPEG or WebP whose header gives no size is still accepted, without one. Assets
imported before JPEG and WebP sizes were recorded keep `null` in storage and read with the size
from their binary in `list_assets`, snapshots and asset reads (no migration); old bundles with
those `null` sizes still import.

### SVG markup and files as vectors

`create_node` of kind `vector` takes `svg` among its `props` (`svg=` in OCD, on `icon` too; Task 61).
A value that begins with `<`, after white space, is SVG markup; anything else names a file in the
project's inbox:

```ocd
icon#search stroke=$ink svg=search.svg
icon#play svg="<svg viewBox='0 0 24 24'><path d='M8 5v14l11-7z'/></svg>"
```

Once the OCD and JSON operations of a batch are together, the server replaces `svg` with the props it
converts to: `path`, `viewBox`, `fillRule`, paint, size and opacity. This holds for a commit, a
`dryRun`, a batch with `pageIds` and a batch file alike. Storage, history, reads and errors have
neither `svg` nor the markup.

- **Files** follow the rules of batch files, with the same codes: a regular file, inbox-relative or
  absolute inside the inbox, else `PATH_REJECTED` (traversal, symlinks) or `FILE_NOT_FOUND`;
  `STAGING_UNSUPPORTED` without an inbox root. They are UTF-8 (a leading BOM is ignored), and one that
  several nodes name is read once.
- **Limits:** 64 KiB, 1,024 elements, 32 levels, 64 attributes per element and 32 namespace
  declarations for each SVG; 2 MiB of markup for each batch, every use of a file counted. The result
  has the limits of [any vector](CONTRACT.md#vectors).
- **Errors** have the field `props.svg`, `nodeId`, `opIndex` and, in OCD, `line` and `column` of the
  statement. The message names the element and its line in the SVG. Several wrong icons are told
  together (`otherErrors`). `svg` on another kind fails, and so does `update_node` (`@set x svg=`):
  set `path`, or delete the node and create it again.
- **Beside `svg`** the props of a vector stay as written, `component` included, but for the paint (see
  "Color"). `path`, `viewBox` and `fillRule` come from the SVG and are refused.
- **Size:** `width` and `height` of the `<svg>`, as plain numbers or `px`, become those of the node when
  they differ from its view box and the line gives neither. So a file of Material Symbols, which draws
  on 960×960, comes in at 24×24.
- **Color:** when all visible paint is one color, or none is given, the icon takes the color of the
  line, whether that says `fill` or `stroke`; a stroke keeps the width, cap and join of the file. Without
  one on the line it keeps the literal of the file, else it is stored as `#182230`. A picture in several
  colors keeps them, and what the file gives no color is black in it. A `fill` in `animations` is refused
  for a file that only strokes, unless the line gives a fill and a stroke color: a stroke color cannot be
  animated, so give a state a `stroke` or animate `opacity`.
- **Opacity:** one `opacity` around everything becomes the node's, unless the line has its own. On a
  part of the picture it becomes a factor of the paint there; it is refused where shapes inside meet,
  judged by their boxes, or have a fill and a stroke, because they would show through each other.

**Result.** The batch result has `svg:{"stroke":[…],"fill":[…]}`: the IDs of the created icons by the
key that recolors them, on the node and on instances. An icon that fills and strokes is in both lists,
one with several colors in neither. The first 20 icons are listed; when there are more, `count` has
their number. Without any, `svg` is absent. The other key does not recolor: `fill` on an outline icon
fills what its lines enclose, and `stroke` on a solid one adds an outline one view box unit wide.

**Replay.** The idempotency hash covers the converted operations. The same key with the same file, or
with one that converts to the same props, replays; with another drawing it is
`IDEMPOTENCY_KEY_REUSED`. `svg` in the result is made from the request, as `autoIds` is, so a replay
lists the same. When the file is gone, a replay fails with `FILE_NOT_FOUND`.

**Refused,** with the element and its line, because the vector would be another picture:

- every element but `svg`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`,
  `title`, `desc`, `metadata`, `clipPath` and a `defs` with nothing else in it: `use`, `style`, `image`,
  `text`, gradients, `mask`, `filter`, a nested `svg`, HTML;
- `style`, `script` and animations also inside what is left out, because they act on the whole file;
- a `clip-path` that cuts something off, is no plain rectangle or is on the `<svg>` (see below);
- any other `url(…)`, `mask`, `filter`, `marker-*`, `mix-blend-mode`, a background of the `<svg>`; in
  `style` also with `-webkit-` before the name;
- lengths in `%` or with a unit other than `px` (those of the `<svg>` itself are left out instead), a
  `transform` on the `<svg>`, a `transform-origin` other than `0 0`, a `transform-box` other than
  `view-box` where something is transformed;
- a `preserveAspectRatio` other than `xMidYMid meet` when `width` and `height` have another ratio than
  the `viewBox`: a vector is drawn whole and centered;
- `requiredExtensions` and `systemLanguage`, which show an element only to some;
- on a stroke: an uneven scale, more than two dash lengths or one over 10,000 units of the view box, and
  `stroke-dashoffset`, `pathLength`, `vector-effect`, `paint-order` or a miter limit other than 4 where it
  would show (the `stroke` of a vector takes longer patterns, `dashOffset` and `miterLimit`, but they
  are not read from files);
- a `<!DOCTYPE>` with declarations of its own (`[…]`), for something else than `svg`, or a second one; an
  XML stylesheet.

Comments, classes, event attributes and shapes that paint nothing are left out without an error. So is
what drawing programs add around a picture without changing it:

- **A clip that cuts nothing off,** as Figma puts one around everything. All ink inside the element,
  strokes with their width included, has to lie in the clip, give or take a thousandth of the longest
  side of the view box. A clip the size of the view box is not enough by itself: a vector also paints
  what lies outside of that. The `clipPath` has one child, a `rect` without radii or a `path` or
  `polygon` that is a rectangle; transforms are followed, turned ones too. A `clipPath` that nothing names
  can hold anything.
- **Elements and attributes of other namespaces,** with everything inside, as Inkscape, Sketch and
  Illustrator write them.
- **A plain `<!DOCTYPE svg …>`** before the `<svg>`, with or without `PUBLIC` or `SYSTEM`. What it names is
  never loaded.

### Asset sources, sizes and URL import

`import_asset` takes exactly one source: an inbox `path` (preferred), inline `base64`, a
public https `url`, or `sourceProjectId` with `assetId` or `fontId`. An asset or font may be
up to 24 MiB (`MAX_ASSET_BYTES`, fixed: it also bounds reads of stored assets and bundle
validation). `base64` stays at 10 MiB decoded (13,981,016 characters) because the request
body is capped at 15 MiB; larger files come from `path`, `url` or a copy. Servers before
Task 56 reject bundles that hold an asset over 10 MiB (`BUNDLE_INVALID`).

With `url` the server downloads the file itself (`crates/server/src/url_fetch.rs`), still with
the declared `mediaType` (and optional `font`). Only `import_asset` takes `url`;
`import_assets` items reject it at `items[<i>].url`. The rules, checked before any byte is
sent and again on every redirect:

- https only; `http`, `file`, `ftp`, `data` and other schemes, URLs with credentials and URLs
  over 2,048 characters are rejected.
- Every address the host resolves to must be public: no loopback, private (10/8, 172.16/12,
  192.168/16), CGNAT (100.64/10), link-local (169.254/16, fe80::/10), unique-local
  (fc00::/7), multicast, reserved, documentation, benchmarking, unspecified, IPv4-mapped or
  NAT64 address. IPv6 must be global unicast (2000::/3, minus 2001::/23, 2001:db8::/32,
  2002::/16 and 3fff::/20). One blocked answer rejects the host. IP literals in any form
  (`2130706433`, `0x7f.1`) are normalised and checked the same way. The name is resolved once
  per request and the connection uses only the vetted addresses, so a DNS answer cannot change
  between the check and the connection. On DNS64/NAT64 networks a public host that resolves
  only into 64:ff9b::/96 is refused (fail closed). Because the check runs on resolver answers,
  `URL_REJECTED` versus `URL_FETCH_FAILED` reveals whether an internal name resolves.
- At most 3 redirects (301, 302, 303, 307, 308); each target is checked again and https never
  redirects to http. The final answer must be `200`.
- No proxy (proxy environment variables are ignored), no cookies, no `Authorization`,
  `Cookie` or `Referer` header; `User-Agent: fagent-asset-import`, `Accept` limited to the six
  asset types, `Accept-Encoding: identity`. A compressed response (`Content-Encoding`) is
  rejected; nothing is decompressed.
- `Content-Type` must be absent, `application/octet-stream`, the declared `mediaType` or a
  common alias of it (`image/jpg`, `font/sfnt`, `application/font-woff2`, …); `text/html`,
  `image/svg+xml` and the rest are rejected. The first 64 bytes must carry the `mediaType`
  signature; storage checks the whole file again.
- A `Content-Length` over 24 MiB is rejected before the body is read, and a body without one
  stops at the first chunk that crosses 24 MiB.
- 10 s to connect and 30 s for the whole download, redirects and body included; at most four
  downloads, and at most four blocking DNS lookups, run at once per server; waiting counts
  against the 30 s. An unknown `projectId` fails before anything is downloaded.

Errors name `field: "url"` (or `mediaType` for a signature mismatch) and never repeat the URL's
path or query: `URL_REJECTED` for a policy refusal (nothing is downloaded), `URL_FETCH_FAILED`
for DNS, connection, TLS, timeout or a non-200 status (which the message names), and
`VALIDATION_FAILED` for a size or signature failure. Replay hashes content, never the source:
a retry under the same key downloads again and replays when the bytes are unchanged, returns
`IDEMPOTENCY_KEY_REUSED` when they changed, and fails like the first call when the download
fails. For the same reason `expectedRevision` is checked only after the download: a stale
revision is told apart from a retry of a committed import only by the stored request hash,
which covers the downloaded bytes, so a stale request or a retry fetches the URL again (within
the limits above) before it returns `REVISION_CONFLICT` or replays. Operators who must not make outbound requests start the server with
`--url-import off` or `FAGENT_URL_IMPORT=off` (default on), which rejects every `url` with
`URL_REJECTED`.

`import_assets {projectId, expectedRevision, idempotencyKey, items:[…]}` imports 1–50 assets
(24 MiB each, 64 MiB in total) in one call and commits them atomically as **one** revision.
The 64 MiB total is reachable only with `path` and copy items: the MCP request body is
capped at 15 MiB, so `base64` items together stay below about 11 MiB of bytes.
Each item takes exactly one source with the same rules as `import_asset` except `url` (`path`
in the inbox, preferred; `base64`; or `sourceProjectId` with `assetId` or `fontId`), plus `mediaType` and an
optional `font` registration for path and base64 items. It is a separate tool rather than an
`items` array on `import_asset` so neither tool's published shape or result is conditional;
items are published as a flat object and validated strictly per item. Any invalid item fails
the whole call and nothing is written: the error's `field` and message name `items[<i>]`. A
font ID may be registered by one item only; identical bytes in two items share one asset. The
result has the commit fields at the top level (`projectId`, `committedRevision`, `changedIds`,
`replayed`, …; `apply_batch` and `import_asset` share them, and a batch may add the optional
`deletedNoteIds`: sorted, omitted when empty, listing the notes removed with deleted nodes,
except notes recreated later in the same batch, and `idMap` of `duplicate_subtree`) and `items: [{asset, font?}]` in request order. `expectedRevision` must be
current, as for `import_asset`; replay hashes the media types, content hashes and fonts in
order, never sources or paths. A one-item call is the same canonical request as
`import_asset`. History stores one internal `import_asset` entry per item, which bundle
validation and `concurrent` accept.

`render_frame` accepts either `{projectId,revision,frameId,viewport,waitMs?,...}` or `{projectId,jobId,waitMs?}` for polling. Its published `inputSchema` is the flat union of both shapes with only `projectId` required; the server still validates the strict two-mode form, so mixing fields of both modes, neither mode or an unknown field returns `INVALID_REQUEST`. Render responses include a job ID and status. `revision` may be an earlier revision within the rewind window (see "Past revisions" below).

Reusable masters, instance expansion, reference contexts and virtual read/write
boundaries are specified in [Components and instances](COMPONENTS.md).

Scene is opt-in (`src/render_response.rs`): the MCP response is the job record without `scene`, the computed node/line/font/asset tree that is tens to hundreds of KB for a real frame. It keeps `jobId`, `status`, `projectId`, `revision`, `frameId`, `sceneKey`, and once the job has left `pending`, `provenance`, `diagnostics`, `readiness`, `imageUrl`/`image` (PNG dimensions) or `error`. Its size grows with fonts, assets and diagnostics, not with node count (a 300-node frame: about 3.6 KB for the whole `tools/call` result, against 88 KB with the scene; `tests/render_response.rs`). Read bounds and text lines with `inspect_layout` for that `sceneKey`, which pages and selects fields. Alternatively, pass `includeScene: true` (boolean, accepted in both modes, default `false`) to receive the full record exactly as before. `includeScene` is the only field added to the published schema. The job table, `get_design_context` and `inspect_layout` are unaffected, and the HTTP `/api/v1/jobs/:id` route that the viewer reads still returns the full record.

Bounded wait: `waitMs` (integer 0–10,000, default 0) is accepted in both modes; out of range or not an integer, the call returns `INVALID_REQUEST`. Absent or 0 returns the job record immediately, byte for byte as before. Otherwise the call returns as soon as the job leaves `pending` (`ready` or `failed`), or the record as it is when `waitMs` elapses (still `pending`; poll again). The response has the same shape either way; there is no extra field telling a timed-out wait apart. On the enqueue form the call makes or reuses the job and then waits for it like a poll, so a render usually takes one call; if its record is evicted meanwhile, the job is made again while time is left. In a poll, the project check and `JOB_NOT_FOUND` happen before waiting, and a record evicted during the wait returns `JOB_NOT_FOUND`. Waiting parks on an in-process completion signal: it holds no storage handle, read transaction, blocking thread or job-table lock, so reads and commits proceed meanwhile. A server shutdown ends every wait at once with the current record. Use `waitMs` instead of tight polling, including on the job IDs that `get_design_context` returns; with `viewports` that read also takes a `waitMs` of its own (see its multi-viewport section below). The HTTP `/api/v1/jobs/:id` route is unchanged and does not wait. Ready PNG metadata includes HTTP URI, MIME, pixel dimensions and actual Node/Chromium versions. No project filesystem paths are returned. `inspect_layout` reads bounds and line lists from a job/scene key; it does not recompute layout or provide a deeper rule explanation. Its paging and field selection are described in the next section.

## Inspecting a scene: `inspect_layout`

`inspect_layout` takes one of two argument shapes; as for `render_frame`, the published
schema is their flat union and a call that mixes them returns `INVALID_REQUEST`.

```json
{"projectId":"p_example","revision":7,"frameId":"home","viewport":{"width":390,"height":844}}
{"projectId":"p_example","jobId":"j_…","sceneKey":"…","fields":["bounds"],"limit":100}
```

The first shape is one call instead of a render, a poll and a read (see "A frame in one
call"). The second reads an existing job at once and answers with node objects.

| Field | Meaning |
| --- | --- |
| `projectId`, `jobId`, `sceneKey` | The second shape; the job must belong to the project and carry that scene key, otherwise `INVALID_REQUEST`. |
| `projectId`, `revision`, `frameId`, `viewport` | The first shape, with optional `theme`, `state` (as in `render_frame`) and `waitMs` (0–10,000, default 10,000). |
| `nodeIds` | Optional, ≤200 IDs; only those scene nodes are returned (unknown IDs are ignored). |
| `fields` | 1–2 of `bounds`, `lines`; default both. Order and duplicates do not matter. Every node always has `id`. |
| `limit` | 1–200 nodes per page, default 200. |
| `budget` | 1,024–65,536 bytes of `structuredContent` per page. With a job, **omitted means no byte cap**, which is the v1 behaviour; with a frame it means 65,536. A single node larger than the budget returns `CONTEXT_ITEM_TOO_LARGE`. |
| `cursor` | `nextCursor` of the previous page; repeat the scene arguments and `nodeIds` unchanged (`fields`, `limit` and `budget` may change). |
| `diagnosticsOffset`, `diagnosticsLimit` | Page of the measured `TEXT_CONTENT_OUTSIDE_BOX` and `TEXT_CLIPPED_BY_ANCESTOR` items, counted together: 0–500 (default 0) and 1–500 (default 12, what the render record shows). Applied after the `nodeIds` filter; other diagnostics and the summary are always included. `diagnosticsPage {offset, limit, total, nextOffset}` is added when the items do not all fit on this page; when `budget` keeps none of the page's items, `nextOffset` stays at `offset` and `budgetTooSmall: true` says to retry with a larger budget. Not part of the node cursor. |

Response with a job: `schemaVersion, projectId, revision, sceneKey, status, nodes[{id, bounds?, lines?}],
diagnostics, truncated`, plus `nextCursor` **only when `truncated` is true**. Nodes are in
scene order; following `nextCursor` returns every selected node exactly once.
A `visible:false` node (or a descendant of one, below the scene root) takes no layout space:
it is reported with `hidden: true`, zero-size `bounds` at its parent's origin and no `lines`;
`get_design_context` viewport bounds carry the same `hidden: true`. Exporting such a node
fails with `EMPTY_BOUNDS`.
The line of a text along a path is measured as a straight one and not drawn there: such a node has
`textPath {offset, bounds}` with its `lines`, px along the path to where the line begins and the box around the path,
relative to the node. In `computed.children` of a design context that is in the line itself.

- A job call without `fields`, `limit`, `budget` and `cursor` returns the same bytes as before
  Task07B, with one fix: a scene with more than 200 selected nodes used to return
  `truncated:true` and drop the rest; it now also returns `nextCursor`.
- With a job, the cursor binds the tool, project, job, scene key and `nodeIds` (as given); a change
  returns `INVALID_CURSOR`. `fields`, `limit` and `budget` shape each page, not the node
  list, so a later page may change them (before FB-38 they were bound too). It does not bind a
  revision: the job's scene is immutable, so commits after the render do not invalidate it.
  If the job is evicted (32 retained records), the read fails with `JOB_NOT_FOUND` and
  must restart from a new render.
- `diagnostics` is repeated on every page. `fields:["bounds"]` drops the text line lists;
  on the stacks sample it is ~25% smaller per viewport (`TASK07-REPORT.md`, 07B).

### A frame in one call

With `revision`, `frameId` and `viewport` the call takes any job that already holds this
scene (a render at any scale, a commit's prerender, a past render; one that is done before one
that is queued), else makes one in the requested queue tier, waits up to `waitMs` and returns
the first page as rows:

```json
{"schemaVersion":2,"projectId":"p_example","revision":7,"jobId":"job_…","sceneKey":"…","status":"ready",
 "provenance":{"frameId":"home","viewport":{"width":390.0,"height":844.0},"theme":"default","state":"default"},
 "imageUrl":"http://127.0.0.1:3847/api/v1/jobs/job_…/image",
 "effectiveTheme":"default",
 "nodeColumns":["id","x","y","width","height","lines","extra"],
 "lineColumns":["text","x","y","width","inkX","inkY","inkWidth","inkHeight"],
 "nodes":[["home",0,0,390,844],
          ["title",16,24,120.5,28,[["Hello",0,21.375,50.203,0.5,-14.25,49,15]]],
          ["hint",16,60,0,0,[],{"hidden":true}]],
 "diagnostics":[],"truncated":false}
```

- It says what the job form says, each thing once. A line's `x` and `y` (its baseline) are
  relative to the node and `ink…`, the measured glyph extent, to that `x` and `y` (the
  `inkBounds` of the job form). `extra` holds `hidden: true`, an `effectiveTheme` other
  than the frame's, which stands once at the top, and the `textPath` of its lines. A row ends where nothing follows: no `extra`, no lines.
- Overflow items leave out `sourceSceneKey` and `scope`, the summary also `provenance`, and a
  `message` stands only on the first item it applies to. Codes, severities, counts, totals,
  `diagnosticsPage` and the diagnostics share of `budget` are those of the job form.
- Numbers are rounded to 0.001 px. Boxes lie on a 1/64 px (0.0156) grid, so a rounded value
  still names one grid position, and the distance between two edges added up from rows is off
  by at most 0.002 px: an overflow of one grid step, and so one of a pixel, neither disappears
  nor appears. Diagnostics are computed from the exact values.
- `status:"pending"` (no `nodes`): the wait ended first. The same call goes on waiting for the
  same job, and `jobId` with `sceneKey` also work in the job form and in `render_frame`.
- `status:"failed"` (no `nodes`) has the job's `error`; the next call tries again.
- `image: {width, height}` stands beside `imageUrl` when that PNG has another scale than 1, as
  that of a render somebody else asked for: the rows are in frame pixels, the picture is not.
- A scene whose PNG could not be painted is `ready` with `imageError` instead of `imageUrl`,
  and with the `readiness` entries that are not ready. It is not computed again.
- `revision` is exact: the latest one or one within the rewind window, whatever is committed
  meanwhile. The cursor binds the arguments, not the job, so the next page is also right after
  a commit or once the job was evicted (its scene is then computed again).

A 200-node page takes 13 KB instead of 43 KB (`tests/inspect_frame.rs`).

## Exporting node images: `export_nodes`

`export_nodes {projectId, nodeIds (1–8), settings?, theme?, revision?, waitMs?, preview?}` returns image files of nodes (not a backup bundle; see `docs/BACKUP.md` for those). Each node is one export job in the requested queue tier: its root frame (the page's child that contains it) is computed once at authored width/height for `theme`, scale 1, then the node's subtree alone is rasterized once per setting. The crop is the node's layout bounds (children overflowing it are cut, like Figma `use_absolute_bounds`), the background is transparent, and the node is drawn without ancestors: its own opacity applies, ancestor clip and opacity do not. It is drawn upright and once, without its own `rotate`, `flip` and `repeat`; those of what is in it apply.

- Settings come from the call's `settings` (applied to every node), else the node's `exportSettings` prop, else one PNG at 1x. A PNG setting is `{format?:"png", scale?:0.01–4 | width?:1–16384 | height?:1–16384, suffix?}`, at most one of the three sizes. A target width/height derives the scale from the node bounds; outside 0.01–4 the item fails with `EXPORT_SCALE_RANGE`. The file name is the node `name` (else its ID, with `/ \ : * ? " < > |` and control characters replaced by `_`, cut to 100 bytes) + suffix + `.png`; the suffix defaults to `@<scale>x` when scale is not 1, else empty. An invalid `settings` argument fails the whole call with `VALIDATION_FAILED` and `field` such as `settings[1].scale`, by the same rules as the prop (`skill://fagent/props.md`).
- `exportSettings` is a node prop (every kind except page): an array of 0–8 settings. `[]` clears it (or `update_node` `merge:true` with `null` removes the key). Two settings yielding the same file name, unknown keys (`constraint` → use scale/width/height, `type` → `format`) and formats other than `png` and `svg` are rejected with `field` `exportSettings[i]…`.
- SVG: `{format:"svg", suffix?, svgIdAttribute?}` takes no scale, width or height (rejected at `…scale` etc.: SVG is resolution-independent); the file is `<name><suffix>.svg`, `mimeType:"image/svg+xml"`, `width`/`height` the node's CSS-pixel size, no `scale`. It is built in Rust from the same subtree scene, without the worker: fills as `<rect rx>` (8-digit hex split into `fill` + `fill-opacity`), clip as `<clipPath>` (`oc-clip-N` IDs), CSS group opacity as `<g opacity>` like the renderer, images as `<image>` with the asset's original bytes in a `data:` URI (crop through a nested `viewBox` of natural pixels, read from the PNG/JPEG/WebP header). The file is self-contained: no server URL. Text stays live `<text>` per measured line with the font family/weight/size, not outlined and with no embedded font, so line widths depend on the viewer's fonts; such a file carries `diagnostics:["SVG_TEXT_NOT_OUTLINED"]`. Strokes (box `stroke`, uniform or per-side) are not drawn in SVG yet: a subtree with any stroked node exports without them and carries `SVG_STROKE_NOT_EXPORTED`; export PNG for those. `shadow` layers of boxes and of text are not drawn either and carry `SVG_SHADOW_NOT_EXPORTED`. The paint of a text and its outline are drawn: outside with `paint-order="stroke"`, or in passes where there are several lines, a mask under a fill that is seen through, and a clip path inside. Features and axes of a text are CSS in its `style`; underlines are rects, and one path per line for dots, dashes and waves. A layer blur and a `texture` are a `<filter>` around the node's group; `backdrop-blur` has no counterpart in SVG, `halftone` and `dither` work on pixels, and a file with one of them carries `SVG_EFFECT_NOT_EXPORTED`. `blendMode` is `mix-blend-mode` on the element, in an `<svg>` with `isolation:isolate`; a `clip-path` makes a group in SVG, so the clips of frames around it are on that element too, and not around everything in the frame. A turned node is a `<g transform>` around numbers that are those of layout, and each copy of a repeated one a `<use>`. Per-corner `radius` exports as a `<path>` with CSS overlap reduction, and so do corners with `cornerSmoothing`, for fills, clips and images alike; linear/radial gradient fills export as `<linearGradient>`/`<radialGradient>` whose stops are expanded so SVG's straight-alpha interpolation matches CSS premultiplied interpolation (a stop fading to `#0000` keeps its neighbor's hue). Image fills are a `<pattern>` with the asset's original bytes, `diamond` gradients one with two gradients, and `conic` ones, which SVG lacks, one with 64 wedges of a single color; the file then carries `SVG_PAINT_APPROXIMATED`. A `pattern` is one with a `<use>` of the node it repeats, also when that is outside of the exported node, and the file has that node once for all patterns; `noise` and `mesh` embed the PNG that Vello draws. A `vector` keeps its path data, placed by a `<g transform>`; exported alone it is one `<svg>` with the icon's own `viewBox`. Its strokes are drawn, with paints, dash patterns and miter limits, and its `shadow` is a `<filter>` over a black copy of its paths, one for each layer where one blends, cut where the file ends. A file with anything but clips, corners and `linear` or `radial` fills has IDs made of what is in each element (`oc-mask-1f0c…`), so that several such files can be in one page; the others keep their numbers. A file is given up with `PIXEL_BUDGET` as soon as it is over 48 MiB. `svgIdAttribute:true` wraps each node's elements in `<g id="<nodeId>">`. Resources are strict: a failed font or asset, or image bytes missing or no longer matching the scene's manifest hash, fail the item with `RESOURCE_NOT_READY` rather than a partial SVG. JPEG EXIF orientation is not applied.
- The call waits up to `waitMs` (default and max 10,000) for all jobs, then returns `{projectId, revision, exports:[{nodeId, jobId, status, files?, expiresAt?, error?}]}`. A ready item lists `files[]` `{url, fileName, format, mimeType, scale, width, height, bytes}` and `expiresAt` (Unix seconds) after which its URLs stop working (they can end earlier; see "Retention" below); no scene and no base64. A pending item: repeat the identical call, which reuses the same `jobId` while the record is retained, or poll `render_frame {jobId, waitMs}`.
- `preview` (256–2048, MCP only; the HTTP route rejects it) also returns one PNG as image content in the same result: the ready nodes come back as one image in the same call, so download files only when you need them. It shows the nodes that are ready when the call returns, side by side in request order with their tops aligned and a gap of `preview`/64 pixels; its longest edge is at most `preview`. The structured result gains `preview: {width, height, scale, nodeIds, warnings}` (see "Warnings of a preview"): `scale` is preview pixels per design pixel, one for all nodes, and `nodeIds` names them left to right. The scale never passes the largest PNG of any shown node, so nothing is upscaled: with 1x exports a preview is at most 1x. Each node is drawn from its smallest PNG that is large enough, area-averaged with alpha-weighted color. The gaps and everything transparent, such as a frame without a fill or the outside of a rounded corner, are mid gray (`#808080`): some clients show transparency as white, where the edge of a white screen disappears. The gray is no part of the design, and the exported files keep their transparency. Pending and failed nodes are left out, as are nodes with only SVG files and nodes whose files were already evicted; with none left there is no image and no `preview` field. The PNG is at most 2 MiB (about 2.8 MB as base64): a larger one is reduced to 3/4 of its size, again until it fits, and `width`, `height` and `scale` describe what was sent. The image is drawn from the export files on every call, so a repeated call previews the same without a new job, and never appears in `structuredContent`. If drawing it fails, or its turn does not come within 10 seconds of the exports being done (`PREVIEW_UNAVAILABLE`), the exports are returned as usual with `preview: {error}` and no image. One preview is drawn at a time, from one file at a time read row by row, and a call that waits for its turn holds no image, so memory grows neither with the exports nor with the callers: a 2048×2048 preview of a 64,000,000-pixel PNG adds 17 MiB of heap at its peak, 29 MiB when the size limit reduces it, four such calls at once 35 MiB, and 16 replays at once of a batch that changed eight noisy screens (about 70 MiB of PNG) 10 MiB (`cargo test --release -p fagent-server --test export_preview_memory -- --ignored --nocapture`).
- A PNG of the `chromium` backend has no vectors. Its file then carries `diagnostics:["VECTOR_NOT_DRAWN node=<first id> 12 vector nodes are missing from this PNG: …"]`, and so do the `diagnostics` of `render_frame`: start the server with `RENDER_BACKEND=vello`, or export SVG. Likewise `CANVAS_NOT_DRAWN node=<first id> 2 nodes are without their fill in this PNG: …` for each property that it draws other nodes without: `fill` for those it does not know (image, conic, diamond, a linear with `from` and `to`, a turned radial), `cornerSmoothing`, `stroke` for a paint and for dashes beyond one pair, an offset or a cap, which are a solid line, `textPath`, `effects` and what else Task 65 added. Features, axes and `skipInk` it does not measure either, so its SVG files have none and both kinds carry `TEXT_FEATURES_UNAVAILABLE node=<first id> …`.
- Per-item errors leave the other nodes running: `NODE_NOT_FOUND`, `EXPORT_UNSUPPORTED` (page, or a node outside a root frame), `QUEUE_FULL` (retryable, `retryAfterMs`), and at run time `EMPTY_BOUNDS` (zero width or height), `PIXEL_BUDGET` (64,000,000 pixels per PNG on `vello`, 16,000,000 on `chromium`, 48 MiB per job; see "Pixel budget errors"), `EXPORT_SCALE_RANGE`, `RESOURCE_NOT_READY`. Whole-call errors: `INVALID_REQUEST`, `VALIDATION_FAILED` (settings), `REVISION_UNAVAILABLE` (`revision` other than head; exports serve the latest revision only), `PROJECT_NOT_FOUND`.
- Pixel budget errors: a `render_frame` PNG holds at most 16,000,000 device pixels (width × height × scale², each side rounded up); so does an `export_nodes` PNG on `chromium`, while one on `vello` holds up to 64,000,000 (below). `render_frame` checks the requested viewport at enqueue, and every PNG paint (render or export, Chromium or native) checks the scene's surface first, so a hug root that grew past the requested viewport fails the same way. The error is `PIXEL_BUDGET` with `maxPixels`, `requestedPixels`, `maxScale` (the largest scale, in hundredths and at most 4, that fits) and a message stating the numbers; for example 1440×6000 at scale 2 gives `requestedPixels:34560000`, `maxScale:1.36`. A hug root that is already over budget at scale 1 fails in layout with `PIXEL_BUDGET`, `maxPixels` and `maxHeight` (the tallest root that fits at that width); the layout does not report the grown height. Before this, the enqueue check returned `INVALID_REQUEST` "Viewport or scale exceeds the render budget" and worker failures a generic message; render worker errors now keep the worker's own message.
- Exports above 16 Mpx ([Task 57](../tasks/57-large-frame-renders.md)): on `vello`, an `export_nodes` PNG may hold 64,000,000 device pixels (any frame that lays out exports at 2x), width at most 65,535. Up to 16,000,000 pixels it is one pass with unchanged bytes; above, it is drawn in full-width row bands of about 4 Mpx (a band grows, up to 16 Mpx, to hold every blurred shadow reaching its rows whole) and streamed into one PNG, so memory stays near one band instead of the whole image. The encoder stops at the bytes left in the job's 48 MiB and fails with the same `PIXEL_BUDGET` message; a band, overlaps included, never passes 16,000,000 px and all bands together draw at most 4× the image, so a very wide target with a very large shadow blur fails `PIXEL_BUDGET` ("A shadow blur this wide…") instead. `render_frame`, `get_design_context` viewports, the layout's CSS-pixel budget and `chromium` keep 16,000,000 in one pass with both sides at most 65,535 device px. A side over its limit (65,535; for a `vello` export only the width) fails at paint with `PIXEL_BUDGET`, `maxSide` and a `maxScale` within it. Render a larger frame with `export_nodes` on its root frame.
- `GET /api/v1/jobs/{job}/files/{index}` serves a file with its MIME type and `Content-Disposition: attachment; filename="<ascii>"; filename*=UTF-8''<encoded>`; `FILE_NOT_FOUND` (404) for a wrong index or a render job, `IMAGE_NOT_READY` (409) while pending or failed, `EXPORT_EXPIRED` (410) once the files expired, `JOB_NOT_FOUND` (404) for an unknown job (including any job from before a server restart); both messages say to re-run `export_nodes`. `GET /api/v1/jobs/{job}` returns the export record (`kind:"export"`, `nodeId`, `files`, `expiresAt`, `provenance`, `readiness`; no `scene`, no `imageUrl`).
- Retention: a ready export's files move to an in-memory export store separate from the 32 retained job records, so render and prerender churn never evicts them (the job record itself may go; its URLs keep working, and a repeat call then makes a new job). Files stay `--export-ttl-secs` / `FAGENT_EXPORT_TTL_SECS` seconds after the job finishes (default 86400 = 24 hours, from 60 to 604800), within `--export-budget-mib` / `FAGENT_EXPORT_BUDGET_MIB` MiB of export files in total (default 512, from 48 to 8192; the flag overrides the variable, an empty variable is unset, any other invalid value stops startup and names the flag or variable): a new export first drops the oldest exports that no longer fit (the newest is always kept; one job holds at most 48 MiB). Expired files also drop their job record, so an identical call never returns a dead URL. Budget eviction can therefore end a URL before its `expiresAt`, and the URL then answers `EXPORT_EXPIRED` (410). Nothing is written to disk and a restart forgets every export (its URLs answer `JOB_NOT_FOUND`); a larger budget is RAM held by the server process. Library callers set `ExportRetention` through `Config::export_files`; a server started with non-default values prints them once. The public viewer admits a file URL by its export's project as before. No filesystem path is returned or accepted.

### Preview of a batch

`apply_batch` and `apply_batch_file` also take `preview` (256–2048, MCP only), so "write, then
look" is one call. After the commit the result carries one image of the root frames the batch
changed and a `preview` field; everything else in the result, and a call without the option,
is unchanged. The picture never touches the commit, which is done before it is started.

```json
"preview":{"revision":8,"nodeIds":["home","menu"],"width":804,"height":844,"scale":1.0,
           "warnings":{"total":0,"items":[]},
           "pending":["help"],"failed":[{"nodeId":"cart","error":{"code":"RESOURCE_NOT_READY",…}}],
           "omitted":["button"]}
```

- `revision` is the committed revision, and the picture shows exactly that one: the frames are
  `render_frame` jobs of this revision (the commit's prerenders when it made them), not exports
  of the latest one, so a commit that lands meanwhile changes neither.
- `nodeIds` are the frames in the picture, left to right, each at its authored size in the
  `default` theme fallback and state; layout, scale and limits are those of the
  `export_nodes` preview. `[]` without an image: no frame to show, such as a batch of notes.
- Changed frames are those that hold a node the batch created, changed, moved away or deleted,
  then those that show one through a component master, a style or a token whose value changed,
  then changed masters; each group in document order. A frame that only got another sort key,
  or was written again as it was, is not one of them.
- They come from comparing the committed revision with the one right under it, so another
  writer's commit just before is not taken for this batch. If that revision cannot be read any
  more (outside the rewind window, or before a migration or bundle restore), `incomplete` says
  what is not known: a frame that only lost nodes is missing, and one listed may look as before.
- `omitted` names the changed frames left out: those past the first 8, and component masters
  without a numeric size (look at an instance). It holds at most 20 IDs; `omittedCount` is
  present when there are more and counts them all.
- The call waits up to 10 seconds after the commit for all frames together and, while others are
  reading or drawing for their previews, for its turn: at most two calls at a time hold the
  revisions they compare, or a past revision that `render_frame` or `inspect_layout` rebuilt
  for a job, and none does while it waits for the job. Without a turn to read by then `preview`
  is `{revision, error}` with `PREVIEW_UNAVAILABLE`. `pending` names the frames that have no picture by then:
  ask `export_nodes` for them with `preview` and this `revision`. It shows the latest revision
  only, so after another commit it answers `REVISION_UNAVAILABLE` instead of a later picture. To
  see this one, repeat the batch call with the same `idempotencyKey`: the replay commits nothing.
- `failed` has one error per frame that could not be drawn. The others are shown.
- A replay (`replayed: true`) shows the revision it repeats, not the latest one, as long as that
  revision is within the rewind window; past it `preview` is `{revision, error}`.
- `dryRun: true` commits nothing, so `preview` is `{error}` with `PREVIEW_UNAVAILABLE`. A batch
  that fails returns its error alone.
- If drawing the image fails, `preview` has `error` and `nodeIds: []`.

### Warnings of a preview

`preview.warnings` says what is wrong with the picture it comes with, for exports and batches:

```json
"warnings":{"total":7,"items":[
  {"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":"warning","nodeId":"title","outsideLineCount":1,
   "outsideBy":{"right":12.35},"clipNodeIds":["home"]},
  {"code":"MISSING_GLYPH","severity":"warning","nodeId":"icon","message":"font=body: cmap has no mapping for U+E40D; …"}]}
```

- Only `severity: "warning"` counts: text past its box or cut by a clip nobody asked for, a
  glyph, feature, axis or ellipsis the font or measurer lacks, a vector whose path lies far outside its view box
  (`VECTOR_OUTSIDE_VIEW_BOX`, mostly a wrong `viewBox`), a text longer than its `textPath`
  (`TEXT_PATH_TOO_SHORT`), the vectors that a `chromium` server
  leaves out (`VECTOR_NOT_DRAWN`, once per picture, at the first of them), and what it leaves out
  of other nodes (`CANVAS_NOT_DRAWN` with the `property`, and `TEXT_FEATURES_UNAVAILABLE`, likewise). A `vello`
  server says likewise, with their `count`, which backdrop effects are beyond the 32 that a picture has
  (`EFFECT_LIMIT`) and which patterns repeat a node that takes no space (`PATTERN_EMPTY`). A feature
  that a font lacks (`FONT_FEATURE_MISSING`) is told once for its texts. Info items (small ink overhang, an authored
  `clip: true`, an `Intentional overflow:` note) are left to `inspect_layout`.
- Only nodes in the picture count: the shown nodes and their descendants, without
  `visible: false` and `opacity: 0` ones. A warning on a sibling outside the exported node, or on
  a node whose export failed, is not listed. The filter runs before the list is cut.
- Text is measured as the picture shows it, not as the scene of its frame does: an exported node
  is drawn without its ancestors, so a clip or an `opacity: 0` above it neither causes nor hides
  a warning, and it is cut at its own edges, so text that sticks out of it is one, clip or not.
  Not so a text along a path, whose letters are not looked for: give them room in the box.
  `clipNodeIds` then names the shown node. The same holds for a frame with `clip: false` in the
  picture of a batch, about which `inspect_layout` has nothing to say.
- `items` holds at most 5, taking turns between the shown nodes, with the codes of what is not drawn before
  any other and each `FONT_FEATURE_MISSING`, which changes nothing, last; `total` counts all of them. `atLeast: true` is added when the scene had already cut
  its list of 20 glyph items, so there may be more.
- `outsideBy` is how many pixels the text passes each side of its own box (over 0.5 px, from the
  first two affected lines); without it the text fits its box and `clipNodeIds` cut it.
- `total: 0` means checked and none found. `notChecked` names shown nodes whose job record was
  already gone, so nothing is known about them; when that is all of them, `total` and `items`
  are absent. A result without a picture has no `warnings`: nothing was shown, so look at
  `error`, `pending` and `failed`, or at each entry of `exports`.

## MCP skill resources and context diagnostics

The connect text (`src/instructions.rs`) holds the rules every session needs and names each
resource. It stays within 4,096 characters, because some clients cut it there; details go to
a resource or a tool description. A document read early is sent again on every later model
call, so each has a size cap in `tests/discovery_workflow.rs`, and an agent reads the one for
its case instead of all of them.

The initialization capabilities advertise both tools and resources. `resources/list`
returns eleven Markdown documents (`text/markdown`) and one JSON capability
document, available without project creation or filesystem access through `resources/read`:

- `skill://fagent/implement-frame.md`: context-to-code checklist, stack/sizing
  mapping, text baseline cautions, and when to state assumptions or ask the user.
- `skill://fagent/author-frame.md`: stack-first `apply_batch` authoring,
  fill/hug/min/max choices, and verification at two viewports.
- `skill://fagent/ocd.md`: the OCD line syntax of `source`.
- `skill://fagent/json-operations.md`: tested examples for JSON `operations`.
- `skill://fagent/props.md`: every authored `props` key with the node kinds that accept it,
  value ranges and required keys, except those of the next six. All seven are rendered at
  startup (`src/props_doc.rs`) from the storage validator's tables
  (`crates/scene-input/src/props_catalog.rs`), so they cannot drift from validation; each key
  has its row in exactly one. Common wrong names come back as the error's `suggestion`.
- `skill://fagent/effects.md`: paints beyond a solid color, limits of shadow layers, effects, blend modes, masks.
- `skill://fagent/shape.md`: smoothed corners, dash patterns, turned and repeated nodes.
- `skill://fagent/type.md`: paints, outlines and shadows of text, OpenType features, axes, underlines, text along a path.
- `skill://fagent/instances.md`: component masters, instances, overrides and slots.
- `skill://fagent/animations.md`: animation and keyframe keys, rules and examples.
- `skill://fagent/states.md`: hover, pressed, focus and disabled variants.
- `fagent://capabilities` (`application/json`, `capabilityVersion` 3): accepted keys generated
  from that same catalog, each once in `keysByKinds`, below the kinds that take it (names with
  commas between, or `all`). Every consumer (`consumers`: Canvas/PNG, HTML preview, SVG) supports
  every key (`default`) except those in `exceptions`, which lists them by consumer and by what it
  does with them. Version 2 had a list for each kind and exceptions by key. Cache by `catalogFingerprint`, `sceneVersion` and
  `rendererVersion`; this resource
  describes static support, while font/asset readiness and glyph coverage require
  job evidence. Resource list/read responses carry private cache hints.

`get_design_context` scans the complete effective expanded frame before depth,
property and pagination filters for `TEXT_FRAGMENTATION_SUSPECTED`. This conservative
advisory combines many single-letter siblings, shared typography/baseline and dense
free placement. Intentional lettering/wordmarks/motion remain valid; no mutation or
rejection is performed. `Intentional lettering:` notes on a node or ancestor record
an exception, including component source notes for virtual instance descendants.

Text measurement and rendering collapse spaces like CSS `white-space: pre-line`:
each LF/CR paragraph drops its leading and trailing ASCII spaces, tabs, FF and VT,
and runs of them inside a paragraph become one space (NBSP and other Unicode spaces
are kept). The same scan reports visible text nodes, including instance `text`
overrides, whose paragraph content starts or ends with collapsed spaces, without
source text. One `TEXT_SPACE_COLLAPSED_SUMMARY` comes first (`severity:"info"`,
`frameId`, `scope`, `reportedNodes`, `omittedNodes`, `message`), then at most 8
`TEXT_SPACE_COLLAPSED` items (`nodeId`, `edges` `leading`/`trailing`,
`paragraphCount`, and `copies` when other instance copies of the same master
descendant with the same text fold into it). `reportedNodes`/`omittedNodes` count
nodes, so an item adds 1 plus its `copies`. Authored nodes are listed before
virtual instance copies, each group in tree preorder with siblings in `sortKey`
order; a copy whose `text` override differs is its own item.
The advisory is fixed metadata on every page and may use 1/8 of the byte budget.
Steps, the first that fits wins: fewer items with the full summary; the same with a
compact summary (`code`, `severity`, `reportedNodes`, `omittedNodes`); the compact
summary alone. It never makes a read fail on its own.
Indent with the parent container's layout padding or gap instead of spaces; for an
instance descendant, use a `layout` override on its parent or the instance's own
`layout` (`docs/COMPONENTS.md`). The advisory is only in `get_design_context`;
render and `inspect_layout` diagnostics do not repeat it.

Render jobs append `TEXT_CONTENT_OUTSIDE_BOX` from immutable measured line advance
and optional glyph `inkBounds`, including ancestor clips. Bounded examples omit
source text. Severity: advance past the own box, ink past it by more than
`max(1.5 px, 0.1 × fontSize)` on an edge, or a cut by a default clip or the text's
own clip is a warning; smaller ink-only overhang is info with `inkOnly: true` and
`inkTolerance` (1 px snug or 0.5 px floor stays silent); text that fits its box and is
cut only by ancestors whose `clip: true` is authored (scene `clipAuthored`) is the info
`TEXT_CLIPPED_BY_ANCESTOR` with the same fields (`docs/TEXT-INK-DIAGNOSTICS-FIX.md`).
A turned text, and one in a turned node, is compared with the clips around it where it is seen; the numbers of the
examples are those of layout.
Each item names its job with `sourceSceneKey`; the job adds one
`TEXT_OVERFLOW_SUMMARY` (`sourceSceneKey`, `reportedNodes`, `omittedNodes`) that
carries the full scene/font/asset-manifest/viewport/theme/state `provenance` once.
The job's scene stores every item up to 500, warnings first and node order within a
severity, so caps drop info before any warning (the summary counts the rest as
`omittedNodes`); the render record and context reads show the first 12 with
`reportedNodes` ≤ 12, as before, and `inspect_layout` pages all stored items with
`diagnosticsOffset`/`diagnosticsLimit`, its `nodeIds` filter reaching any of them.
`Intentional overflow:`
notes lower this advisory to informational. `inspect_layout` retains the same job
diagnostics across pages/field filters and narrows node diagnostics for `nodeIds`
(the summary has no `nodeId` and stays, with job-level counts);
context with ready `viewports` returns those measured diagnostics before pagination.
No viewport request means no measured overflow claim.

These advisories never make a read fail on their own. In context (and in
`inspect_layout` given an explicit `budget`) they may use at most `budget / 4`
bytes (16 KiB at the 64 KiB default). Larger sets are compacted, first step that
fits: (1) summaries drop `provenance`; (2) items keep only `code, severity, nodeId,
sourceSceneKey, intentionalOverflow, outsideLineCount, inkEvidence` and, when
present, `inkOnly, inkTolerance`; (3) the fewest items are dropped, info before any
warning, round-robin across jobs in viewport order within a severity; (4) one read-wide
summary with the total `omittedNodes`. Compacted summaries carry
`compaction {step, droppedNodes, retrieve}`, and `reportedNodes`/`omittedNodes`
describe what this read shows. Compaction depends only on the jobs and the budget,
so every page of one read carries identical advisories. Read all items with
`inspect_layout` (no budget, paging `diagnosticsOffset`, or `diagnosticsLimit:500`) for
the `jobId`/`sceneKey` in `computed.viewports`; `retrieve` says so.
Other diagnostics and errors are never compacted. These checks cover semantic
text only; general contrast, tap-target and overlap lint remain outside this slice.

### Property validation errors

The validator checks every authored (and style-resolved) key against that table
before checking values. An unknown key, or a key on the wrong kind (text metrics
outside `text`, `assetId`/`fit`/`crop` outside `image`, `layout` outside
page/frame/group), returns `VALIDATION_FAILED` with these added `error` fields:

```json
{"code":"VALIDATION_FAILED","message":"Unsupported authored property 'cornerRadius' on rectangle node; did you mean 'radius'?",
 "retryable":false,"opIndex":3,"field":"props.cornerRadius","nodeId":"card","nodeKind":"rectangle",
 "allowedKeys":["name","styleId","x","y","width","height","minWidth","maxWidth","minHeight","maxHeight","fill","opacity","clip","radius"],
 "suggestion":"radius"}
```

`suggestion` (a known alias such as `color`→`fill`, a case-insensitive match, or a
key within two edits) is omitted when nothing is close or the key is merely on the
wrong kind. Value errors keep their existing `field` (for example `opacity`,
`layout.wrap`, `fontId`) and gain only `nodeId`/`nodeKind`. All fields are
additive; `code`, `message`, `retryable`, `opIndex` and `currentRevision` keep
their meaning.

A reference to something that does not exist names it, says when it can be created and offers
the closest ID (also as `suggestion`), else up to 10 of what exists, closest first: a token of
the type the property takes, a style of the kind it takes, a font or a component master. The
token that is being written and the components around an instance are never offered.

```json
{"code":"VALIDATION_FAILED","message":"Token `inkk` does not exist (create it before its first use); did you mean `ink`?",
 "retryable":false,"opIndex":3,"field":"tokenId","nodeId":"card","nodeKind":"frame","suggestion":"ink"}
```

A root frame's `width` or `height` of a kind it refuses says what root frames take, not what
other nodes do.

### Several failures of one batch: `otherErrors`

A rejected `apply_batch` or `apply_batch_file` (dry runs too, the same on both engines) also
tells the failures that the first one does not cause, so a caller can fix them in one attempt.
The first error is the one it always was, unchanged. The others are in `error.otherErrors`,
in source order, then operation order:

```json
{"error":{"code":"SOURCE_PARSE_FAILED","message":"`fillx44` is no size: WxH takes two numbers; write w=fill h=44",
 "retryable":false,"field":"source","line":4,"column":10,"suggestion":"w=fill h=44",
 "otherErrors":[
  {"code":"SOURCE_PARSE_FAILED","message":"Unknown key `jsutify`","field":"source","line":2,"column":43,"suggestion":"justify","alsoLines":[7]},
  {"code":"VALIDATION_FAILED","message":"Token `inkk` does not exist (create it before its first use); did you mean `ink`?",
   "field":"tokenId","nodeId":"time","line":6,"column":5,"opIndex":2,"suggestion":"ink"}]}}
```

- Entries have the fields the error would have on its own, without `retryable`, and
  `allowedKeys` only for the first error of each `nodeKind`. The same mistake again adds its
  place to `alsoLines` (`alsoOpIndexes` for JSON operations). At most 7 others are listed;
  `moreErrors:true` says that there are more, or may be: it can stand without `otherErrors`,
  when a line refers to something that a wrong line might have made.
- **Source** (`ocd/issues.rs`): every line is read. Within a line, each wrong attribute
  counts; after a word that fits nowhere (`gap = 8`, an unquoted text) the rest of the line is
  not judged. Wrong indentation or nesting is told once, and what depends on a line's place is
  then left out. Lines under a wrong one are checked on their own. After a string or JSON value
  without an end, lines are read again from the first that surely is a statement.
- **Schema** (`schemas/batch.rs`): one failure per JSON operation (a renamed field is both
  unknown and missing), one per other request field, and the errors of a `source` sent along.
- **Design** (`node-memory/src/ops/others.rs`): the operations run once more on a copy of the
  project, each failing one skipped. A later failure is told only when it reads nothing a
  skipped operation writes: its node, the ancestors, sibling counts, tokens, styles, themes and
  masters it uses; nor what an applied one did that may fail itself once those are corrected.
  A reference to what neither the project nor any operation has is told once,
  even inside a skipped part of the tree, unless it stands in a property its node does not take.
  One in `overrides` counts at the end of the batch, as for a valid one: it may name what a
  later operation creates, and is told with the last operation that wrote it. The search ends
  with the eighth failure and reads the project a few times at most.
- When a source has syntax errors, the design is only asked for such missing references, on
  the lines that compile. One is told only when no wrong line can have made what it names: not
  when the ID stands in a wrong line, begins with the prefix of a copy, or is part of a word on
  a line that cannot be read. The design is not asked about a batch over 500 operations, of
  which it would see only a part.
- An instance is checked at the end of the batch. Its error has no `opIndex` but names the
  instance in `nodeId`, with the `line` of the last statement that wrote it.
- Not collected: failures of the whole batch after its last operation (links, flows, notes,
  slots, animation triggers, component cycles, limits), which describe a state the batch does
  not reach; the design's answer to operations of the wrong shape; `REVISION_CONFLICT`, key
  reuse and file errors.

Nothing is written when any error exists, and the idempotency key stays unused.

Unknown resource URIs return MCP resource-not-found (`-32002`) for protocol
2025-11-25; rmcp maps this to invalid params (`-32602`) for 2026-07-28 and newer.
Resources are static, built into the server binary; no subscriptions or templates are advertised.

Some clients give their agents no way to read a resource. For them the tool
`read_guide {uri}` returns the same resources as `{uri, mimeType, text}`; it reads nothing else
and is annotated read-only and idempotent. Another URI fails with `GUIDE_NOT_FOUND`, the list in
`error.uris` and, for a bare file name or a near miss, a `suggestion`
(`tests/read_guide.rs` checks that every listed resource reads the same both ways).

`get_design_context.diagnostics` has these codes, the first with two evidence cases:

| Code | Meaning and fields |
| --- | --- |
| `NO_REFLOW_INFORMATION` | Every node in the scoped frame uses `free`, explicitly or by default. `frameId` identifies the scope; `authoredSize` preserves the authored width/height, independent of the requested viewport; `message` explains that reflow information is absent and asks the agent to state assumptions or ask the user. |
| `NO_REFLOW_INFORMATION`, `reason: "UNCHANGED_BOUNDS"` | A successful multi-viewport comparison found identical descendant bounds in a scope containing stacks. The message reports this observation without claiming that the scope is all-free. `frameId` and `authoredSize` have the same meaning. |
| `MASK_IN_LAYOUT` | A row or column gives the masks in `nodeIds` (first 20 of `count`) a place beside what they mask. |
| `EFFECT_HIDDEN` | The opaque fill of the boxes in `nodeIds` (first 20 of `count`) hides their backdrop effect. |

The diagnostic examines the full frame scope at the read revision before depth,
property filters or pagination and repeats on continuation pages. A row/column
anywhere inside that scope suppresses the authored all-free case; stacks elsewhere in the project do not.
An empty diagnostics array does not certify responsive behavior or absence of
overflow. Legacy context reads without `viewports` do not compute bounds. For nested frames whose authored dimensions use fill/hug
or are omitted, `authoredSize` preserves those values (omitted dimensions are null).

## Multi-viewport context

`get_design_context` accepts optional `viewports: [{width,height}, ...]`: 1–4
positive viewports, each dimension at most 100,000 logical pixels, with a total
area at most 16 million pixels. Do not combine `viewport` and `viewports`.
The old single `viewport` remains an echo on an authored-only read; omitting
both retains the old behavior. No layout or breakpoint authoring schema changes.

```json
{"projectId":"p_example","frameId":"frame","viewports":[{"width":1040,"height":720},{"width":800,"height":720}],"properties":["name"]}
```

This read enqueues the existing immutable `SceneRequest` jobs at scale 1 and
default interaction state, or reads their process-local cache. All jobs are enqueued
first. Without `waitMs` (or with 0) it then answers at once; with `waitMs` (integer up to
10,000, only with `viewports`) it waits until every job has left `pending`, under one
deadline for all of them, so a cold read has its bounds in one call. At the deadline, or
when the server shuts down, it answers with the jobs as they are. A viewport the full queue
rejected is tried again as soon as the queue has room, and a job evicted meanwhile is made
again and waited for in the time left. The wait holds no lock or read transaction, the answer
keeps the revision the read started at, and `waitMs` is not part of the cursor. A read that
node memory cannot serve is repeated on the database inside the call, under the same deadline
and at the same revision; if commits meanwhile have taken that one out of the rewind window, at
the latest, which the answer names. In addition to the existing context fields:

- `computed.status`: `pending`, `ready` or `failed` (failure takes precedence).
- `computed.coordinateSpace: "frame-local"`; `computed.viewports` preserves request
  order. Each item has `viewport`, `status`, `jobId`, `sceneKey` and optional `error`.
  Queue rejection has null job/scene IDs and retryable `QUEUE_FULL` with `retryAfterMs` and `hint`.
- Each returned node has `computedBounds: [Bounds|null, ...]` in that same order.
  `Bounds` is `{x,y,width,height}` in logical pixels. A pending or failed viewport
  contributes null, even when a non-strict scene exists with a strict PNG error.
- `reflow` is null until at least two viewports succeed with complete finite
  bounds. Then it is true if any descendant's x/y/width/height differs exactly
  from the first viewport; otherwise false. The resized root is excluded from
  comparison but its bounds are returned. `computed.comparisonScope` is
  `all-descendants-excluding-root`, and `comparedNodes` gives that scope's count.

Reflow uses the **whole frame scope**, before depth/property filters or pagination.
False emits `NO_REFLOW_INFORMATION`: the authored all-free diagnostic when
applicable, otherwise `reason: "UNCHANGED_BOUNDS"`. True suppresses that diagnostic
for the measured comparison, including unusual all-free frames with fill sizing.
Pending/failure never becomes false; an authored all-free diagnostic may still be
present independently of job readiness. No result certifies other viewport sizes,
absence of overflow or breakpoint behavior.

While pending, repeat the identical context request **without cursor** until ready, with
`waitMs` or after polling the returned job IDs (`render_frame` with `waitMs`, or HTTP).
Start pagination at that point. Node bounds travel with each node as one indivisible page item, even
when property filters omit all authored geometry. All pages include `truncated`
and `nextCursor`; continuation binds revision, theme and the ordered viewports,
along with the other query parameters except `properties`, `budget` and `limit` (see
"Read cursors" under `find_nodes`). Small byte budgets may return the usual
`CONTEXT_ITEM_TOO_LARGE` error for metadata alone or one complete node plus bounds;
measured overflow advisories are compacted to their budget share instead (see
text diagnostics above), so they never cause that error on their own.
No successful response silently drops bounds or viewport entries. Invalid count,
dimensions or total area returns the usual `INVALID_REQUEST` error envelope.

Failed jobs remain visible to context reads until eviction. Correct the resource
or worker problem, explicitly retry the failed viewport with `render_frame` at the
same revision/theme/scale 1, then repeat context; it picks the newest matching job.
Queue rejection can be retried directly by repeating context. If cache eviction
causes a continuation to become pending, restart from the first ready page.

Cold cost is intentionally visible: reuse currently performs both layout/text
measurement and strict PNG rendering per uncached viewport, on the one worker.
There is no second layout engine or bounds-only worker path. Cache hits reuse
the exact render/inspect scene key. The existing 45-second **active-job** deadline,
30-second worker operation/resource deadlines, one-active/eight-queued limit and
32 retained records still apply; queue waiting is outside the active deadline.
The context read holds no read transaction across that wait.
Measured local examples and exact commands are in `TASK03-REPORT.md`.

## Compact context: `compact:true`

`get_design_context` accepts an optional `compact` boolean (only this tool; the
other tree reads reject it as `INVALID_REQUEST`). Absent or `false` returns the
previous response byte for byte, cursors included (`false` is normalized to absent
before the scope hash). With `compact:true` every page adds two declarations:

- `resolvedPropsMode: "differing"`: each node's `resolvedProps` keeps only keys
  whose resolved value differs from the authored one, plus keys a style adds. The
  full resolved object is the authored `props` **without `styleId`**, overlaid with
  these keys; `{}` means everything resolves to its authored value. The `properties`
  filter applies first, as before.
- `resources: "referenced"`: `tokens`, `styles`, `fonts` and `assets` hold only
  items the frame's nodes reference, with the same item shape (`resolvedValue`
  included). References are `{tokenId}` and `{styleId}` values, top-level
  `styleId`, `fontId` and `assetId` in node props; then the fonts and tokens of
  those styles; then `{aliasId}` targets of those tokens in the default **and every
  theme branch**, to a fixed point. The set is collected over the whole frame scope,
  before property filters and pagination, so every page draws from the same set.

Nodes, their order, `computedBounds`, `diagnostics`, `computed` and `reflow` are
unchanged: diagnostics and reflow are still computed over the full scope. Paging
works as for the default read; a compact cursor is not valid for a non-compact read.
The key set mirrors storage validation (`validate/refs.rs`, `properties.rs`,
`node.rs`, `tokens.rs`), whose helpers are crate-private;
`crates/server/tests/compact_context.rs` pins it against storage's resolver: the
compact resources alone resolve the frame to identical values for every theme, and
dropping any one of them fails validation. Measured savings are in
`TASK07-REPORT.md` (07C).

### Row encoding for design context

Pass `nodeFormat: "rows"` to `get_design_context` to encode its top-level `nodes`
as arrays. Every page declares `nodeFormat: "rows-v1"` and
`nodeColumns: ["id", "parentId", "sortKey", "kind", "props", "extra"]`.
The first five positions always exist. A sixth position appears when the node has
other fields. Merge the keys of this object into the decoded node, preserving
explicit `null` values. It can carry fields such as `resolvedProps`,
`resolvedStates`, `effectiveTheme`, `computedBounds`, `omittedChildren` and instance
metadata. Component definitions keep their own object-form `nodes` arrays.

```json
{"nodeFormat":"rows-v1","nodeColumns":["id","parentId","sortKey","kind","props","extra"],"nodes":[["hero","page",0,"frame",{"width":320,"height":200},{"effectiveTheme":"default","resolvedProps":{}}]]}
```

Rows retain node preorder, scope and context metadata. `compact: true` applies
the same property and resource rules with either encoding. The byte budget
counts the encoded rows and their declarations, so page boundaries may differ.
Repeat the same `nodeFormat` to follow a cursor within its revision. Omit
`nodeFormat` to receive node objects.

### OCD text for design context

`nodeFormat: "ocd"` returns the frame as OCD source, the syntax `apply_batch` takes: the
smallest form, about 30 % of the tokens of `compact:true` on phone screens. Every page
declares `nodeFormat: "ocd-v1"` and has one string `source` instead of `nodes`,
`components`, `tokens` and `styles`:

```ocd
@token ink #111827 night=#EEF2FF
@token brand $ink type=color // =#111827 night=#EEF2FF
@style body font=font_bundled size=14/20 fill=$ink
page#library "Library"
  comp#input name="Input" 336x44 row p=0,12 align=center r=8
    text#ph .body w=hug h=hug "Placeholder"
page#home "Home"
  frame#card w=400 h=hug col p=32 gap=16 // bounds=0,0,400,140
    use#email input theme=night ph="Email" // bounds=32,32,336,44
      // email/ph bounds=12,12,40,20
```

A statement holds authored values only and all of them; a missing key is unset. What the
object form adds and the statement does not show follows it as a comment. The writer
(`src/ocd/print/`) is the parser's inverse: it compiles every line it prints and compares the
result with the node. Where each fact of the object form (`compact:true`) goes:

| Fact | In the OCD form |
| --- | --- |
| `id`, `kind`, `parentId` | `kind#id` on every node, `comp` for a component frame, `icon` for a component vector, `use#id <componentId>` for an instance; the parent by indentation or `@in <parentId>`. |
| `sortKey` | The order of siblings, except that a master comes before what uses it: a line that is not last among the siblings above it has `index=<its place among them>`, which the compiler takes too. The order of the pages is not said; `get_outline` has it, and the raw key, which is no input of any tool. |
| `props` | Shorthands of `skill://fagent/ocd.md` where they say the whole value, else `key={json}`, else one `props={json}`. Numbers print as integers when they are whole. |
| Unset text size | `w=null`, `h=null` where the compiler would write a default (such a line compiles to no size). |
| The page above a root frame | A `page#id` line with its props, which no other form has; any other parent is `@in <parentId>`. |
| `tokens`, `styles` | Lines before the tree, alias targets first; only those the frame references (`resources: "referenced"`), its masters and the pages printed above them included. `name=` is left out when it is the ID, `type=` when the value implies it (`#hex` color, number dimension). |
| Token `resolvedValue` | The literal on the line. When that is not the value (an alias, or a read under another theme): `// =<value>`, plus `<theme>=<value>` for each other theme in force in the read where it differs. |
| Style `resolvedValue` | The style's line with its tokens' values. |
| `effectiveTheme` | The nearest `theme=` above, else the read's `theme`; `// theme=<name>` where that rule gives another one (a parent outside the page or scope, a slot's master). |
| `resolvedProps` | The line with its style under it and references replaced. `// resolved={json}` holds every key where storage's resolver says anything else, such as the face a `weight=` selects over a style's `font=`. `null` there means unset. Three are left to the reader: a state's `stroke` on a vector changes the resting one key by key, a node with `visible=false` and no `responsive=` on its line resolves to opacity 0, and `family=` with weight (400) and style (normal) names an item of `fonts`. Where a `properties` filter hides what decides them, the comment has the value. |
| `pathBytes`, `pathParts` of a vector | `// path=<bytes>B`, with `/<entries>` for a list. The line has no `path=`, so it cannot create a node by mistake: the error says how to copy it. With `path` in `properties` the line has it whole and the comment is gone. |
| `resolvedStates` | `// resolvedStates={json}` with `statesMode: "resolved"`. |
| `computedBounds` | `// bounds=x,y,width,height[,hidden]` per viewport, joined with `;`, once when all are equal, `null` for a viewport that is not ready; absent while none is. `computed.boundsFormat` says so. |
| Virtual children of an instance (`computed.children`) | Comment lines under the instance: `// <virtual ID> bounds=… lines=[per viewport]`, by the same rule. |
| `childCount`, `componentId`, `overrides` of an instance | The nodes of its `comp` or `icon`; the instance's line. |
| `omittedChildren` | `// omittedChildren=<n>`. |
| `components` | Each needed master once, complete whatever `depth` and `properties` ask, before what uses it, else in project order. One that the read lists in the frame, or that is inside another master, is defined there. |
| `textEscaped` | Private-use, format and unassigned characters are always written as `\uXXXX`. |
| `notes`, `assets`, `fonts` | Unchanged arrays, absent when empty. |
| `diagnostics`, `navigation`, `animated`, `computed`, `reflow` | Unchanged. |
| `limits`, a null `viewport` | Left out: they repeat the request. |

What no line can say stays in its JSON form in `nodes`, `tokens` or `styles` on the same
page: a token with a theme called `name` or `type`, a text style that sets only `fill`, a
stored node no write would leave (a comment marks its place in the tree). The arrays appear
only then. An item of `nodes` also has what would follow its line, under the names of the
object form: `computedBounds`, `omittedChildren`, `resolvedStates`.

Options work as in the other forms. `compact` is implied. With `properties` a missing key may
also be a filtered one, and an instance always names its component and overrides. Virtual
nodes of `instances: "expand"` have IDs with `/`, which a batch rejects. The byte budget ends
a page; `limit` counts lines (the page and `@in` lines above a node belong to it) and has no
default here. Every page nests on its own: a node whose parent has no line above on that page
goes under `@in <parentId>`, and the compiler counts it to the master around that parent when
the pages are joined.

`get_outline` takes `nodeFormat: "ocd"` too: `source` instead of `nodes`, with only the name,
the keys of `properties`, and an instance's component and overrides on each line. Its comments
are `childCount`, `omittedChildren` and the size of path data; `sortKey` is the order of the
lines, and a component is a `frame` or `vector` unless `properties` has `component`. Pages work as above.

The source is data, not a script to run, but the pages joined as they are, `@in` lines
included, compile: in an empty project with the same fonts and assets they create the same
nodes, tokens and styles in the same order, when the read has no `depth`, `properties` or
expanded instances and nothing in the arrays instead of a line, it has no vector (its path data is
left out; `path` in `properties` gives it), the frame and its masters sit on pages, no `use` has
to stand before its master (a master placed after its use in the frame, or one that needs a
master inside the frame or inside another one), and its links stay inside.
Notes are not part of it. A page compiles alone too, but it goes on where the one before
ended: it names tokens, parents and masters of earlier pages. A batch takes 500 operations,
while without `limit` only the bytes end a page: to write a frame of more than about 450
nodes, read it with `limit: 200` and apply the pages in order, each as a batch.
Tests: `src/ocd/print/tests.rs` (every catalog key, random values),
`src/reads/tree_ocd/tests.rs` (against the object form), `tests_copy.rs` (against storage) and
`tests_random.rs` (random projects) beside it, and `tests/ocd_context.rs`.

### Component definitions in design context

With `instances: "reference"` (the default), `get_design_context` lists each master
definition the read needs once, as a cursor entry in `components`:
`{"name": "<component name>", "rootId": "<master root ID>", "nodes": [...]}`, where
`nodes` is the master's preorder tree with `props`, `effectiveTheme`, `resolvedProps`
(and `resolvedStates` with `statesMode: "resolved"`). Entries come in root ID order,
before the frame's `nodes`, and page with the read's cursor like nodes and resources
(at most 100 per page); a page that carries none has no `components` key. Collect
the arrays across pages; each master appears on exactly one page.

A master is needed when an instance listed by the read references it, so `depth`
narrows the set: only instances at most `depth` levels below the frame count
(`depth: 0` lists the frame alone and no definition), and without `depth` every
instance in the frame does. Masters nested inside a needed master, through its own
instance leaves, are needed too, transitively, so every listed definition can be
expanded. `instances: "expand"` returns no `components`: the virtual children are
nodes. `compact` resources still cover the whole frame, as before.

Before FB-33, `components` was one object keyed by root ID on the first page only,
always holding every master referenced anywhere in the frame, so a frame whose
definitions together passed 64 KiB failed with `CONTEXT_ITEM_TOO_LARGE` even at
`depth: 0, compact: true`. A single definition larger than the page still fails, with
`error.field: "components"` and `itemId: "<rootId>"`; read that master with
`get_subtree {nodeId: "<rootId>"}` or use `instances: "expand"` to page its nodes
(`tests/context_components.rs`).

## Navigation links

Navigation is declared through authored props (no
migration, no new tool):

- `links` on any non-page node: an array of `{to?, on?, action?}`. `on` is
  `click` (default, includes tap) or `hover`; `action` is `navigate` (default),
  `overlay`, `back` or `close`. `to` is a root frame ID (a direct child of any
  page), required for navigate/overlay and absent for back/close. One link per
  `on`; `hover` only opens an overlay; `[]` means none (`update_node` cannot
  delete a key). A link is identified by `(nodeId, on)`.
- `flowStart` on a root frame: a flow name of 1–64 bytes, unique in the project.
  The default flow is the first by page order, then `sortKey`.

Validation (`crates/storage/src/validate/{links,navigation}.rs`): shapes are
checked per operation with `field` `links[i].<key>` (unknown link keys suggest
`on`/`to`/`action`) and `opIndex`. Destinations and duplicate flow names are
checked once at the end of the batch, so a node may link to a root frame created
later in the same batch; those errors carry `field` `links[i].to` or `flowStart`
and the source `nodeId`, without `opIndex`. A missing `to` that matches a root
frame `name` suggests that frame's ID; a nested frame suggests its root frame.
`reparent_node` that nests a link target or a `flowStart` frame fails.

Delete cascade: before validation, links whose `to` was deleted in the same batch
and not recreated are removed (an emptied `links` key is dropped) and their
sources join `changedIds`, so `get_changes` reports them under `nodes`. Deleting
and recreating a frame ID in one batch keeps links. A `to` that never existed
still fails; committed snapshots and bundles never hold dangling links.
`delete_subtree` also deletes the notes on the deleted nodes and returns them in
`deletedNoteIds` in the batch result and the dry run. `duplicate_subtree` points the
`links[].to` inside its copy that name a node of the copied subtree at that node's copy,
keeps the others and drops `flowStart` (see
[`SERVER-OPERATIONS.md`](SERVER-OPERATIONS.md#duplicating-a-subtree-duplicate_subtree)).

`get_design_context` adds `navigation` on the first page when the frame has any
outgoing link in its subtree, any incoming link or a `flowStart`:
`{flowStart?, out?: [{from, on, action, to?, toName?}], in?: [{from, fromFrame,
fromFrameName?, on, action}], truncated?}`. `out` is subtree preorder then array
order; `in` is project order (page, screen, preorder). Defaults are always
written out. Each list holds at most 50 entries; `truncated:true` says more
exist. `compact:true` returns the same block. Frames without navigation have no
key. Large link counts count against `budget` like other metadata.

Layout and render ignore both props. A binary older than this change rejects
every commit and context read of a project that already uses them
(`VALIDATION_FAILED props.links`); roll back by removing the props first.

## Finding nodes: `find_nodes`

Read-only search in one revision, for when the agent knows a name, visible copy,
kind or ID. Use `get_outline` when it needs structure. It does not filter the other
reads: outline, subtree and context keep their schemas and responses.

```json
{"projectId":"p_example","frameId":"welcome-dashboard-stacks","textContains":"Overview","properties":["text","fill"]}
```

| Field | Meaning |
| --- | --- |
| `projectId` | Required. |
| `nodeId` / `frameId` | Optional, mutually exclusive scope root (default: whole project). `frameId` must be a frame. |
| `kinds` | 1–8 of `page`, `frame`, `group`, `rectangle`, `text`, `image`, `instance`, `vector`; OR within the list. |
| `nameContains` | 1–128 characters, against `props.name`; nodes without a string name never match. |
| `textContains` | 1–256 characters, against `props.text` of text nodes only. |
| `ids` | 1–200 exact node IDs, for batch reads by ID. |
| `parentId` | One node ID; matches its direct children only (not deeper descendants). `parentId:<pageId>` with `kinds:["frame"]` lists the page's root frames. An unknown ID matches nothing. |
| `properties` | ≤20 authored prop keys to attach to every match, same column filter as `get_subtree`; omitted means no `props`. |
| `instances` | `reference` (default) or `expand`, as in `get_design_context`. `reference` searches authored nodes: an instance matches as itself and the virtual nodes inside it (IDs with `/`) are skipped. They are still searched when the request addresses them: a `nodeId` scope on the instance or inside it, `ids` (a virtual ID resolves), or `parentId`. `expand` searches every instance's virtual subtree. Part of cursor identity. |
| `paths` | `shared` replaces the `path` of every match by one `ancestors` map per page, `{"<id>": {kind, name?, parentId?}}`, and `matchedOn` by one list for the page. Follow `parentId` from the match: the map holds at least its 8 nearest ancestors, or all up to the scope root (which has no `parentId` there) unless `pathTruncated`. Omitted, each match has its own `path`. |
| `limit`, `budget`, `cursor`, `revision` | 1–200 matches per page (default 50), 1,024–65,536 bytes (default 65,536), and the usual cursor/revision. No `depth`, `theme` or `viewport`. |

At least one of `kinds`, `nameContains`, `textContains`, `ids`, `parentId` is required, otherwise
`INVALID_REQUEST`; criteria are ANDed. Matching lowercases both sides with
`str::to_lowercase` and tests substring containment. There is **no accent folding and
no Unicode normalization** (NFC/NFD): "Cafe" does not find "Café", and text
stored in a different normalization form than the query does not match.

Response:

```text
schemaVersion, projectId, revision, scope (root ID or null)
criteria      the requested criteria; ids are echoed as idCount, instances only when expand
scannedNodes  nodes searched in scope, totalMatches  matches in scope (both before paging,
              in the chosen instances mode)
skippedInstanceMatches  reference mode only, present when > 0: virtual nodes inside
              instances that match but were left out; repeat with instances:"expand"
              (narrowed by frameId or nodeId) to list them
matches[]     {id, kind, name, parentId, depth, path:[{id,kind,name}], pathTruncated?,
               matchedOn:["name"|"text"|"kind"|"id"|"parent"], textPreview?, props?}
truncated, nextCursor, limits {nodes, bytes}
```

- Matches are in preorder, the outline's order. `depth` counts from the scope root
  (a project-scope page is 0). `path` runs from the scope root to the parent, keeping
  the 8 nearest ancestors; `pathTruncated: true` appears only when it was cut.
- `textPreview` (only with `textContains`) is at most 120 characters (not bytes) of
  `props.text`, positioned around the first match.
- Three outcomes are distinct: no match is `totalMatches: 0`, `matches: []`,
  `truncated: false` (not an error); a complete answer is `truncated: false` with
  `nextCursor: null`; more pages is `truncated: true` with `nextCursor`. A single match
  larger than `budget` returns `CONTEXT_ITEM_TOO_LARGE` with `field: "matches"`, its `itemId` and `bytes`.
- Instance-heavy pages: before `instances` existed, `find_nodes` always searched the
  virtual children of every instance, so a broad page- or project-wide query (for
  example `kinds:["text"]`) returned and counted every instance's copy of its master
  and could run to many 64 KiB pages. `reference` is now the default, matching
  `get_design_context` and the outline: `get_outline` and `get_subtree` list an instance
  as one node with `componentId` and expanded `childCount` (virtual nodes only; slot
  content follows as its authored children), and list virtual nodes only for a virtual
  `nodeId` scope. Slot content (Task 59) has authored IDs, so reference mode matches and
  scans it, reporting its placed `parentId` `<instanceId>/<slotId>`. `totalMatches: 0` with `skippedInstanceMatches` means the
  only matches are inside instances, not that nothing matched.
- Read cursors (`find_nodes`, `get_outline`, `get_subtree`, `get_design_context` and the
  `list_*` tools): a cursor binds the project, the revision, the tool and every query
  field except `properties`, `paths`, `waitMs`, `budget`, `limit` and `revision`, which change
  neither the entry list nor its order, so a later page may change them and still continues the
  same read. Changing a bound field returns `INVALID_CURSOR` with that field named in
  the message and `error.field` (`kinds`, `nodeId`, `tool`, …); a commit since the
  first page returns `INVALID_CURSOR` naming both revisions, with `currentRevision`
  and `field:"cursor"`: restart without cursor. The cursor carries a one-letter
  code and a six-hex-digit digest per bound field for this, and is shorter than the
  single hash it carried before, so page boundaries under a byte budget do not move.
- Past revisions (Task 39): `render_frame {revision}` and explicit-revision reads
  (`find_nodes`, `get_outline`, `get_subtree`, `get_design_context`, the `list_*`
  tools) work for any revision within a window below the current one. Storage keeps,
  per commit, the previous stored row of every entity it wrote and rewinds the latest
  snapshot with them (`StorageBackend::revision_snapshot`). A rewind applies at most
  1,000 commits and 64 MiB of before-image text; a commit whose before-images exceed
  16 MiB stores none, and commits written before database schema 6 or restored from a
  bundle have none, so the window stops there. A past render gets the same job
  identity (`sceneKey`) as a render made while that revision was current, so a cached
  job is reused; a past read returns what the same read returned then, cursors
  included. Asset rows are never rewound (an asset imported later is dropped, every
  other one keeps its current row and readiness), and the project name, slug and
  privacy are not revisioned. Each past read or render rebuilds and validates the
  snapshot (no cache; see `TASK39-REPORT.md` for costs). A revision outside the
  window returns `REVISION_UNAVAILABLE` with `currentRevision`, `oldestRevision`,
  `field:"revision"` and a message naming the usable range. `export_nodes` and the
  HTTP scene routes still serve the latest revision only: another `revision` returns
  `REVISION_UNAVAILABLE` with `currentRevision` and a message saying so.
  Before-images are durable copies of overwritten and deleted rows, notes included,
  kept in the live database for the project's lifetime: the window bounds what a
  rewind reads, not what is retained, so deleted content stays in the commit history
  until a future pruning task removes it. Exported bundles drop the before-images.
- Text that holds private-use, format (Cf) or unassigned characters, such as an
  icon-font glyph U+E40D, is returned as raw UTF-8 like any text (a raw MCP
  `tools/call` over HTTP shows the bytes `EE 90 8D` in both `content` and
  `structuredContent`), but some clients display it as `""`. `find_nodes`,
  `get_subtree` and `get_design_context` entries that show such a text (`props.text`,
  else `textPreview`) add `textEscaped`: the same text as a JSON string body with
  those characters (and `"`, `\`, control characters) escaped as `\uXXXX` (a
  surrogate pair above U+FFFF). Plain text gets no `textEscaped`. Writes accept the
  raw character or the `\uXXXX` escape, in JSON operations and OCD quoted strings.
- Search by position or bounds is not supported. It would need a computed scene.
  Narrow by name/text/kind, then read bounds with `get_design_context` `viewports`
  or `inspect_layout` `nodeIds`. The search is a linear scan of the snapshot, with no
  full-text index; measurements are in `TASK06-REPORT.md`.
