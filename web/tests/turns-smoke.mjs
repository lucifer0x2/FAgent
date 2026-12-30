// Turned, mirrored and repeated nodes (Task 65, P8) in all three pictures (`pictures.mjs`): every kind of node and
// look under a turn, turns in turns, what is behind a turned box, masks, patterns and modes, and copies.
import assert from "node:assert/strict";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [8, 120, 90, 12];
const sky = { type: "linear", angle: 120, stops: [[0, "#ffd36b"], [0.45, "#e0567a"], [1, "#1d3f8f"]] };
const fade = { type: "linear", angle: 90, stops: [[0, "#000"], [1, "#0000"]] };
const wide = { x: 0, y: 0, width: WIDTH, height: HEIGHT };
const place = { x: 30, y: 25, width: 60, height: 40 };
const words = (props) => ["text", { fontId: "font_bundled", fontSize: 15, lineHeight: 20, fill: "#13182a", ...props }];
const card = (look, more = []) => ["frame", { ...place, fill: "#ffffff", radius: [12, 2, 2, 12], ...look }, [
  ["rectangle", { x: 5, y: 5, width: 14, height: 14, radius: 4, fill: "#ff2d55" }],
  words({ x: 22, y: 4, width: 38, height: 20, text: "Turn" }), ...more,
]];
const star = "M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z";
const shadow = [{ x: 3, y: 5, blur: 6, color: "#13182a80" }];
const linear = (count, offset) => ({ type: "linear", count, offset });
const radial = (count, more) => ({ type: "radial", count, ...more });

const looks = (assetId) => ({
  card: card({}),
  shadow: card({ shadow }),
  stroke: card({ stroke: { color: "#13182a", width: 4, align: "center" } }),
  text: words({ x: 20, y: 30, width: 80, height: 30, text: "Upright", fontSize: 21, lineHeight: 30 }),
  image: ["image", { ...place, assetId, fit: "cover", radius: 10 }],
  icon: ["vector", { x: 35, y: 20, width: 50, height: 50, viewBox: [24, 24], path: star, fill: sky, stroke: { color: "#13182a", width: 1 }, shadow }],
  paints: ["frame", { ...place, fill: ["#fff", { type: "conic", stops: [[0, "#ffcc00"], [1, "#5856d6"]], opacity: 0.8 }], radius: 14, cornerSmoothing: 0.8 }],
  clip: card({ clip: true }, [["rectangle", { x: 30, y: 20, width: 60, height: 40, fill: "#35c2a0" }]]),
  blur: card({ effects: [{ type: "blur", radius: 2 }] }),
  rough: ["rectangle", { ...place, fill: "#35c2a0", effects: [{ type: "texture", size: 8, radius: 4 }] }],
  dots: ["rectangle", { ...place, fill: sky, effects: [{ type: "halftone", size: 6 }] }],
  faded: card({ opacity: 0.6, mask: fade }),
});
const ways = { "30": { rotate: 30 }, "quarter": { rotate: 90 }, "back-x": { rotate: -65, flip: "x" }, "y": { flip: "y" } };

const cells = (assetId) => ({
  ...Object.fromEntries(Object.entries(looks(assetId)).flatMap(([name, [kind, props, children]]) =>
    Object.entries(ways).map(([way, turn]) => [`${name}-${way}`, [[kind, { ...props, ...turn }, children]]]))),
  "nested-turns": [["frame", { ...place, fill: "#ffffff", rotate: 25, flip: "x" }, [card({ x: 20, y: 10, rotate: -50 })]]],
  "bar-middle": [words({ x: 8, y: 6, width: 110, height: 60, text: "Behind it all\nthere are words", fontSize: 14, lineHeight: 30 }),
    ["frame", { ...place, fill: "#ffffff50", radius: 8, rotate: 35, effects: [{ type: "backdrop-blur", radius: 4 }] }]],
  "bar-in-turned": [["rectangle", { x: 40, y: 0, width: 30, height: 90, fill: "#35c2a0" }],
    ["frame", { ...place, fill: "#ffffff60", rotate: -20 }, [
      ["frame", { x: 10, y: 5, width: 40, height: 30, fill: "#ffffff30", rotate: 60, effects: [{ type: "backdrop-blur", radius: 4 }] }]]]],
  // What is at the edge of glass is not bent in the preview, so there is little behind that here.
  "bar-glass": [["rectangle", { x: 50, y: 0, width: 20, height: 90, fill: "#ffcc00" }],
    ["frame", { ...place, fill: "#ffffff30", radius: 14, rotate: 35, effects: [{ type: "glass", refraction: 0 }] }]],
  "bar-growing": [words({ x: 8, y: 6, width: 110, height: 60, text: "Behind it all\nthere are words", fontSize: 14, lineHeight: 30 }),
    ["frame", { ...place, fill: "#ffffff50", radius: 8, rotate: -35, flip: "x", effects: [{ type: "backdrop-blur", radius: [6, 0], angle: 90 }] }]],
  "bar-soft": [["rectangle", { ...place, fill: "#35c2a0", rotate: 30, effects: [{ type: "blur", radius: [0, 6], angle: 90 }] }]],
  "mode-on": [card({ rotate: 30, blendMode: "multiply", fill: "#80c0ff" })],
  "mode-in": [card({ rotate: 30, fill: "#80c0ff" }, [["rectangle", { x: 25, y: 10, width: 60, height: 40, fill: "#ff80ff", blendMode: "multiply" }]])],
  "mask-turned": [["rectangle", { ...place, fill: "#000", radius: 8, rotate: 40, isMask: true }], ["rectangle", { ...wide, fill: "#35c2a0" }]],
  "mask-bright": [["rectangle", { ...place, fill: [fade, "#ffffff80"], rotate: 40, flip: "x", isMask: "luminance" }], ["rectangle", { ...wide, fill: "#35c2a0" }]],
  // A masked group that is repeated: the pointer finds none of its copies.
  "copies-masked": [["group", { x: 4, y: 4, width: 30, height: 30, repeat: linear(3, [36, 20]) }, [
    ["rectangle", { x: 0, y: 0, width: 30, height: 30, radius: 15, fill: "#000", isMask: true }],
    ["rectangle", { x: 0, y: 0, width: 30, height: 30, fill: "#ffffff" }]]]],
  "mask-copies": [["frame", { x: 10, y: 35, width: 20, height: 20, fill: "#000", radius: 10, isMask: true, repeat: linear(4, [25, 0]) }], ["rectangle", { ...wide, fill: "#35c2a0" }]],
  "masked-turned": [["rectangle", { ...place, fill: "#000", radius: 20, isMask: true }], card({ x: 40, y: 30, rotate: 30 })],
  "copies-row": [card({ x: 4, y: 4, width: 40, height: 24, opacity: 0.8, repeat: linear(4, [22, 17]) })],
  "copies-dial": [["frame", { x: 57, y: 5, width: 6, height: 16, fill: "#ffffff", radius: 3, repeat: radial(12, { center: [0.5, 2.5] }) }]],
  "copies-fan": [["group", { x: 40, y: 20, width: 50, height: 30, rotate: -20, repeat: radial(4, { center: [0, 1], angle: 22.5 }) },
    [["rectangle", { x: 0, y: 0, width: 50, height: 30, fill: "#ffffffa0", stroke: { color: "#13182a", width: 1 } }]]]],
  "copies-nested": [["group", { x: 8, y: 8, width: 20, height: 14, repeat: linear(4, [0, 20]) },
    [["frame", { x: 0, y: 0, width: 14, height: 14, fill: "#ffffff", radius: 7, repeat: linear(5, [22, 0]), shadow }]]]],
  "copies-soft": [["frame", { x: 20, y: 30, width: 24, height: 24, fill: "#13182a", repeat: linear(3, [28, 0]), effects: [{ type: "blur", radius: 3 }] }]],
  "copies-mode": [["group", { x: 20, y: 20, width: 40, height: 40, repeat: linear(3, [18, 6]) },
    [["rectangle", { x: 0, y: 0, width: 40, height: 40, radius: 20, fill: "#80c0ff", blendMode: "multiply" }]]]],
  // A frame that clips and is open to what blends in it, with something turned over its edge.
  "open-clip": [["frame", { x: 10, y: 10, width: 80, height: 60, fill: "#0000", clip: true, radius: 12 }, [
    ["rectangle", { x: 40, y: 20, width: 60, height: 30, fill: "#ffffff", rotate: 50 }],
    ["rectangle", { x: 0, y: 30, width: 70, height: 20, fill: "#80c0ff", rotate: 10, blendMode: "multiply" }]]]],
});

const hovered = {
  "hover-turned": [{ rotate: 20, states: { hover: { fill: "#35c2a0", radius: 16, opacity: 0.8 } } }],
  "hover-copies": [{ width: 30, height: 22, repeat: linear(3, [16, 12]), states: { hover: { fill: "#35c2a0", stroke: { color: "#13182a", width: 2 } } } }],
};

function design(assetId) {
  const nodes = [];
  const next = () => {
    const i = nodes.filter((node) => !node.parent).length;
    return { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP), width: WIDTH, height: HEIGHT };
  };
  const free = { layout: { mode: "free" } };
  const add = (parent, list) =>
    list.forEach(([kind, props, children], i) => {
      const id = `${parent}-${i}`;
      const container = kind === "frame" || kind === "group";
      nodes.push({ id, kind, parent, props: { ...(kind === "frame" && { clip: false }), ...props, ...(container && free) } });
      if (children) add(id, children);
    });
  for (const [id, list] of Object.entries(cells(assetId))) {
    nodes.push({ id, kind: "frame", props: { ...next(), ...free, radius: 8 } });
    add(id, [["rectangle", { ...wide, fill: sky }], ...list]);
  }
  for (const [id, [props]] of Object.entries(hovered)) {
    const at = next();
    const own = { width: 60, height: 40, ...props };
    nodes.push({ id, kind: "frame", props: { ...free, fill: "#ffd36b", x: at.x + 20, y: at.y + 20, ...own } });
  }
  nodes.push({ id: "tile", kind: "frame", props: { ...next(), width: 24, height: 12, fill: "#13182a", rotate: 45, ...free } });
  nodes.push({ id: "tiles", kind: "rectangle", props: { ...next(), fill: ["#ffffff", { type: "pattern", nodeId: "tile", gap: 6 }], rotate: 30 } });
  const moving = next();
  nodes.push({ id: "moving", kind: "rectangle", props: { x: moving.x + 30, y: moving.y + 20, width: 60, height: 40, fill: "#5856d6", rotate: 30, flip: "x",
    animations: [{ name: "turn", on: "click", duration: 100, keyframes: [{ rotate: 45, scale: 0.5 }] }] } });
  const rows = Math.ceil(nodes.filter((node) => !node.parent).length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

/** What the preview is there for besides its looks. */
async function inspect(page, scene) {
  const by = (id) => `[data-oc-id="${id}"]`;
  // Turned text is text: a drag along it selects it.
  const selected = await page.evaluate((selector) => {
    const text = document.querySelector(`${selector} text`);
    getSelection().selectAllChildren(text);
    return getSelection().toString();
  }, by("text-30-1"));
  assert.equal(selected.trim(), "Upright");
  // Copies are not nodes: what is under the pointer there is what is behind them.
  const row = scene.nodes.find((node) => node.id === "copies-row-1").bounds;
  const hit = (x, y) =>
    page.evaluate(([x, y]) => document.elementFromPoint(x, y).closest("[data-oc-id]")?.dataset.ocId, [x, y]);
  assert.equal(await hit(row.x + 3, row.y + 22), "copies-row-1");
  assert.equal(await hit(row.x + 22 * 3 + 3, row.y + 17 * 3 + 22), "copies-row-0");
  assert.equal(await page.locator(by("copies-row-1-1")).count(), 1);
  const seen = scene.nodes.find((node) => node.id === "copies-masked-1-1").bounds;
  assert.equal(await hit(seen.x + 15, seen.y + 15), "copies-masked-1-1");
  assert.equal(await hit(seen.x + 36 + 15, seen.y + 20 + 15), "copies-masked-0");
  // An animation goes on from the resting turn.
  const moving = page.locator(by("moving"));
  const now = () => moving.evaluate((element) => {
    const { rotate, scale } = getComputedStyle(element);
    return [rotate, scale];
  });
  assert.deepEqual(await now(), ["30deg", "-1 1"]);
  // Not `click()`, which would scroll the frame.
  const at = scene.nodes.find((node) => node.id === "moving").bounds;
  await page.mouse.click(at.x + at.width / 2, at.y + at.height / 2);
  await page.waitForTimeout(250);
  assert.deepEqual(await now(), ["75deg", "-0.5 0.5"]);
  await page.mouse.move(0, 0);
  await page.evaluate(() => getSelection().removeAllRanges());
}

await comparePictures({
  name: "turns",
  design,
  inspect,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_STROKE_NOT_EXPORTED", "SVG_SHADOW_NOT_EXPORTED", "SVG_PAINT_APPROXIMATED", "SVG_EFFECT_NOT_EXPORTED"],
  allowed: (picture, id) => {
    // SVG files have no strokes of boxes at all.
    if (picture === "svg" && id.startsWith("stroke-")) return { off: 0.1, mean: 17 };
    // Nor have they shadows of boxes, halftones, backdrops and blurs that grow.
    if (picture === "svg" && /^(shadow|dots)-|^copies-fan/.test(id)) return { off: 0.11, mean: 11 };
    if (picture === "svg" && id === "copies-nested") return { off: 0.29, mean: 14 };
    if (id.startsWith("bar-")) return { off: picture === "svg" ? 0.12 : 0.035, mean: picture === "svg" ? 7 : 4 };
    // Many edges, of glyphs and of circles.
    if (id.startsWith("copies-")) return { off: 0.028, mean: 2.5 };
    return { off: 0.025, mean: 2 };
  },
});
console.log("ok - turned and repeated nodes look alike in the PNG, the SVG file and the preview");
