// Vectors from one layout in all three pictures (Task 61): the HTML preview, the server's PNG and
// its SVG, at rest and in states. Rust lays the frame out and writes scenes and files; the preview
// gets the scenes from the fixture API, with the note of a Chromium server about its own PNG.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { createServer } from "vite";
import { decodePNG } from "../../spikes/native-paint-parity/png.mjs";
import { INK_LIMIT, OFF_LIMIT, averaged, compare } from "../../spikes/vector-parity/pictures.mjs";
import { ICONS, PROJECT, startApi } from "./vector-fixture.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
process.env.PLAYWRIGHT_BROWSERS_PATH ??= join(root, ".runtime/browsers");
const step = (name) => console.log(`ok - ${name}`);
/** Of the preview's own picture, for exact coverage; a page cannot be as large as with 16. */
const SAMPLES = 8;
const FRAME = "toolbar";
const [WIDTH, HEIGHT] = [464, 168];

const INK = "#17324d";
const D = Object.fromEntries(ICONS.map((icon) => [icon.name, icon.d]));
const gradient = { type: "linear", angle: 90, stops: [[0, "#ff8800"], [1, "#0044ff"]] };
const node = (id, parentId, kind, props) => ({ id, parentId, kind, props });
const vector = (id, parentId, props) => node(id, parentId, "vector", props);
const row = (id, height, align) =>
  node(id, FRAME, "group", { width: "fill", height, layout: { mode: "row", gap: 8, align } });
const NODES = [
  node(FRAME, null, "frame", {
    width: WIDTH, height: HEIGHT, fill: "#ffffff",
    layout: { mode: "column", padding: [16, 8], gap: 16 },
  }),
  row("icons", 24, "center"),
  ...ICONS.map(({ name, viewBox, strokeWidth, fillRule, d, parts }) =>
    vector(name, "icons", {
      width: 24, height: 24, viewBox, path: parts ?? d, ...(fillRule && { fillRule }),
      ...(strokeWidth ? { stroke: { color: INK, width: strokeWidth } } : { fill: INK }),
    })),
  // Sizes that the layout finds, and one rule of the paint each.
  row("sizes", 40, "stretch"),
  vector("natural", "sizes", { path: D["lucide-house"], stroke: { color: INK } }),
  vector("ratio", "sizes", { viewBox: [120, 24], height: 20, fill: INK, path: "M0 0h120v24H0zM6 6v12h108V6z" }),
  vector("wide", "sizes", { width: 80, height: 40, fill: gradient, path: "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20" }),
  vector("default", "sizes", { width: 40, height: 40, path: D["material-home"] }),
  vector("faded", "sizes", {
    width: 40, height: 40, opacity: 0.5, fill: "#ff0000",
    stroke: { color: "#0000ff", width: 6 }, path: "M5 5h14v14H5z",
  }),
  vector("dashed", "sizes", {
    width: 40, height: 40, stroke: { color: INK, width: 2, cap: "butt", dash: [3, 2] }, path: "M4 4h16v16H4z",
  }),
  row("states", 32, "center"),
  vector("recolored", "states", {
    width: 32, path: D["lucide-search"], stroke: { color: INK, width: 2.5 },
    states: { hover: { stroke: { color: "#dc2626" } }, pressed: { stroke: { color: "#ff00ff", width: 1.5 }, opacity: 0.5 } },
  }),
  vector("filled", "states", {
    width: 32, path: D["material-home"], fill: INK,
    states: { hover: { fill: gradient }, pressed: { fill: "#0f766e" } },
  }),
  vector("first", "states", {
    width: 32, path: "M4 4h16v16H4z", states: { hover: { stroke: { color: "#7c3aed" } } },
  }),
];

const folder = await mkdtemp(join(tmpdir(), "vector-scenes-"));
let api, vite, browser;
try {
  const input = {
    schemaVersion: 1, projectId: "p", revision: 1, frameId: FRAME, theme: "default",
    viewport: { width: WIDTH, height: HEIGHT }, nodes: NODES, fonts: [], assets: [],
  };
  await writeFile(join(folder, `${FRAME}.input.json`), JSON.stringify(input));
  await promisify(execFile)(
    "cargo",
    ["test", "-q", "-p", "fagent-server", "--lib", "writes_the_scenes_of_the_preview_run", "--", "--ignored"],
    { cwd: root, env: { ...process.env, VECTOR_SCENES: folder }, maxBuffer: 8 << 20 },
  );
  const read = (name) => readFile(join(folder, `${FRAME}.${name}`));
  const scenes = {};
  for (const state of ["default", "hover", "focus", "pressed"]) scenes[state] = JSON.parse(await read(`${state}.json`));
  const vectors = scenes.default.nodes.filter((entry) => entry.kind === "vector");
  assert.equal(vectors.length, NODES.filter((entry) => entry.kind === "vector").length);
  const note = `VECTOR_NOT_DRAWN node=${ICONS[0].name} ${vectors.length} vector nodes are missing from this PNG`;
  assert.ok(scenes.default.diagnostics.some((text) => text.startsWith(note)), scenes.default.diagnostics.join());

  const nodes = NODES.map((entry, sortKey) => ({ ...entry, sortKey, parentId: entry.parentId ?? "page" }));
  api = await startApi({ [FRAME]: { nodes, scenes } });
  process.env.FAGENT_API_URL = api.baseURL;
  vite = await createServer({
    root: fileURLToPath(new URL("../", import.meta.url)),
    server: { host: "127.0.0.1", port: 0 },
    logLevel: "error",
  });
  await vite.listen();
  const { chromium } = await import("playwright");
  browser = await chromium.launch({ headless: true, args: ["--force-color-profile=srgb"] });

  /** The preview at `scale`, and the pictures of its nodes. */
  const open = async (scale) => {
    const page = await browser.newPage({ viewport: { width: 640, height: 480 }, deviceScaleFactor: scale });
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.route(/\/(engine|scene)-wasm\//, (route) => route.abort());
    await page.goto(`${vite.resolvedUrls.local[0]}preview?project=${PROJECT}&frame=${FRAME}`);
    await page.waitForSelector(".oc-vector");
    assert.equal(await page.locator(".pv-host").getAttribute("data-scale"), "1");
    const { y } = await page.locator(".oc-scene").boundingBox();
    if (y % 1) await page.setViewportSize({ width: 640, height: 481 });
    const origin = await page.locator(".oc-scene").boundingBox();
    assert.ok(origin.x % 1 === 0 && origin.y % 1 === 0, JSON.stringify(origin));
    // The vectors of a row that do not end on whole pixels are compared with what is around them.
    const area = ({ bounds: b }) => {
      const [x, y] = [Math.floor(b.x), Math.floor(b.y)];
      return [x, y, Math.ceil(b.x + b.width) - x, Math.ceil(b.y + b.height) - y];
    };
    const shoot = async ([x, y, width, height]) =>
      decodePNG(await page.screenshot({ clip: { x: origin.x + x, y: origin.y + y, width, height } }));
    const center = ({ bounds: b }) => [origin.x + b.x + b.width / 2, origin.y + b.y + b.height / 2];
    return { page, errors, origin, area, shoot, center };
  };
  // At the same place of a page: how Chromium rounds an edge depends on where the path lies.
  const plain = async (scale, file, { x, y }) => {
    const page = await browser.newPage({ viewport: { width: 640, height: 481 }, deviceScaleFactor: scale });
    await page.setContent(`<style>body{margin:0;background:#fff}svg{position:absolute;left:${x}px;top:${y}px}</style>${file}`);
    const shot = decodePNG(await page.screenshot({ clip: { x, y, width: WIDTH, height: HEIGHT } }));
    await page.close();
    return shot;
  };
  const percent = ({ off, ink }) => `${(100 * off).toFixed(1)} % off, ink ${(100 * ink).toFixed(1)} %`;

  /** Vectors `list` of the preview, each prepared by `reach`, against the files of `state`. */
  const check = async (state, list, reach = async () => {}) => {
    for (const scale of [1, 2]) {
      const [fine, normal] = [await open(scale * SAMPLES), await open(scale)];
      const png = decodePNG(await read(`${state}@${scale}.png`));
      const svg = await plain(scale, (await read(`${state}.svg`)).toString(), normal.origin);
      const worst = { png: { off: 0, ink: 0 }, svg: { off: 0, ink: 0 } };
      for (const entry of list) {
        const at = normal.area(entry);
        const pictures = [];
        for (const view of [fine, normal]) {
          await reach(view, entry);
          pictures.push(await view.shoot(at));
        }
        const exact = averaged(pictures[0], SAMPLES);
        const own = { png: compare(png, exact, at, scale), svg: compare(svg, pictures[1], at, scale) };
        if (process.env.VERBOSE) console.log(state, scale, entry.id, percent(own.png), percent(own.svg));
        for (const [name, limit] of [["png", OFF_LIMIT], ["svg", 0.01]]) {
          const { off, ink } = own[name];
          assert.ok(off <= limit && Math.abs(ink) <= INK_LIMIT, `${state} ${entry.id} at ${scale}x, ${name}: ${percent(own[name])}`);
          worst[name] = { off: Math.max(worst[name].off, off), ink: Math.max(worst[name].ink, Math.abs(ink)) };
        }
      }
      assert.deepEqual([...fine.errors, ...normal.errors], []);
      await Promise.all([fine.page.close(), normal.page.close()]);
      step(`${state} at ${scale}x: ${list.length} vectors of the preview are the PNG's (${percent(worst.png)}) and the SVG's (${percent(worst.svg)})`);
    }
  };

  const { page } = await open(1);
  assert.equal(await page.locator(".pv-notes").count(), 0);
  await page.close();
  step("the note of a Chromium server about its PNG is dropped");

  await check("default", vectors);
  const authored = Object.fromEntries(NODES.map((entry) => [entry.id, entry.props.states ?? {}]));
  const having = (state) => vectors.filter((entry) => authored[entry.id][state]);
  assert.deepEqual([having("hover").length, having("pressed").length], [3, 2]);
  await check("hover", having("hover"), ({ page, center }, entry) => page.mouse.move(...center(entry)));
  await check("pressed", having("pressed"), async ({ page, center }, entry) => {
    await page.mouse.up();
    await page.mouse.move(...center(entry));
    await page.mouse.down();
  });
} finally {
  await browser?.close();
  await vite?.close();
  await api?.close();
  await rm(folder, { recursive: true });
}
