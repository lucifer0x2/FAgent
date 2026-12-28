// Task 61: how long the web engine takes to draw 1,980 vectors, against as many glyphs and rounded
// boxes, in headless Chromium for WebGPU, WebGL2 and vello_cpu. Needs web/public/engine-wasm
// (npm run build:engine-wasm). Run it on a quiet machine:
//   node spikes/vello-gpu/icon-sheets.mjs [--runs 60] [--engine DIR] [--scenes DIR]
// --engine takes the engine from another folder, to compare two of them; --scenes takes what
// `paint_bench --sheets --write DIR` wrote before, so that nothing is built in between.
import { execFile } from "node:child_process";
import { cp, readFile, rm } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { serve } from "./serve.mjs";

const here = dirname(fileURLToPath(import.meta.url)), root = join(here, "../..");
const given = (name, otherwise) => {
  const at = process.argv.indexOf(name);
  return at < 0 ? otherwise : process.argv[at + 1];
};
const runs = Number(given("--runs", 60)), engine = given("--engine", join(root, "web/public/engine-wasm"));
const written = given("--scenes", null);
if (!(runs > 0) || !engine || written === undefined) throw Error("Usage: icon-sheets.mjs [--runs N] [--engine DIR] [--scenes DIR]");
process.env.PLAYWRIGHT_BROWSERS_PATH ??= join(root, ".runtime/browsers");
const NAMES = ["vectors", "glyphs", "boxes"];
const SCREEN = [3840, 2160];

const out = join(here, "out/icon-sheets");
await rm(out, { recursive: true, force: true });
if (written) await cp(written, out, { recursive: true });
else await promisify(execFile)("cargo", ["run", "-q", "--release", "-p", "fagent-engine-wasm", "--example", "paint_bench",
  "--", "--sheets", "--runs", "1", "--write", out], { cwd: root, maxBuffer: 8 << 20 });
await rm(join(here, "pkg/engine"), { recursive: true, force: true });
await cp(engine, join(here, "pkg/engine"), { recursive: true });
const scenes = await Promise.all(NAMES.map(async (name) => JSON.parse(await readFile(join(out, `${name}.scene.json`), "utf8"))));
// The two zooms of a 2x screen: 100 % and 50 %.
const jobs = [2, 1].map((scale) => ({ key: `${scale}`, scenes, scale, runs, size: SCREEN }));

const { chromium } = await import("playwright");
const server = await serve();
const browser = await chromium.launch({ channel: "chromium", headless: true });
const quantile = (values, q) => values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * q))];
try {
  const page = await browser.newPage();
  page.on("pageerror", (error) => console.error(String(error)));
  await page.goto(`${server.origin}/engine/`);
  await page.waitForFunction(() => window.engineCaptureReady);
  for (const backend of ["webgpu", "webgl2", "cpu"]) {
    const { shots, error, backend: got } = await page.evaluate((input) => window.engineCapture(input), {
      backend, jobs, resources: { fonts: scenes[0].fonts, assets: [] }, base: new URL("/out/icon-sheets/", server.origin).href,
    });
    if (got !== backend) { console.log(`${backend}: not available (${error ?? got})`); continue; }
    for (const { key, scale } of jobs) {
      const { ok, scenes: drawn, error } = shots[key];
      if (!ok) throw Error(`${backend} at ${50 * scale} %: ${error}`);
      const middle = drawn.map(({ times, first }, i) => {
        const encode = times.map((t) => t.encodeMs), whole = times.map((t) => t.encodeMs + t.submitMs);
        const half = quantile(encode, 0.5);
        console.log(`${backend} ${50 * scale} % ${NAMES[i]}: encode p50 ${half.toFixed(2)} p95 ${quantile(encode, 0.95).toFixed(2)}, ` +
          `with submit p50 ${quantile(whole, 0.5).toFixed(2)} p95 ${quantile(whole, 0.95).toFixed(2)} ms; first ${first.encodeMs.toFixed(2)} ms; ${first.nodes} nodes`);
        return half;
      });
      console.log(`${backend} ${50 * scale} %: vectors take ${(middle[0] / middle[1]).toFixed(2)} times as long to encode as glyphs (limit 1.5)`);
    }
  }
} finally {
  await browser.close();
  await server.close();
}
