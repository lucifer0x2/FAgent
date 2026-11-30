// Board benchmark for renderer=vello vs Canvas2D (Task 30): the 12-frame / 4 944-node page
// of repaint-fixture.mjs on a temporary native backend (SQLite in a temp dir, loopback port),
// a production build of this checkout, Chromium full build in new headless mode (real GPU),
// 1440×900 at DPR 2. Measures cold load, main-thread long tasks while loading, panning and
// zooming (PerformanceObserver), and the engine's worker-side draw times at Fit and 100%.
// Level of detail (Task 52): Fit with `?lodPx=` 0, 20 and 32 (the default N at this size), with
// encode/submit over a short pan; `--strict` also fails unless 32 collapses and 0 does not (at
// Fit, about 0.19 device px per unit, the ramp halves N: 20 → 10 px collapses nothing here).
// Usage: node web/tests/engine-board.mjs [--renderers vello,canvas2d] [--layers open,closed] [--strict]
//   --strict fails when a vello main-thread long task exceeds 50 ms with the Layers panel
//   closed (the panel renders one row per node on the main thread for either renderer).
//   --bands (Task 53) runs only the zoom-band rows instead: `--lod` (default 0,32) × `--text`
//   (default outlines,atlas,bars; any name of TEXT_MODES in engine-bands.mjs, e.g. glyphrun,
//   c8band, words, fBars), Layers closed, Fit → 100% in 600 wheel events 16.7 ms apart; per
//   LOD band (engine-bands.mjs) encode/submit p50/p95 and glyph counts, split into draws while
//   moving and at rest for `whileMoving` policies, plus the engine's `textCache` after the
//   zoom, in summary.json under `bands`. `--rows-order reverse` runs the rows last to first.
//   Each row fails unless the engine draws on WebGPU with the requested settings before and
//   after the zoom and its draw history covers the whole zoom. Prefers the release server
//   (target/release/fagent-server) when built.
// Usage (bands): node web/tests/engine-board.mjs --bands [--lod 0,32] [--text outlines,atlas,bars]
//     [--rows-order forward|reverse]
// Writes artifacts/engine-board/summary.json (ignored); everything temporary is removed.
import { existsSync } from "node:fs";
import { mkdir, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { createRequire } from "node:module";
import { seedProject, startBackend } from "./repaint-fixture.mjs";
import { serveViewer } from "./repaint-viewer.mjs";
import { launch, LONG_TASKS } from "./engine-support.mjs";
import {
  bandStats,
  movingSplit,
  pacedZoom,
  printBands,
  textMismatch,
  textModes,
  textQuery,
} from "./engine-bands.mjs";

const REPO = fileURLToPath(new URL("../../", import.meta.url));
const OUT = join(REPO, "artifacts/engine-board");
const { values: args } = parseArgs({
  options: {
    // "vello-atlas": renderer=vello with the experimental glyph atlas (?glyphAtlas=1).
    renderers: { type: "string", default: "canvas2d,vello,vello-atlas" },
    layers: { type: "string", default: "open,closed" },
    strict: { type: "boolean", default: false },
    bands: { type: "boolean", default: false },
    // `--bands` rows only.
    lod: { type: "string", default: "0,32" },
    text: { type: "string", default: "outlines,atlas,bars" },
    "rows-order": { type: "string", default: "forward" },
  },
});
if (!["forward", "reverse"].includes(args["rows-order"]))
  throw new Error(`--rows-order ${args["rows-order"]}: forward or reverse`);
if (args.bands) textModes(args.text);
const RELEASE_SERVER = join(REPO, "target/release/fagent-server");
if (args.bands && !process.env.REPAINT_SERVER_BIN && existsSync(RELEASE_SERVER))
  process.env.REPAINT_SERVER_BIN = RELEASE_SERVER;
const pct = (values, p) => {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return Math.round(sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] * 10) / 10;
};

async function buildDist() {
  const require = createRequire(join(REPO, "web/package.json"));
  const { build } = await import(require.resolve("vite"));
  const outDir = join(OUT, "dist");
  await build({
    root: join(REPO, "web"),
    configFile: join(REPO, "web/vite.config.ts"),
    logLevel: "warn",
    build: { outDir, emptyOutDir: true },
  });
  return outDir;
}

const phase = (durations) => ({
  count: durations.length,
  maxMs: durations.length ? Math.max(...durations) : 0,
  over50: durations.filter((d) => d > 50).length,
});

async function pan(page, steps) {
  const box = await page.locator(".canvas-host").boundingBox();
  const x = box.x + box.width / 2,
    y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let i = 1; i <= steps; i++) {
    await page.mouse.move(x - (i % 30) * 12 + 180, y - (i % 30) * 6 + 90);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
  }
  await page.mouse.up();
}

/** Worker draw times (encode + submit, worker clock) between two worker-clock marks. */
function draws(status, from, to) {
  const renders = status.renders.filter(([at]) => at >= from && at < to);
  const draw = renders.map(([, ms]) => ms);
  const gaps = renders.slice(1).map(([at], i) => at - renders[i][0]);
  return {
    renders: renders.length,
    drawP50: pct(draw, 0.5),
    drawP95: pct(draw, 0.95),
    drawMax: draw.length ? Math.max(...draw) : null,
    intervalP50: pct(gaps, 0.5),
    intervalP95: pct(gaps, 0.95),
  };
}

/** Fit with `?lodPx=<lodPx>`: `lastRender` and encode/submit percentiles over a short pan. */
async function lodAtFit(browser, base, projectId, revision, lodPx) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
  });
  await context.addInitScript(() => localStorage.setItem("left-open", "false"));
  const page = await context.newPage();
  page.setDefaultTimeout(180_000);
  const query = new URLSearchParams({
    project: projectId,
    page: "page",
    frame: ":all:",
    renderer: "vello",
    engineDebug: "1",
    lodPx: String(lodPx),
  });
  await page.goto(`${base}/?${query}`);
  await page.getByText(`Scene r${revision}`, { exact: true }).waitFor();
  await page.waitForTimeout(1500);
  const status = () => page.evaluate(() => window.fagentEngine.status());
  const { lastRender: fit, lod } = await status();
  // The disabled Level of detail select names the pinned value, not the stored preset.
  const control = await page
    .getByRole("combobox", { name: /^Level of detail/ })
    .getAttribute("title");
  // A pan keeps the scale, so every draw uses the same band and threshold.
  const box = await page.locator(".canvas-host").boundingBox();
  const x = box.x + box.width / 2,
    y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  const samples = new Map();
  for (let i = 1; i <= 60; i++) {
    await page.mouse.move(x + (i % 20) * 3, y + (i % 20) * 2);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
    const { lastRender } = await status();
    samples.set(JSON.stringify(lastRender), lastRender);
  }
  await page.mouse.up();
  await context.close();
  const renders = [...samples.values()];
  const encode = renders.map((r) => r.encodeMs);
  const submit = renders.map((r) => r.submitMs);
  const { scale, layers, visited, nodes, collapsed, greeked } = fit;
  return {
    lodPx: lod.collapseBelowPx,
    control,
    fit: { scale, layers, visited, nodes, collapsed, greeked },
    draws: renders.length,
    encodeP50: pct(encode, 0.5),
    encodeP95: pct(encode, 0.95),
    submitP50: pct(submit, 0.5),
    submitP95: pct(submit, 0.95),
  };
}

async function run(browser, base, projectId, revision, renderer, layers) {
  const vello = renderer.startsWith("vello");
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
  });
  await context.addInitScript(LONG_TASKS);
  // The Layers panel renders one row per node (4 945 here) on the main thread for either
  // renderer; "closed" isolates the canvas path from that app-shell cost.
  if (layers === "closed")
    await context.addInitScript(() => localStorage.setItem("left-open", "false"));
  const page = await context.newPage();
  page.setDefaultTimeout(180_000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const query = new URLSearchParams({
    project: projectId,
    page: "page",
    frame: ":all:",
    renderer: vello ? "vello" : renderer,
    ...(renderer === "vello-atlas" ? { glyphAtlas: "1" } : {}),
    engineDebug: "1",
  });
  // Page clock and (vello) worker clock at each phase boundary.
  const marks = [];
  const mark = async () =>
    marks.push({
      page: await page.evaluate(() => performance.now()),
      worker: vello
        ? await page.evaluate(() => window.fagentEngine.status().then((s) => s.now))
        : 0,
    });
  const started = Date.now();
  await page.goto(`${base}/?${query}`);
  await page.getByText(`Scene r${revision}`, { exact: true }).waitFor();
  const loadMs = Date.now() - started;
  await page.waitForTimeout(1500);
  await mark(); // 0: loaded, at Fit
  const fit = vello
    ? (await page.evaluate(() => window.fagentEngine.status())).lastRender
    : null;
  await pan(page, 90);
  await page.waitForTimeout(300);
  await mark(); // 1
  const box = await page.locator(".canvas-host").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  for (let i = 0; i < 24; i++) {
    await page.mouse.wheel(0, i < 12 ? -40 : 40);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
  }
  await page.waitForTimeout(300);
  await mark(); // 2
  // 100%: Fit is about 0.14 here; eleven keyboard steps of 1.2 reach ~1.
  await page.locator(".canvas-host").focus();
  for (let i = 0; i < 11; i++) await page.keyboard.press("+");
  await page.waitForTimeout(500);
  await mark(); // 3
  const at100 = vello
    ? (await page.evaluate(() => window.fagentEngine.status())).lastRender
    : null;
  await pan(page, 90);
  await page.waitForTimeout(300);
  await mark(); // 4
  const tasks = (await page.evaluate(() => window.__longTasks)) ?? [];
  const between = (a, b) =>
    phase(
      tasks
        .filter((t) => t.start >= (a < 0 ? 0 : marks[a].page) && t.start < marks[b].page)
        .map((t) => t.duration),
    );
  const result = {
    renderer,
    layers,
    loadMs,
    longTasks: {
      load: between(-1, 0),
      panFit: between(0, 1),
      zoom: between(1, 2),
      pan100: between(3, 4),
      all: phase(tasks.map((t) => t.duration)),
    },
    zoomLabel: (await page.locator(".zoom-controls").innerText()).replace(/\s+/g, " ").trim(),
    errors,
  };
  if (vello) {
    const status = await page.evaluate(() => window.fagentEngine.status());
    result.engine = {
      backend: status.backend,
      ...(await page.evaluate(() => {
        const { loadMs, initMs } = window.fagentEngine.state();
        return { moduleLoadMs: loadMs, backendInitMs: initMs };
      })),
      fit,
      at100,
      panFit: draws(status, marks[0].worker, marks[1].worker),
      zoom: draws(status, marks[1].worker, marks[2].worker),
      pan100: draws(status, marks[3].worker, marks[4].worker),
    };
  }
  await context.close();
  return result;
}

/** The default rows: renderers × Layers states, then Fit with lodPx 0/20/32 (`--strict`). */
async function defaultRows(browser, base, project) {
  const results = [];
  for (const layers of args.layers.split(","))
    for (const renderer of args.renderers.split(","))
      results.push(
        await run(browser, base, project.projectId, project.revision, renderer, layers),
      );
  const fitAt = (lodPx) => lodAtFit(browser, base, project.projectId, project.revision, lodPx);
  const lod = args.renderers.split(",").includes("vello")
    ? { off: await fitAt(0), px20: await fitAt(20), px32: await fitAt(32) }
    : undefined;
  const summary = { nodes: project.nodes, frames: 12, dpr: 2, viewport: "1440x900", results, lod };
  await writeFile(join(OUT, "summary.json"), JSON.stringify(summary, null, 2) + "\n");
  console.log(JSON.stringify(summary, null, 1));
  // The canvas path: with the Layers panel closed nothing else renders per node.
  const vello = results.find((r) => r.renderer === "vello" && r.layers === "closed");
  if (args.strict && vello && vello.longTasks.all.maxMs > 50)
    throw new Error(`vello main-thread long task ${vello.longTasks.all.maxMs} ms`);
  if (args.strict && lod && !(lod.px32.fit.collapsed > 0 && lod.off.fit.collapsed === 0))
    throw new Error(
      `Fit collapsed ${lod.px32.fit.collapsed} at lodPx 32, ${lod.off.fit.collapsed} at 0`,
    );
  if (
    args.strict &&
    lod &&
    !(
      lod.px32.control === "Level of detail: Pinned: 32 px" &&
      lod.off.control === "Level of detail: Pinned: off"
    )
  )
    throw new Error(`Level of detail select shows ${lod.px32.control} / ${lod.off.control}`);
}

const BAND_ZOOM_EVENTS = 600;

/**
 * Why `status` does not show the requested row (backend, threshold, text mode), or null.
 */
function rowMismatch(status, lodPx, text) {
  if (status.backend !== "webgpu") return `backend ${status.backend}`;
  if (status.lod?.collapseBelowPx !== lodPx) return `lod ${status.lod?.collapseBelowPx}`;
  return textMismatch(text, status);
}

/**
 * One `--bands` row: Layers closed, Fit → 100% in BAND_ZOOM_EVENTS wheel events (one every
 * 16.7 ms) about the canvas centre, per-band encode/submit and glyph counts. Throws unless the
 * engine draws on WebGPU with the requested threshold and text mode at Fit and after the zoom,
 * and its draw history still covers the whole zoom.
 */
async function bandRow(browser, base, project, lodPx, text) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
  });
  await context.addInitScript(() => localStorage.setItem("left-open", "false"));
  const page = await context.newPage();
  page.setDefaultTimeout(180_000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const query = new URLSearchParams({
    project: project.projectId,
    page: "page",
    frame: ":all:",
    renderer: "vello",
    engineDebug: "1",
    lodPx: String(lodPx),
    ...textQuery(text),
  });
  await page.goto(`${base}/?${query}`);
  await page.getByText(`Scene r${project.revision}`, { exact: true }).waitFor();
  await page.waitForTimeout(1500);
  const status = () => page.evaluate(() => window.fagentEngine.status());
  const fit = await status();
  const label = `lodPx=${lodPx} text=${text}`;
  const atFit = rowMismatch(fit, lodPx, text);
  if (atFit) throw new Error(`${label}: engine reports ${atFit} at Fit`);
  if (!fit.lastRender) throw new Error(`${label}: no engine draw at Fit`);
  const box = await page.locator(".canvas-host").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  const fitZoom = fit.lastRender.scale / 2;
  const workerFrom = (await status()).now;
  const deltaY = await pacedZoom(page, fitZoom, BAND_ZOOM_EVENTS);
  const after = await status();
  const endLabel = (await page.locator(".zoom-controls").innerText()).replace(/\s+/g, " ").trim();
  await context.close();
  const afterZoom = rowMismatch(after, lodPx, text);
  if (afterZoom) throw new Error(`${label}: engine reports ${afterZoom} after the zoom`);
  // The worker keeps only its newest draws: the zoom's first ones must still be there.
  if (after.renders.length && after.renders[0][0] >= workerFrom)
    throw new Error(`${label}: draw history no longer covers the zoom`);
  if (!after.renders.some(([start]) => start >= workerFrom))
    throw new Error(`${label}: no draw completed during the zoom`);
  const { scale, glyphs, greeked, collapsed, encodeMs, submitMs } = fit.lastRender;
  const split = movingSplit(after.renders, workerFrom, after.now);
  return {
    lodPx,
    text,
    query: textQuery(text),
    textMode: fit.textMode,
    // JSON has no Infinity: "inf" means every line as bars; null is the engine default.
    greekBelowPx: fit.greekBelowPx === Infinity ? "inf" : fit.greekBelowPx,
    textLod: after.textLod ?? null,
    textRest: after.textRest ?? null,
    backend: fit.backend,
    fit: { scale, glyphs, greeked, collapsed, encodeMs, submitMs },
    fitZoom: Math.round(fitZoom * 10000) / 10000,
    deltaY: Math.round(deltaY * 100) / 100,
    endLabel,
    drawsComplete: true,
    bands: bandStats(after.renders, workerFrom, after.now),
    ...(split ? { bandsMoving: split.moving, bandsRest: split.rest } : {}),
    // Engine text cache after the zoom (`{entries, bytes, hits, misses, evictions}`), if any.
    textCache: after.textCache ?? null,
    errors,
  };
}

/** `--bands`: only the band rows, `--lod` × `--text`, in `--rows-order`. */
async function bandRows(browser, base, project) {
  const lods = args.lod.split(",").map(Number);
  if (lods.some((px) => !Number.isFinite(px) || px < 0)) throw new Error(`--lod ${args.lod}`);
  const rows = lods.flatMap((lodPx) => textModes(args.text).map((text) => ({ lodPx, text })));
  if (args["rows-order"] === "reverse") rows.reverse();
  const bands = [];
  for (const { lodPx, text } of rows) {
    const row = await bandRow(browser, base, project, lodPx, text);
    console.log(
      `lodPx=${lodPx} text=${text}: Fit ${row.fitZoom} → ${row.endLabel}, ` +
        `${row.fit.glyphs} glyphs at Fit, text cache ${JSON.stringify(row.textCache)}`,
    );
    printBands(row.bands);
    if (row.bandsMoving) {
      console.log("  while moving:");
      printBands(row.bandsMoving, "    ");
      console.log("  at rest:");
      printBands(row.bandsRest, "    ");
    }
    bands.push(row);
  }
  const summary = {
    nodes: project.nodes,
    frames: 12,
    dpr: 2,
    viewport: "1440x900",
    zoomEvents: BAND_ZOOM_EVENTS,
    rowsOrder: args["rows-order"],
    bands,
  };
  await writeFile(join(OUT, "summary.json"), JSON.stringify(summary, null, 2) + "\n");
}

await mkdir(OUT, { recursive: true });
const backend = await startBackend();
let viewer, browser, project;
try {
  project = await seedProject(backend.base);
  const dist = await buildDist();
  viewer = await serveViewer(REPO, dist, backend.base);
  browser = await launch({ gpu: true });
  if (args.bands) await bandRows(browser, viewer.url, project);
  else await defaultRows(browser, viewer.url, project);
} finally {
  await browser?.close();
  await viewer?.stop();
  await project?.close();
  await backend.stop();
  await rm(join(OUT, "dist"), { recursive: true, force: true });
}
