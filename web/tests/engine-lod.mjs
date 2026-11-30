// Level-of-detail browser benchmark (Task 52 phase 3, AC 6): renderer=vello on WebGPU,
// 1440×900 at DPR 2 (screen 1440×900, so the default N is the 2880×1800-device-px one), a
// temporary native backend (SQLite in a temp dir, loopback port) seeded by
// engine-lod-fixture.mjs with ~50k- and ~200k-node boards, and a production build of this
// checkout. Per board and threshold (`?lodPx=32`, the default N, `?lodPx=0` = full detail):
//   - a pan at Fit: pointer moves every 16.7 ms (the wheel/trackpad cadence measured on a
//     real machine), after a short warm-up drag;
//   - a zoom from Fit to 100%: 300 wheel events, 16.7 ms apart, about the canvas centre.
// Measured: worker draw time per image (`renders` in `fagentEngine.status()`: encode +
// submit + transferToImageBitmap on the worker clock, an upper bound of encode + submit);
// the share of camera updates (page → worker `camera` messages) that get an image of
// exactly that camera; and the latency from the input event behind each shown camera to
// the image's arrival on the main thread (`drawn`). The draw cap is the session default
// (`maxDrawHz`, reported). AC 6 limits: draw p95 ≤ 16.7 ms (internal target 12 ms), ≥ 95%
// of camera updates at Fit get an image, latency p95 ≤ 50 ms; `?lodPx=0` is reported as the
// full-detail reference and not judged. A first, unmeasured load per board (cold scene cache)
// reports its load time and backend: the WebGPU probe can time out there (see coldLoad).
// Each zoom also reports per-band draw statistics (engine-bands.mjs, Task 53 phase 0).
// Usage: node web/tests/engine-lod.mjs [--boards 50k,200k] [--lod 32,default,0]
//     [--text outlines,atlas,bars] [--order lod|text|reverse] [--strict]
//   Every outlines row but `--lod 0` is judged; it also fails when the engine reports a
//   threshold other than the requested one, the last camera of a gesture is never drawn, or
//   the worker's draw history (newest draws only) no longer covers a whole gesture.
//   --text (default outlines): any name of TEXT_MODES in engine-bands.mjs, e.g. `atlas`
//   (?glyphAtlas=1), `bars` (?engineDebug=1&greekBelowPx=inf) or the Task 53 phase 1 policies
//   (`c8band`, `words`, `fBars`, …); every mode but outlines adds reference rows per
//   threshold, never judged. A row whose engine does not report the requested text mode fails.
//   --order: `lod` (default) runs the rows in `--lod` order (values may repeat, e.g.
//   `--lod 32,default,32`), each with every `--text` mode; `text` runs each text mode across
//   the `--lod` list; `reverse` runs the `lod` order last to first.
//   --strict exits non-zero when a judged row fails (AC 6, threshold, last camera, draw
//   history, backend other than WebGPU), when any row reports other text settings than
//   requested, or when no row was judged.
// Build first: the harness uses what is on disk and does not rebuild either input.
//   cargo build --release --locked -p fagent-server   (target/release/fagent-server; without
//     it the debug server is used, or set REPAINT_SERVER_BIN)
//   npm run build:engine-wasm                         (web/public/engine-wasm, the engine the
//     viewer build copies; the web bundle itself is built from this checkout on every run)
// summary.json records the sha256 of the server binary and of the engine wasm it ran.
// Writes artifacts/engine-lod/run-*/summary.json (ignored; one directory per run, so
// concurrent runs do not share files); everything temporary is removed, also on SIGINT/SIGTERM.
import { createHash } from "node:crypto";
import { existsSync, rmSync } from "node:fs";
import { mkdir, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { basename, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { killBackends, startBackend } from "./repaint-fixture.mjs";
import { serveViewer } from "./repaint-viewer.mjs";
import { launch } from "./engine-support.mjs";
import { BOARDS, seedBoard } from "./engine-lod-fixture.mjs";
import {
  bandLines,
  bandStats,
  EVENT_MS,
  movingSplit,
  paced,
  pacedZoom,
  textMismatch,
  textModes,
  textQuery,
} from "./engine-bands.mjs";

const REPO = fileURLToPath(new URL("../../", import.meta.url));
const OUT = join(REPO, "artifacts/engine-lod");
const ENGINE_WASM = join(REPO, "web/public/engine-wasm");
const RELEASE_SERVER = join(REPO, "target/release/fagent-server");
// Seeding and validating ~200k nodes on a debug server takes minutes; prefer a release one.
if (!process.env.REPAINT_SERVER_BIN && existsSync(RELEASE_SERVER))
  process.env.REPAINT_SERVER_BIN = RELEASE_SERVER;
const { values: args } = parseArgs({
  options: {
    boards: { type: "string", default: "50k,200k" },
    lod: { type: "string", default: "32,default,0" },
    text: { type: "string", default: "outlines" },
    order: { type: "string", default: "lod" },
    "pan-events": { type: "string", default: "120" },
    "zoom-events": { type: "string", default: "300" },
    strict: { type: "boolean", default: false },
  },
});
const TEXTS = textModes(args.text);
const LODS = args.lod.split(",").filter(Boolean);
/** `[lod, text]` per measured row of a board, in `--order`. */
const ROWS = (() => {
  if (args.order === "text") return TEXTS.flatMap((text) => LODS.map((lod) => [lod, text]));
  const rows = LODS.flatMap((lod) => TEXTS.map((text) => [lod, text]));
  if (args.order === "reverse") return rows.reverse();
  if (args.order === "lod") return rows;
  throw new Error(`--order ${args.order}: lod, text or reverse`);
})();
const AC = { drawP95: 16.7, target: 12, images: 0.95, latencyP95: 50 };

const pct = (values, p) => {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return Math.round(sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] * 10) / 10;
};

async function buildDist(outDir) {
  const require = createRequire(join(REPO, "web/package.json"));
  const { build } = await import(require.resolve("vite"));
  await build({
    root: join(REPO, "web"),
    configFile: join(REPO, "web/vite.config.ts"),
    logLevel: "warn",
    build: { outDir, emptyOutDir: true },
  });
  return outDir;
}

const sha256 = async (path) => createHash("sha256").update(await readFile(path)).digest("hex");

/** The prebuilt inputs this run used (see the header), by repository-relative path and hash. */
async function inputs(serverBinary) {
  const inRepo = (path) => (path.startsWith(REPO) ? relative(REPO, path) : basename(path));
  const manifest = JSON.parse(await readFile(join(ENGINE_WASM, "manifest.json"), "utf8"));
  const wasm = join(ENGINE_WASM, manifest.wasm);
  return {
    server: { path: inRepo(serverBinary), sha256: await sha256(serverBinary) },
    engineWasm: { path: inRepo(wasm), sha256: await sha256(wasm) },
  };
}

/** Page init script: input timestamps and the engine worker's camera/drawn messages. */
const PROBE = () => {
  const probe = (window.__lodProbe = { input: 0, cameras: [], drawn: [] });
  const key = (c) => `${c.scale}|${c.tx}|${c.ty}|${c.width}|${c.height}`;
  const stamp = (event) => (probe.input = event.timeStamp);
  addEventListener("wheel", stamp, { capture: true, passive: true });
  addEventListener("pointermove", stamp, { capture: true, passive: true });
  const Native = window.Worker;
  window.Worker = class extends Native {
    constructor(...rest) {
      super(...rest);
      this.addEventListener("message", ({ data }) => {
        if (data?.type === "drawn" && data.camera)
          probe.drawn.push({ at: performance.now(), key: key(data.camera) });
      });
    }
    postMessage(message, ...rest) {
      if (message?.type === "camera")
        probe.cameras.push({ at: performance.now(), input: probe.input, key: key(message.camera) });
      return super.postMessage(message, ...rest);
    }
  };
};

/** Camera updates and images since page time `from`, and worker draws between two marks. */
function gesture(probe, status, from, workerFrom, workerTo) {
  const cameras = probe.cameras.filter((c) => c.at >= from);
  // Cameras can repeat a key (a pan back over the same spot): each image belongs to the latest
  // same-key camera posted before it, never to a later one (no negative latency).
  const byKey = new Map();
  for (const camera of cameras) {
    if (!byKey.has(camera.key)) byKey.set(camera.key, []);
    byKey.get(camera.key).push(camera);
  }
  const shown = new Set();
  const latency = [];
  for (const image of probe.drawn.filter((d) => d.at >= from)) {
    const camera = byKey.get(image.key)?.findLast((c) => c.at <= image.at);
    if (!camera || shown.has(camera)) continue;
    shown.add(camera);
    latency.push(image.at - (camera.input || camera.at));
  }
  const last = cameras.at(-1);
  const lastImage = last && probe.drawn.find((d) => d.key === last.key && d.at >= last.at);
  const draw = status.renders
    .filter(([at]) => at >= workerFrom && at < workerTo)
    .map(([, ms]) => ms);
  // The worker keeps only its newest draws (workerRuntime.ts). A settled draw always precedes
  // workerFrom (drawnStatus, the warm-up drag), so a history that no longer reaches back before
  // it may have dropped the gesture's first draws: the percentiles would cover only its end.
  const drawsComplete = !status.renders.length || status.renders[0][0] < workerFrom;
  // Draws and images arrive in the same order: when the counts match, name the device scale
  // of the slowest draws (a zoom's cost depends on the band it crosses).
  const images = probe.drawn.filter((d) => d.at >= from);
  const slowest =
    images.length === draw.length
      ? draw
          .map((ms, i) => ({
            ms,
            scale: Math.round(Number(images[i].key.split("|")[0]) * 1000) / 1000,
          }))
          .sort((a, b) => b.ms - a.ms)
          .slice(0, 5)
      : undefined;
  return {
    slowest,
    cameras: cameras.length,
    images: shown.size,
    imageShare: cameras.length ? Math.round((shown.size / cameras.length) * 1000) / 1000 : null,
    draws: draw.length,
    drawsComplete,
    drawP50: pct(draw, 0.5),
    drawP95: pct(draw, 0.95),
    drawMax: draw.length ? Math.max(...draw) : null,
    latencyP50: pct(latency, 0.5),
    latencyP95: pct(latency, 0.95),
    lastEventMs: lastImage ? Math.round(lastImage.at - (last.input || last.at)) : null,
  };
}

const RENDER_KEYS = [
  "scale",
  "encodeMs",
  "submitMs",
  "visited",
  "nodes",
  "collapsed",
  "layers",
  "greeked",
  "culled",
];
const pick = (render) =>
  render
    ? Object.fromEntries(
        RENDER_KEYS.map((key) => [
          key,
          typeof render[key] === "number" ? Math.round(render[key] * 1000) / 1000 : render[key],
        ]),
      )
    : null;

/**
 * First load of a board in a fresh context (cold scene cache): load time, the backend it
 * ended on and any fallback note. Not measured further: on the ~200k board the WebGPU
 * renderer probe (3 s) times out during this load and the page falls back to WebGL2, which
 * would mix backends in the measured rows; the warm loads that follow attach WebGPU.
 */
async function coldLoad(context, base, board) {
  const page = await context.newPage();
  page.setDefaultTimeout(900_000);
  const notes = [];
  page.on("console", (message) => {
    if (message.text().startsWith("[fagent engine]")) notes.push(message.text());
  });
  const query = new URLSearchParams({
    project: board.projectId,
    page: "page",
    frame: ":all:",
    renderer: "vello",
  });
  const started = Date.now();
  await page.goto(`${base}/?${query}`);
  await page.getByText(`Scene r${board.revision}`, { exact: true }).waitFor();
  const loadMs = Date.now() - started;
  const { backend } = await page.evaluate(() => window.fagentEngine.status());
  await page.close();
  return { loadMs, backend, notes };
}

const DRAWN_TIMEOUT_MS = 30_000;
const QUIET_MS = 250;

/**
 * Engine status once it reports a backend and a draw (`lastRender`) and no draw has ended in
 * the last QUIET_MS (worker clock), so `lastRender` is the settled camera; a clear error if
 * that does not happen within DRAWN_TIMEOUT_MS. `status()` is async and waitForFunction takes
 * a returned Promise as truthy, so the predicate requests a status and checks the latest reply.
 */
async function drawnStatus(page, label) {
  await page.evaluate(() => (window.__lodStatusPoll = { pending: false, status: null }));
  try {
    const handle = await page.waitForFunction(
      (quietMs) => {
        const poll = window.__lodStatusPoll;
        if (window.fagentEngine && !poll.pending) {
          poll.pending = true;
          window.fagentEngine
            .status()
            .then((status) => (poll.status = status))
            .catch(() => {})
            .finally(() => (poll.pending = false));
        }
        const status = poll.status;
        if (!status?.backend || !status.lastRender) return null;
        const last = status.renders?.at(-1);
        return !last || status.now - last[0] - last[1] >= quietMs ? status : null;
      },
      QUIET_MS,
      { polling: 100, timeout: DRAWN_TIMEOUT_MS },
    );
    return await handle.jsonValue();
  } catch (error) {
    const last = await page.evaluate(() => window.__lodStatusPoll?.status).catch(() => null);
    throw new Error(
      `${label}: no settled engine draw within ${DRAWN_TIMEOUT_MS} ms ` +
        `(backend ${last?.backend ?? "none"}, lastRender ${last?.lastRender ? "set" : "none"}): ${error.message}`,
    );
  }
}

async function measure(context, base, board, lod, text) {
  const page = await context.newPage();
  page.setDefaultTimeout(900_000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  // Backend fallbacks (for example a WebGPU probe that timed out) are logged by the client.
  const notes = [];
  page.on("console", (message) => {
    if (message.text().startsWith("[fagent engine]")) notes.push(message.text());
  });
  const query = new URLSearchParams({
    project: board.projectId,
    page: "page",
    frame: ":all:",
    renderer: "vello",
    ...(lod === "default" ? {} : { lodPx: lod }),
    ...textQuery(text),
  });
  const label = `${board.name} lod=${lod}${text === "outlines" ? "" : ` text=${text}`}`;
  const started = Date.now();
  await page.goto(`${base}/?${query}`);
  await page.getByText(`Scene r${board.revision}`, { exact: true }).waitFor();
  const loadMs = Date.now() - started;
  const status = () => page.evaluate(() => window.fagentEngine.status());
  const now = () => page.evaluate(() => performance.now());
  const fitStatus = await drawnStatus(page, `${label} at Fit`);
  const box = await page.locator(".canvas-host").boundingBox();
  const cx = box.x + box.width / 2,
    cy = box.y + box.height / 2;

  // Pan at Fit: a warm-up drag, then the measured one (a pan keeps the band and threshold).
  const drag = async (count) => {
    await page.mouse.move(cx, cy);
    await page.mouse.down();
    await paced(page, count, (i) =>
      page.mouse.move(cx + 60 * Math.sin(i / 9), cy + 30 * Math.sin(i / 13)),
    );
    await page.mouse.up();
  };
  await drag(20);
  let from = await now();
  let workerFrom = (await status()).now;
  await drag(Number(args["pan-events"]));
  let after = await status();
  const pan = gesture(
    await page.evaluate(() => window.__lodProbe),
    after,
    from,
    workerFrom,
    after.now,
  );
  const panRender = pick(after.lastRender);

  // Zoom from Fit to 100%: equal wheel steps whose product is 1 / (Fit zoom).
  await page.mouse.move(cx, cy);
  const fitZoom = (await drawnStatus(page, `${label} after the pan`)).lastRender.scale / 2;
  from = await now();
  workerFrom = (await status()).now;
  const deltaY = await pacedZoom(page, fitZoom, Number(args["zoom-events"]));
  after = await status();
  const zoom = gesture(
    await page.evaluate(() => window.__lodProbe),
    after,
    from,
    workerFrom,
    after.now,
  );
  const zoomLabel = (await page.locator(".zoom-controls").innerText()).replace(/\s+/g, " ").trim();
  await page.close();
  const split = movingSplit(after.renders, workerFrom, after.now);
  return {
    lod,
    text,
    textMode: fitStatus.textMode,
    // JSON has no Infinity: "inf" means every line as bars; null is the engine default.
    greekBelowPx: fitStatus.greekBelowPx === Infinity ? "inf" : fitStatus.greekBelowPx,
    textLod: after.textLod ?? null,
    // Null when the engine draws the requested text mode before and after the zoom.
    textMismatch: textMismatch(text, fitStatus) ?? textMismatch(text, after),
    collapseBelowPx: fitStatus.lod?.collapseBelowPx,
    backend: fitStatus.backend,
    pacing: fitStatus.pacing,
    loadMs,
    engineFrames: fitStatus.frames?.length,
    fit: pick(fitStatus.lastRender),
    pan: { ...pan, lastRender: panRender },
    zoom: {
      ...zoom,
      fitZoom: Math.round(fitZoom * 10000) / 10000,
      deltaY: Math.round(deltaY * 100) / 100,
      endLabel: zoomLabel,
      lastRender: pick(after.lastRender),
      bands: bandStats(after.renders, workerFrom, after.now),
      ...(split ? { bandsMoving: split.moving, bandsRest: split.rest } : {}),
    },
    // Engine text cache after the zoom (`{entries, bytes, hits, misses, evictions}`), if any.
    textCache: after.textCache ?? null,
    notes,
    errors,
  };
}

/**
 * AC 6 for one row. The requested threshold decides: `?lodPx=0` (full detail) is the
 * reference and not judged; every other row is, and fails when the engine reports a
 * threshold other than the one requested (0 for the default N means LOD never applied).
 * Rows with another text mode than outlines (atlas, bars) are references too.
 */
function judge(row) {
  if (row.lod === "0" || row.text !== "outlines") return { judged: false };
  const n = row.collapseBelowPx;
  const checks = {
    lodApplied:
      typeof n === "number" && (row.lod === "default" ? n > 0 : n === Number(row.lod)),
    // The last camera of each gesture must reach the screen.
    panLastEvent: row.pan.lastEventMs !== null,
    zoomLastEvent: row.zoom.lastEventMs !== null,
    // Draw percentiles over the whole gesture, not a truncated tail of it.
    panDrawWindow: row.pan.drawsComplete,
    zoomDrawWindow: row.zoom.drawsComplete,
    panDraw: row.pan.drawP95 !== null && row.pan.drawP95 <= AC.drawP95,
    zoomDraw: row.zoom.drawP95 !== null && row.zoom.drawP95 <= AC.drawP95,
    panImages: row.pan.imageShare !== null && row.pan.imageShare >= AC.images,
    panLatency: row.pan.latencyP95 !== null && row.pan.latencyP95 <= AC.latencyP95,
    zoomLatency: row.zoom.latencyP95 !== null && row.zoom.latencyP95 <= AC.latencyP95,
    webgpu: row.backend === "webgpu",
  };
  return { judged: true, pass: Object.values(checks).every(Boolean), checks };
}

function print(board, row, verdict) {
  const cell = (g) =>
    `draw p50/p95 ${g.drawP50}/${g.drawP95} ms (${g.draws} draws${g.drawsComplete ? "" : ", history truncated"}), images ${g.images}/${g.cameras} (${Math.round((g.imageShare ?? 0) * 1000) / 10}%), latency p50/p95 ${g.latencyP50}/${g.latencyP95} ms, last event ${g.lastEventMs} ms`;
  const status = verdict.judged
    ? verdict.pass
      ? "PASS"
      : `FAIL ${Object.entries(verdict.checks)
          .filter(([, ok]) => !ok)
          .map(([name]) => name)
          .join(",")}`
    : "reference";
  const text =
    row.text === "outlines"
      ? ""
      : ` text=${row.text} (${row.textMode}, greek below ${row.greekBelowPx ?? "default"} px` +
        `${row.textLod ? `, textLod ${JSON.stringify(row.textLod)}` : ""})`;
  const split = row.zoom.bandsMoving
    ? `\n    while moving:\n${bandLines(row.zoom.bandsMoving, "      ").join("\n")}` +
      `\n    at rest:\n${bandLines(row.zoom.bandsRest, "      ").join("\n")}`
    : "";
  const extra =
    (row.textMismatch ? `\n  TEXT MISMATCH: ${row.textMismatch}` : "") +
    (row.textCache ? `\n  text cache: ${JSON.stringify(row.textCache)}` : "");
  console.log(
    `${board.name} lod=${row.lod}${text} (N ${row.collapseBelowPx} px, ${row.backend}, cap ${row.pacing?.maxDrawHz}/s, frame ${row.pacing?.frameMs} ms, load ${row.loadMs} ms) ${status}${row.notes.length ? `\n  notes: ${row.notes.join(" | ")}` : ""}\n` +
      `  fit: visited ${row.fit?.visited}, collapsed ${row.fit?.collapsed}, layers ${row.fit?.layers}, encode ${row.fit?.encodeMs} + submit ${row.fit?.submitMs} ms\n` +
      `  pan at Fit: ${cell(row.pan)}\n` +
      `  zoom Fit→100% (${row.zoom.fitZoom} → ${row.zoom.endLabel}): ${cell(row.zoom)}\n` +
      `    slowest zoom draws (ms @ device scale): ${row.zoom.slowest?.map((d) => `${d.ms}@${d.scale}`).join(", ") ?? "n/a"}\n` +
      `    zoom by device-scale band (engine encode/submit):\n` +
      bandLines(row.zoom.bands, "      ").join("\n") +
      split +
      extra,
  );
}

// Each run gets its own directory (bundle and summary), so concurrent runs in one checkout
// never empty, delete or overwrite each other's files. The bundle is always removed; the run
// directory too when no summary was written.
await mkdir(OUT, { recursive: true });
const RUN = await mkdtemp(join(OUT, "run-"));
const DIST = join(RUN, "dist");
const SUMMARY = join(RUN, "summary.json");
const cleanUp = () => rmSync(existsSync(SUMMARY) ? DIST : RUN, { recursive: true, force: true });

// Interrupted runs still remove the detached backend, its data root and the bundle; the
// browser goes with Playwright's own exit handler.
for (const [signal, code] of [["SIGINT", 130], ["SIGTERM", 143]])
  process.once(signal, () => {
    console.error(`${signal}: stopping the temporary backend and removing temporary files`);
    killBackends();
    cleanUp();
    process.exit(code);
  });

// startBackend removes its own child and data root when the backend never becomes ready.
const backend = await startBackend().catch((error) => {
  cleanUp();
  throw error;
});
let viewer, browser;
const summary = { viewport: "1440x900", dpr: 2, ac: AC, eventMs: EVENT_MS, boards: [] };
let failed = false;
let judgedRows = 0;
try {
  summary.inputs = await inputs(backend.binary);
  console.log(
    `server ${summary.inputs.server.path} sha256 ${summary.inputs.server.sha256.slice(0, 12)}, ` +
      `engine ${summary.inputs.engineWasm.path} sha256 ${summary.inputs.engineWasm.sha256.slice(0, 12)}`,
  );
  const dist = await buildDist(DIST);
  viewer = await serveViewer(REPO, dist, backend.base);
  browser = await launch({ gpu: true });
  summary.browser = `${process.env.FAGENT_TEST_CHANNEL ?? "chromium"} ${browser.version()}`;
  for (const name of args.boards.split(",")) {
    const shape = BOARDS[name];
    if (!shape) throw new Error(`unknown board ${name} (${Object.keys(BOARDS)})`);
    const board = { name, ...(await seedBoard(backend.base, name, shape)) };
    console.log(
      `${name}: ${board.nodes} nodes in ${board.frames} frames, ${board.operations} operations in ${board.batches} batches, seeded in ${board.seedMs} ms`,
    );
    // One context per board: later loads reuse the worker's persistent scene cache.
    const context = await browser.newContext({
      viewport: { width: 1440, height: 900 },
      screen: { width: 1440, height: 900 },
      deviceScaleFactor: 2,
    });
    await context.addInitScript(() => localStorage.setItem("left-open", "false"));
    await context.addInitScript(PROBE);
    const cold = await coldLoad(context, viewer.url, board);
    console.log(
      `${name} cold load: ${cold.loadMs} ms on ${cold.backend}${cold.notes.length ? ` (${cold.notes.join(" | ")})` : ""}`,
    );
    const rows = [];
    for (const [lod, text] of ROWS) {
      const row = await measure(context, viewer.url, board, lod, text);
      row.verdict = judge(row);
      if (row.verdict.judged) judgedRows++;
      if (row.verdict.judged && !row.verdict.pass) failed = true;
      // A reference row drawn with other text settings than requested measures nothing.
      if (row.textMismatch) failed = true;
      print(board, row, row.verdict);
      rows.push(row);
    }
    await context.close();
    summary.boards.push({ ...board, cold, order: args.order, rows });
  }
  // A run that judged nothing (only `--lod 0`) proves nothing: it is not a pass.
  if (!judgedRows) failed = true;
  summary.judgedRows = judgedRows;
  await writeFile(SUMMARY, JSON.stringify(summary, null, 2) + "\n");
  console.log(
    `AC 6: ${failed ? "FAIL" : "PASS"} (${judgedRows} rows judged${judgedRows ? "" : ": none"}; summary: ${relative(REPO, SUMMARY)})`,
  );
  if (args.strict && failed) process.exitCode = 1;
} finally {
  // Every step runs even when an earlier one fails, so a browser or preview shutdown error
  // never leaves the backend, its data root or the bundle behind. Failures are reported and
  // fail the run without hiding an error the run itself threw.
  const steps = [
    ["browser close", () => browser?.close()],
    ["viewer stop", () => viewer?.stop()],
    // A failed stop leaves its forced teardown registered: run it.
    ["backend stop", () => backend.stop().catch((error) => (killBackends(), Promise.reject(error)))],
    ["temporary files", () => cleanUp()],
  ];
  for (const [label, step] of steps) {
    try {
      await step();
    } catch (error) {
      console.error(`cleanup: ${label} failed: ${error?.stack ?? error}`);
      process.exitCode = 1;
    }
  }
}
