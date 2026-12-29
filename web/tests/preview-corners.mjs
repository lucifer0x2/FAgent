// How far the preview's smoothed corners are from the painters' curve in the pinned Chromium: the
// fill, both edges of strokes, and shadows with a spread, measured on pictures at 8 px per px.
import assert from "node:assert/strict";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { decodePNG } from "../../spikes/native-paint-parity/png.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
process.env.PLAYWRIGHT_BROWSERS_PATH ??= join(root, ".runtime/browsers");
const { chromium } = await import("playwright");

const FINE = 8, RADIUS = 24, SIDE = 120, AT = 20;

/** Points of one corner of the painters (`crates/vector/src/corners.rs`), corner at the origin. */
function corner(smoothing) {
  const a = (Math.PI / 4) * smoothing, end = 1 - Math.tan(a / 2), step = (1 + smoothing - end) / 3;
  const x = [1 + smoothing, end + step, end, 1 - Math.sin(a)], half = [[SIDE / 2 / RADIUS, 0]];
  for (let i = 0; i <= 300; i++) {
    const t = i / 300, u = 1 - t;
    const across = u ** 3 * x[0] + 3 * u * u * t * x[1] + 3 * u * t * t * x[2] + t ** 3 * x[3];
    half.push([across, t ** 3 * (1 - Math.cos(a))]);
  }
  for (let i = 1; i <= 200; i++) {
    const at = a + ((Math.PI / 4 - a) * i) / 200;
    half.push([1 - Math.sin(at), 1 - Math.cos(at)]);
  }
  return [...half, ...half.map(([p, q]) => [q, p]).reverse()].map(([p, q]) => [p * RADIUS, q * RADIUS]);
}

function away([x, y], line) {
  let least = Infinity;
  for (let i = 1; i < line.length; i++) {
    const [ax, ay] = line[i - 1], dx = line[i][0] - ax, dy = line[i][1] - ay;
    const t = Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
    least = Math.min(least, Math.hypot(x - ax - t * dx, y - ay - t * dy));
  }
  return least;
}

/** Where black starts and ends from the top of each column, relative to the node's corner. */
function edges(picture) {
  const ink = (x, y) => 1 - picture.data[(y * picture.width + x) * 4] / 255;
  const found = { start: [], end: [] };
  for (let x = 0; x < (AT + SIDE / 2) * FINE; x++) {
    let y = 0, before = 0;
    for (; y < picture.height && ink(x, y) < 0.999; y++) before += ink(x, y);
    if (y === picture.height) continue;
    const start = y - before;
    let covered = 0;
    for (; y < picture.height && ink(x, y) > 0.001; y++) covered += ink(x, y);
    const point = (at) => [(x + 0.5) / FINE - AT, at / FINE - AT];
    found.start.push(point(start));
    found.end.push(point(start + before + covered));
  }
  return found;
}

const BLACK = "#000000";
const stroke = (width, align) => ({ color: [BLACK, BLACK, BLACK, BLACK], width: [width, width, width, width], align });
const shadow = (spread, inset) => [{ x: 0, y: 0, blur: 0, spread, color: BLACK, inset }];
/**
 * A look, the edge to measure, how far that is from the node's own outline, and by how much it may be
 * off at a smoothing of 0, 0.6 and 1, px. What the declarations fit is close. The other edges are
 * made by the browser from those, with one exponent for both.
 */
const CASES = [
  ["fill", { fill: BLACK }, "start", 0, [0.05, 0.17, 0.09]],
  ["outer edge of an outside stroke of 6", { stroke: stroke(6, "outside") }, "start", 6, [0.05, 0.19, 0.05]],
  ["inner edge of an outside stroke of 6", { stroke: stroke(6, "outside") }, "end", 0, [0.05, 0.4, 1.2]],
  ["inner edge of an inside stroke of 6", { stroke: stroke(6, "inside") }, "end", 6, [0.05, 0.4, 1.3]],
  ["shadow with a spread of 8", { fill: "#ffffff", shadow: shadow(8, false) }, "start", 8, [0.05, 0.5, 1.8]],
  ["inset shadow with a spread of 8", { shadow: shadow(8, true) }, "end", 8, [0.05, 0.5, 1.8]],
];

const source = `
  import { buildSceneDom } from "./src/preview/sceneDom";
  import { stateStyles } from "./src/preview/stateStyles";
  globalThis.show = (node) => {
    const scene = { nodes: [node], assets: [], fonts: [], provenance: { viewport: { width: 160, height: 160 } } };
    const { strokeCounts, insetIds } = stateStyles(scene, {}, () => undefined);
    const resources = { images: new Map(), fonts: new Map() };
    document.body.replaceChildren(buildSceneDom(scene, resources, strokeCounts, insetIds, () => undefined).root);
  };`;
const { outputFiles } = await build({
  stdin: { contents: source, resolveDir: join(root, "web"), loader: "ts" },
  bundle: true, write: false, format: "iife", outdir: "out",
});
const text = (kind) => outputFiles.find((file) => file.path.endsWith(kind))?.text ?? "";

const browser = await chromium.launch({ headless: true, args: ["--force-color-profile=srgb"] });
try {
  const page = await browser.newPage({ viewport: { width: 160, height: 160 }, deviceScaleFactor: FINE });
  await page.setContent("<style>body{margin:0;background:#fff}</style>");
  await page.addStyleTag({ path: join(root, "web/src/preview/preview.css") });
  await page.addScriptTag({ content: text(".js") });
  assert.ok(await page.evaluate(() => CSS.supports("corner-shape", "superellipse(2)")));
  for (const [index, cornerSmoothing] of [0, 0.6, 1].entries()) {
    const exact = corner(cornerSmoothing);
    for (const [name, look, edge, distance, most] of CASES) {
      await page.evaluate((node) => globalThis.show(node), {
        id: "a", parentId: null, kind: "rectangle", lines: [], fill: "transparent", opacity: 1,
        bounds: { x: AT, y: AT, width: SIDE, height: SIDE }, radius: RADIUS,
        ...(cornerSmoothing && { cornerSmoothing }), ...look,
      });
      const points = edges(decodePNG(await page.screenshot()))[edge];
      // Up to the diagonal, where a column crosses the edge at half a right angle at most.
      const upper = points.filter(([x, y]) => x >= y - 0.05 && x < SIDE / 2);
      assert.ok(upper.length > 200, `${name}: ${upper.length}`);
      const off = Math.max(...upper.map((point) => Math.abs(away(point, exact) - distance)));
      console.log(`${cornerSmoothing} ${name}: ${off.toFixed(3)} px at most`);
      assert.ok(off < most[index], `${cornerSmoothing} ${name}: ${off} px`);
    }
  }
} finally {
  await browser.close();
}
