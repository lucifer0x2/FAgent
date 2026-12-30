// Blurs, glass, made textures, blend modes, masks and adjusted images in the engine (Task 65), in the pinned Chromium. Pictures are
// made a few milliseconds per draw, look alike on WebGPU, WebGL2 and vello_cpu, stay when the board moves, and are
// made anew after a lost WebGPU device; a board that has them all draws nothing more. `KEEP=<folder>` writes the
// boards there.
import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { decodePNG } from "../../spikes/native-paint-parity/png.mjs";
import { scenery } from "./adjust-smoke.mjs";
import { launch, withFixture } from "./engine-support.mjs";

const node = (id, kind, parentId, sortKey, props) => ({ id, kind, parentId, sortKey, props });

/**
 * A phone screen with cards, text, an icon, things that blend with them, paints and effects that are
 * textures, and glass over it all; without `blurs` all is sharp and even.
 */
function screen(blurs) {
  const blur = (type, radius) => (blurs ? { effects: [{ type, radius }] } : {});
  const sky = { type: "linear", angle: 160, stops: [[0, "#fff1c4"], [1, "#3d6bd9"]] };
  const nodes = [
    node("page", "page", null, 0, { name: "Website" }),
    node("frame", "frame", "page", 0, { name: "Screen", width: 390, height: 600, radius: 32, fill: sky }),
  ];
  for (let i = 0; i < 6; i++) {
    const card = { x: 16, y: 14 + i * 98, width: 358, height: 84, radius: 16, fill: "#ffffff" };
    if (i === 2) Object.assign(card, blur("blur", 3));
    nodes.push(
      node(`card${i}`, "frame", "frame", i, card),
      node(`dot${i}`, "rectangle", `card${i}`, 0, { x: 14, y: 14, width: 56, height: 56, fill: "#ff2d55" }),
      node(`text${i}`, "text", `card${i}`, 1, {
        text: "Lanes open at noon", fontId: "font_bundled", fontSize: 18, lineHeight: 24,
        x: 88, y: 16, width: 240, height: "hug", fill: "#13182a",
      }),
    );
  }
  const icon = { x: 290, y: 330, width: 60, height: 60, path: "M4 4l16 16M20 4L4 20" };
  return [
    ...nodes,
    // Enough of them that one draw has no time for all.
    ...Array.from({ length: 24 }, (_, i) =>
      node(`chip${i}`, "frame", "frame", 10 + i, {
        x: 10 + (i % 6) * 63, y: 110 + Math.floor(i / 6) * 100, width: 55, height: 40, radius: 10,
        fill: "#ffffff30", ...blur("backdrop-blur", 4),
      }),
    ),
    node("icon", "vector", "frame", 40, {
      ...icon, stroke: { color: "#13182a", width: 3 }, ...blur("blur", 2),
    }),
    // Over cards and sky: in two frames that clip, with fills, and with a shadow of its own mode.
    node("outer", "frame", "frame", 41, { x: 30, y: 60, width: 150, height: 120, radius: 40 }),
    node("inner", "frame", "outer", 0, { x: 10, y: 10, width: 160, height: 70, radius: 24 }),
    node("stripe", "rectangle", "inner", 0, {
      x: 0, y: 20, width: 160, height: 50, fill: "#ffcc00", blendMode: "multiply",
    }),
    node("sheen", "rectangle", "frame", 42, {
      x: 200, y: 200, width: 130, height: 90, radius: 20,
      fill: ["#ff2d5580", { ...sky, opacity: 0.8, blendMode: "difference" }],
      shadow: [{ x: 8, y: 10, blur: 12, color: "#608070a0", blendMode: "color-burn", showBehind: true }],
    }),
    node("tint", "rectangle", "frame", 43, {
      x: 60, y: 480, width: 200, height: 70, fill: "#34c759", opacity: 0.7, blendMode: "luminosity",
    }),
    ...(blurs ? [...textures(sky), ...panes()] : []),
    // A list that fades at both ends, a photo behind text, and one behind a frame that is a picture for
    // its luminance; the photos in three looks, two of them of one asset at once.
    node("fading", "frame", "frame", 44, {
      x: 210, y: 20, width: 90, height: 150, radius: 14, fill: "#ffffff",
      mask: { type: "linear", angle: 180, stops: [[0, "#0000"], [0.3, "#000"], [0.7, "#000"], [1, "#0000"]] },
    }),
    ...Array.from({ length: 5 }, (_, i) =>
      node(`row${i}`, "rectangle", "fading", i, { x: 10, y: 6 + 30 * i, width: 90, height: 22, radius: 6, fill: "#5856d6" })),
    node("shape", "frame", "frame", 45, { x: 30, y: 200, width: 150, height: 80 }),
    node("letters", "text", "shape", 0, {
      text: "MASK", fontId: "font_bundled", fontSize: 54, lineHeight: 70, x: 0, y: 0, width: 150, height: 70, fill: "#ffc864", isMask: true,
    }),
    node("behind", "image", "shape", 1, { x: 0, y: 0, width: 150, height: 80, assetId: "photo", fit: "cover", adjust: { saturation: 1, exposure: 0.25 } }),
    node("bright", "frame", "frame", 46, { x: 200, y: 320, width: 150, height: 90 }),
    node("light", "frame", "bright", 0, { x: 0, y: 0, width: 150, height: 90, radius: 30, fill: "#808080", isMask: "luminance" }),
    node("spot", "rectangle", "light", 0, { x: 20, y: 10, width: 60, height: 60, radius: 30, fill: "#ffffff" }),
    node("gray", "image", "bright", 1, { x: 0, y: 0, width: 150, height: 90, assetId: "photo", fit: "cover", adjust: { saturation: -1 } }),
    node("tiles", "rectangle", "frame", 47, {
      x: 30, y: 420, width: 90, height: 60, radius: 12, fill: { type: "image", assetId: "photo", fit: "tile", scale: 0.2 },
    }),
    // Shapes in layers of their own, one of them with a shadow, a line that tapers, and a curved text.
    node("cut", "vector", "frame", 48, {
      x: 135, y: 420, width: 60, height: 60, fill: { ...sky, opacity: 0.8 }, shadow: [{ y: 3, blur: 6, color: "#0008" }],
      path: [{ d: "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z" }, { d: "M10 9h13v14h-13z", op: "exclude" }, { d: "M0 11h24v3h-24z", op: "subtract" }],
    }),
    node("met", "vector", "frame", 48, {
      x: 200, y: 420, width: 60, height: 60, fill: "#ff2d55b0",
      path: [{ d: "M12 1L18.5 21L1.5 8.5h21L5.5 21z" }, { d: "M12 4a8 8 0 1 0 0 16 8 8 0 1 0 0-16z", op: "intersect" }],
    }),
    node("sweep", "vector", "frame", 48, {
      x: 265, y: 420, width: 60, height: 60, path: "M2 14C6 2 10 2 12 12S18 22 22 10", stroke: { color: "#13182a", width: 4, taper: [1, 0] },
    }),
    node("arc", "text", "frame", 49, {
      x: 230, y: 425, width: 150, height: 80, text: "Lanes open at noon", fontId: "font_bundled", fontSize: 15, lineHeight: 20, fill: "#13182a",
      textAlign: "center", textPath: { path: "M5 75A70 70 0 0 1 145 75" }, stroke: { color: "#ffffff", width: 1 },
    }),
    node("bar", "frame", "frame", 50, {
      x: 0, y: 510, width: 390, height: 90, fill: "#ffffff80", ...blur("backdrop-blur", 20),
    }),
  ];
}

/** Noise, a pattern whose tile has a blur of its own, a mesh, and a texture, a halftone and a dither. */
function textures(photo) {
  const at = (i, look) => ({ x: 200 + (i % 3) * 60, y: 20 + Math.floor(i / 3) * 60, width: 52, height: 52, ...look });
  const effect = (type, more) => ({ fill: photo, effects: [{ type, size: 4, ...more }] });
  const looks = [
    { fill: ["#ffcc00", { type: "noise", opacity: 0.5 }] },
    { fill: { type: "pattern", nodeId: "tile", gap: 3, offset: "row" } },
    { fill: { type: "mesh", points: [[0, 0, "#f97316"], [1, 0, "#ec4899"], [0.5, 1, "#22d3ee"]] } },
    { fill: "#334155", effects: [{ type: "texture", size: 3, radius: 6 }] },
    effect("halftone"),
    effect("dither", { colors: ["#13182a", "#ffffff"] }),
  ];
  return [
    node("tile", "rectangle", "frame", 44, { x: 500, y: 0, width: 16, height: 16, fill: "#5856d6", radius: 6, opacity: 0, effects: [{ type: "blur", radius: 1 }] }),
    ...looks.map((look, i) => node(`made${i}`, "rectangle", "frame", 45, at(i, look))),
  ];
}

/** Glass, plain and with all its looks, over cards and at the edge, and blurs that grow. */
function panes() {
  const looks = [
    [{ x: 100, y: 96, width: 180, height: 44, radius: 22 }, { type: "glass" }],
    [
      { x: 250, y: 250, width: 160, height: 60, radius: 20, cornerSmoothing: 0.6, fill: "#ffffff22" },
      { type: "glass", radius: 0, depth: 30, refraction: 1, dispersion: 1, splay: 1, lightAngle: 60 },
    ],
    [{ x: 0, y: 0, width: 390, height: 60 }, { type: "backdrop-blur", radius: [16, 0] }],
    [{ x: 20, y: 290, width: 90, height: 60, fill: "#34c759", radius: 12 }, { type: "blur", radius: [0, 8], angle: 90 }],
  ];
  return looks.map(([look, effect], i) =>
    node(`pane${i}`, "rectangle", "frame", 51 + i, { ...look, effects: [effect] }));
}

const status = (page) => page.evaluate(() => window.fagentEngine.status());
const NO_CHROME = ".canvas-overlay-bottom { visibility: hidden !important; }";

/** The engine's status once it has drawn everything and drew nothing for 500 ms. */
async function rested(page) {
  let last;
  for (let i = 0; i < 100; i++) {
    const now = await status(page);
    const key = now?.lastRender && `${now.backend}:${now.renders.length}:${now.renders.at(-1)?.[0]}`;
    if (key && now.lastRender.frames > 0 && now.idle && key === last) {
      assert.equal(now.lastRender.unfinished, false, "it rests before it is done");
      return now;
    }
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

async function open(browser, base, renderer) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(`${base}/?project=fixture&page=page&renderer=${renderer}&engineDebug=1`);
  await page.waitForFunction(() => window.fagentEngine);
  await page.addStyleTag({ content: NO_CHROME });
  const shot = () => page.locator(".canvas-host").screenshot();
  return { page, errors, shot, close: () => context.close() };
}

const results = {};
const shots = {};
const browser = await launch();
try {
  await withFixture(
    async ({ base }) => {
      for (const [renderer, backend] of [["vello", "webgpu"], ["webgl2", "webgl2"], ["cpu", "cpu"]]) {
        const view = await open(browser, base, renderer);
        const { page, shot } = view;
        const first = await rested(page);
        assert.equal(first.backend, backend);
        shots[renderer] = await shot();
        // Moved and back: the pictures are there already, and the board is the same.
        const box = await page.locator(".canvas-host").boundingBox();
        const [x, y] = [box.x + 160, box.y + 260];
        for (const way of [1, -1]) {
          await page.mouse.move(x, y);
          await page.mouse.down();
          await page.mouse.move(x + 120 * way, y + 90 * way, { steps: 6 });
          await page.mouse.up();
        }
        const moved = await rested(page);
        assert.ok(moved.renders.length > first.renders.length, "it was drawn while it moved");
        const back = apart(shots[renderer], await shot());
        assert.ok(back.most <= 3, `${renderer}: ${JSON.stringify(back)} after a pan and back`);
        if (renderer === "vello") {
          await page.evaluate(() => window.fagentEngine.loseDevice());
          for (let i = 0; i < 100; i++) {
            const { notes } = await page.evaluate(() => window.fagentEngine.state());
            if (notes.some((note) => note.includes("rebuilt once"))) break;
            await page.waitForTimeout(50);
          }
          assert.equal((await rested(page)).backend, "webgpu");
          const rebuilt = apart(shots[renderer], await shot());
          assert.ok(rebuilt.most <= 3, `a new device: ${JSON.stringify(rebuilt)}`);
        }
        results[renderer] = apart(shots.vello, shots[renderer]);
        const { share, most } = results[renderer];
        assert.ok(share <= 1 && most <= 8, `${renderer}: ${JSON.stringify(results[renderer])}`);
        assert.deepEqual(view.errors, []);
        await view.close();
      }
    },
    { nodes: screen(true), image: scenery() },
  );
  await withFixture(
    async ({ base }) => {
      const view = await open(browser, base, "vello");
      await rested(view.page);
      results.withoutBlurs = apart(shots.vello, await view.shot());
      assert.ok(results.withoutBlurs.share > 40, "the blurs show");
      await view.close();
    },
    { nodes: screen(false), image: scenery() },
  );
} finally {
  await browser.close();
}
if (process.env.KEEP)
  for (const [name, shot] of Object.entries(shots)) await writeFile(join(process.env.KEEP, `engine-${name}.png`), shot);
console.log(JSON.stringify(results));
