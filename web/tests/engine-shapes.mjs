// Joined shapes, tapers, long dashes and smoothed corners in the engine (Task 65), with paints, shadows, turns
// and copies, in the pinned Chromium: they look alike on WebGPU, WebGL2 and vello_cpu. `KEEP=<folder>` writes the boards there.
import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { decodePNG } from "../../spikes/native-paint-parity/png.mjs";
import { launch, withFixture } from "./engine-support.mjs";

const node = (id, kind, parentId, sortKey, props) => ({ id, kind, parentId, sortKey, props });
const sky = { type: "linear", angle: 160, stops: [[0, "#fff1c4"], [1, "#3d6bd9"]] };
const DISC = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const WAVE = "M2 14C6 2 10 2 12 12S18 22 22 10";

const looks = [
  // Shapes in layers of their own, in a paint and in a color that is seen through.
  ["vector", { fill: sky, path: [{ d: DISC }, { d: "M10 9h13v14h-13z", op: "exclude" }, { d: "M0 11h24v3h-24z", op: "subtract" }] }],
  ["vector", { fill: "#ff2d55b0", path: [{ d: "M12 1L18.5 21L1.5 8.5h21L5.5 21z" }, { d: DISC, op: "intersect" }] }],
  ["vector", { path: WAVE, stroke: { color: "#13182a", width: 4, taper: [1, 0] } }],
  ["vector", { path: WAVE, stroke: { color: "#13182a", width: 2, dash: [4, 3, 0.01, 3], dashOffset: 2 } }],
  ["rectangle", { fill: sky, radius: 30, cornerSmoothing: 1, shadow: [{ y: 6, blur: 14, color: "#13182a80" }] }],
  ["rectangle", { fill: "#ffffff", radius: 24, cornerSmoothing: 0.6, stroke: { color: "#d62456", width: 4, dash: [12, 8, 0.01, 8], cap: "round" } }],
  ["rectangle", { rotate: 20, radius: 24, cornerSmoothing: 1, stroke: { color: sky, width: 8, dash: [12, 8, 4, 8], align: "center" } }],
  ["vector", {
    fill: ["#fde047", { ...sky, opacity: 0.6, blendMode: "multiply" }], shadow: [{ y: 4, blur: 6, color: "#13182a80" }],
    path: [{ d: DISC }, { d: "M10 9h13v14h-13z", op: "exclude" }, { d: "M0 11h24v3h-24z", op: "subtract" }],
  }],
  ["frame", {
    width: 50, height: 50, radius: 16, cornerSmoothing: 0.6, stroke: { color: sky, width: 4, dash: [0.01, 7], cap: "round" },
    repeat: { type: "linear", count: 3, offset: [28, 28] },
  }],
];
const nodes = [
  node("page", "page", null, 0, { name: "Website" }),
  node("frame", "frame", "page", 0, {
    name: "Screen", width: 390, height: 395, radius: 32, cornerSmoothing: 0.6, fill: "#e2e8f0",
  }),
  ...looks.map(([kind, look], i) =>
    node(`look${i}`, kind, "frame", i, {
      x: 15 + (i % 3) * 125, y: 15 + Math.floor(i / 3) * 125, width: 110, height: 110, ...look,
    }),
  ),
  // At the edge of the frame, which clips it.
  node("edge", "vector", "frame", 12, { x: 340, y: 205, width: 80, height: 80, ...looks[0][1] }),
];

/** The engine's status once it has drawn everything and drew nothing for 500 ms. */
async function rested(page) {
  let last;
  for (let i = 0; i < 100; i++) {
    const now = await page.evaluate(() => window.fagentEngine.status());
    const key = now?.lastRender && `${now.backend}:${now.renders.length}:${now.renders.at(-1)?.[0]}`;
    if (key && now.lastRender.frames > 0 && now.idle && key === last) return now;
    last = key;
    await page.waitForTimeout(500);
  }
  throw new Error("the board never rests");
}

/** Of the pixels, per mille, that are more than 8 of 255 apart, and the largest difference. */
function apart(a, b) {
  const [x, y] = [decodePNG(a), decodePNG(b)];
  assert.deepEqual([x.width, x.height], [y.width, y.height]);
  let over = 0;
  let most = 0;
  for (let i = 0; i < x.data.length; i += 4) {
    const far = Math.max(...[0, 1, 2].map((c) => Math.abs(x.data[i + c] - y.data[i + c])));
    most = Math.max(most, far);
    if (far > 8) over++;
  }
  return { share: (over * 1000) / (x.width * x.height), most };
}

const results = {};
const browser = await launch();
try {
  await withFixture(
    async ({ base }) => {
      let first;
      for (const [renderer, backend] of [["vello", "webgpu"], ["webgl2", "webgl2"], ["cpu", "cpu"]]) {
        const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (error) => errors.push(error.message));
        await page.goto(`${base}/?project=fixture&page=page&renderer=${renderer}&engineDebug=1`);
        await page.waitForFunction(() => window.fagentEngine);
        await page.addStyleTag({ content: ".canvas-overlay-bottom { visibility: hidden !important; }" });
        assert.equal((await rested(page)).backend, backend);
        const shot = await page.locator(".canvas-host").screenshot();
        if (process.env.KEEP) await writeFile(join(process.env.KEEP, `engine-shapes-${renderer}.png`), shot);
        first ??= shot;
        results[renderer] = apart(first, shot);
        // Dashes that are missing are less than one pixel in a thousand.
        const { share, most } = results[renderer];
        assert.ok(share <= 1 && most <= 8, `${renderer}: ${JSON.stringify(results[renderer])}`);
        assert.deepEqual(errors, []);
        await context.close();
      }
    },
    { nodes },
  );
} finally {
  await browser.close();
}
console.log(JSON.stringify(results));
