// Turned, mirrored and repeated nodes (Task 65, P8) in the real viewer, in the pinned Chromium: a click finds the node
// whose pixel is under the pointer, wherever a turn has put it, the outline goes along its sides, and the inspector
// says where it is seen. WebGPU and vello_cpu draw the same. `KEEP=<folder>` writes the boards there.
import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { decodePNG } from "../../spikes/native-paint-parity/png.mjs";
import { launch, withFixture } from "./engine-support.mjs";

const node = (id, kind, parentId, sortKey, props) => ({ id, kind, parentId, sortKey, props });
const free = { layout: { mode: "free" }, clip: false };

/** Every node has a color of its own. */
const COLORS = {
  frame: "#ffffff",
  card: "#ff8800",
  dot: "#00aa55",
  mirrored: "#aa00cc",
  corner: "#663300",
  diamond: "#0099aa",
  dial: "#cc0044",
  under: "#99cc00",
};
const nodes = [
  node("page", "page", null, 0, { name: "Website" }),
  node("frame", "frame", "page", 0, { name: "Screen", width: 600, height: 400, fill: COLORS.frame, ...free }),
  // Turned in turned: the dot at the left of the card is seen above, and turned once more.
  node("card", "frame", "frame", 0, { x: 40, y: 80, width: 160, height: 60, fill: COLORS.card, rotate: 90, ...free }),
  node("dot", "rectangle", "card", 0, { x: 10, y: 10, width: 40, height: 40, fill: COLORS.dot, rotate: 45 }),
  node("mirrored", "frame", "frame", 1, { x: 220, y: 40, width: 120, height: 60, fill: COLORS.mirrored, flip: "x", ...free }),
  node("corner", "rectangle", "mirrored", 0, { x: 0, y: 0, width: 30, height: 30, fill: COLORS.corner }),
  node("diamond", "rectangle", "frame", 2, { x: 420, y: 60, width: 100, height: 100, fill: COLORS.diamond, rotate: 45 }),
  // Copies are not hit: what is under them is.
  node("under", "rectangle", "frame", 3, { x: 220, y: 240, width: 320, height: 60, fill: COLORS.under }),
  node("dial", "frame", "frame", 4, {
    x: 230, y: 250, width: 40, height: 40, fill: COLORS.dial, repeat: { type: "linear", count: 4, offset: [80, 0] }, ...free,
  }),
];
/** The outline's (`web/src/engine/overlay.ts`). */
const SELECTION = "#1672e8";

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));

/** The pixels of a color, as `[x, y]`. */
function pixels({ data, width, height }, hex, near = 3) {
  const color = rgb(hex);
  const found = [];
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++)
      if (color.every((v, c) => Math.abs(data[(y * width + x) * 4 + c] - v) <= near)) found.push([x, y]);
  return found;
}

/** `[left, top, right, bottom]` around pixels. */
const around = (found) => [
  Math.min(...found.map(([x]) => x)),
  Math.min(...found.map(([, y]) => y)),
  Math.max(...found.map(([x]) => x)),
  Math.max(...found.map(([, y]) => y)),
];

const selected = (page) => new URL(page.url()).searchParams.get("node") ?? "";

async function rested(page) {
  let last;
  for (let i = 0; i < 200; i++) {
    const now = await page.evaluate(() => window.fagentEngine?.status());
    const key = now?.lastRender && `${now.renders.length}:${now.renders.at(-1)?.[0]}`;
    if (key && now.lastRender.frames > 0 && now.idle && key === last) return now;
    last = key;
    await page.waitForTimeout(100);
  }
  throw new Error("the board never rests");
}

const shots = {};
const browser = await launch();
try {
  await withFixture(
    async ({ base }) => {
      for (const [renderer, backend] of [["vello", "webgpu"], ["cpu", "cpu"]]) {
        const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (error) => errors.push(error.message));
        await page.goto(`${base}/?project=fixture&page=page&renderer=${renderer}&engineDebug=1`);
        assert.equal((await rested(page)).backend, backend);
        await page.addStyleTag({ content: ".canvas-overlay-bottom { visibility: hidden !important; }" });
        const host = page.locator(".canvas-host");
        const box = await host.boundingBox();
        const shot = async () => decodePNG(await host.screenshot());
        const board = await shot();
        shots[renderer] = await host.screenshot();
        const click = async ([x, y], expected) => {
          await page.mouse.click(box.x + x + 0.5, box.y + y + 0.5);
          for (let i = 0; i < 80 && selected(page) !== expected; i++) await page.waitForTimeout(25);
          return selected(page);
        };

        // A click on any pixel of a node finds it, also near its edges.
        for (const [id, color] of Object.entries(COLORS)) {
          let found = pixels(board, color);
          assert.ok(found.length > 300, `${id} shows: ${found.length} pixels`);
          if (id === "dial") {
            // The first of the four is the node; the others show, and what is under them is hit.
            const [left, , right] = around(found);
            const own = left + (right - left) / 7;
            const copies = found.filter(([x]) => x > own + 4);
            assert.ok(copies.length > 2 * found.length / 4, "its copies show");
            assert.equal(await click(copies.at(-1), "under"), "under");
            assert.equal(await click(copies[0], "under"), "under");
            found = found.filter(([x]) => x < own - 2);
          }
          for (const part of [0, 0.13, 0.5, 0.86, 1]) {
            const at = found[Math.round(part * (found.length - 1))];
            assert.equal(await click(at, id), id, `${renderer}: ${id} at ${at}`);
          }
        }

        // The outline of the diamond is a diamond: it ends at the middle of each side of the box around it.
        const [left, top, right, bottom] = around(pixels(board, COLORS.diamond));
        await click([Math.round((left + right) / 2), Math.round((top + bottom) / 2)], "diamond");
        await page.waitForTimeout(200);
        const line = pixels(await shot(), SELECTION, 40);
        const outline = around(line);
        [left, top, right, bottom].forEach((side, k) =>
          assert.ok(Math.abs(side - outline[k]) <= 4, `${renderer}: ${outline} around ${[left, top, right, bottom]}`));
        const quarter = (right - left) / 4;
        const inCorner = line.filter(([x, y]) => Math.min(x - left, right - x) + Math.min(y - top, bottom - y) < quarter);
        assert.equal(inCorner.length, 0, "no line runs around its box");
        assert.match(await page.locator(".inspector").innerText(), /Turned: seen at x 399\.29 to 540\.71, y 39\.29 to 180\.71/);
        assert.match(await page.locator(".bounds-grid").innerText(), /x\s+420/);

        assert.deepEqual(errors, []);
        await context.close();
      }
    },
    { nodes },
  );
} finally {
  await browser.close();
}
const [gpu, cpu] = [shots.vello, shots.cpu].map((shot) => decodePNG(shot));
let over = 0;
for (let i = 0; i < gpu.data.length; i += 4)
  if ([0, 1, 2].some((c) => Math.abs(gpu.data[i + c] - cpu.data[i + c]) > 8)) over++;
assert.ok(over * 1000 <= gpu.width * gpu.height, `${over} pixels differ`);
if (process.env.KEEP)
  for (const [name, shot] of Object.entries(shots)) await writeFile(join(process.env.KEEP, `turns-${name}-board.png`), shot);
console.log("ok - turned nodes are hit, outlined and inspected where they are seen");
