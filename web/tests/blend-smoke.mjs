// Blend modes, lists of fills and the options of shadows (Task 65, P4) in all three pictures
// (`pictures.mjs`). SVG files leave out the shadows of a box.
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [8, 96, 72, 12];
const MODES = [
  "normal", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light",
  "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity", "plus-lighter",
];
const sky = { type: "linear", angle: 120, stops: [[0, "#ffd36b"], [0.45, "#e0567a"], [1, "#1d3f8f"]] };
const dusk = { type: "linear", angle: 90, stops: [[0, "#35c2a0"], [1, "#f4e9c8"]] };
const solid = (color, blendMode) => ({ type: "solid", color, blendMode });
const ink = { x: 18, y: 12, width: 60, height: 48, radius: 10 };
const wide = { x: 0, y: 0, width: WIDTH, height: HEIGHT };

/** What each cell has over a photo, in a frame that clips and has no fill: `[kind, props, children?]`. */
const cells = (assetId) => ({
  ...Object.fromEntries(MODES.map((mode) => [mode, [["rectangle", { ...ink, fill: dusk, blendMode: mode }]]])),
  clips: [["frame", { x: 10, y: 8, width: 90, height: 50, radius: 16 }, [
    ["rectangle", { x: 0, y: 0, width: 40, height: 60, fill: "#ffffff" }],
    ["frame", { x: 12, y: 6, width: 60, height: 60 }, [
      ["rectangle", { x: -6, y: 4, width: 90, height: 30, fill: "#38c5b0", blendMode: "multiply" }],
    ]],
  ]]],
  group: [["frame", { ...ink, opacity: 0.6 }, [
    ["rectangle", { x: 0, y: 0, width: 40, height: 48, fill: "#ffcc00" }],
    ["rectangle", { x: 20, y: 10, width: 40, height: 30, fill: "#38c5b0", blendMode: "difference" }],
  ]]],
  blurred: [["rectangle", { ...ink, fill: "#ffcc00", blendMode: "screen", effects: [{ type: "blur", radius: 4 }] }]],
  "fills-within": [["rectangle", { ...ink, fill: ["#f4e9c8", { ...sky, blendMode: "multiply" }, solid("#35c2a080", "overlay")] }]],
  "fills-through": [["rectangle", { ...ink, fill: ["#f4e9c840", { ...dusk, blendMode: "multiply" }, "#1d3f8f40", solid("#ffcc00", "hue")] }]],
  "fills-lighter": [["rectangle", { ...ink, fill: ["#1d3f8f", solid("#ff5a36", "plus-lighter")] }]],
  "fills-image": [["rectangle", { ...ink, fill: ["#ffffff", { type: "image", assetId, fit: "fit", opacity: 0.4 }] }]],
  vector: [["vector", { x: 18, y: 12, width: 60, height: 48, viewBox: [60, 48], path: "M5 5h50v38h-50zM20 15h20v18h-20z", fillRule: "evenodd",
    stroke: { color: "#13182a", width: 3 }, fill: ["#f4e9c880", { ...dusk, blendMode: "multiply" }] }]],
  text: [["text", { x: 6, y: 10, width: 84, height: 44, text: "Glow", fontId: "font_bundled", fontSize: 34, lineHeight: 44, fill: "#ffcc00", blendMode: "difference" }]],
  "text-shadow": [["text", { x: 6, y: 10, width: 84, height: 44, text: "Glow", fontId: "font_bundled", fontSize: 34, lineHeight: 44, fill: "#ffffff",
    shadow: [{ x: 4, y: 5, blur: 2, color: "#38c5b0", blendMode: "multiply" }, { x: -3, y: -3, color: "#ffcc00", blendMode: "difference" }] }]],
  "shadow-mode": [["rectangle", { ...ink, fill: "#ffffff80", shadow: [
    { y: 6, blur: 8, color: "#1d3f8f", blendMode: "multiply" }, { x: 8, y: -4, color: "#ffcc00a0", blendMode: "screen" }] }]],
  "shadow-behind-bar": [["rectangle", { ...ink, fill: "#ffffff22", effects: [{ type: "backdrop-blur", radius: 5 }], shadow: [{ x: 6, y: 6, blur: 6, color: "#000000", showBehind: true }] }]],
  "shadow-behind": [["rectangle", { ...ink, fill: "#ffffff60", shadow: [{ x: 6, y: 6, blur: 6, spread: 2, color: "#13182a", showBehind: true }] }]],
  "shadow-inset": [["rectangle", { ...ink, fill: "#ffffff40", shadow: [{ blur: 14, spread: 2, inset: true, color: "#ff5a36", blendMode: "color-burn" }] }]],
});

/** Nodes of their own, without a photo: the states of one are those of what the pointer is over. */
const hovered = {
  "hover-mode": { fill: sky, states: { hover: { blendMode: "difference" } } },
  "hover-fills": { fill: "#f4e9c880", states: { hover: { fill: ["#ffcc0080", { ...sky, blendMode: "multiply" }] } } },
  "hover-one": { fill: ["#ffcc0080", { ...sky, blendMode: "multiply" }], states: { hover: { fill: "#35c2a0" } } },
  "hover-shadow": { fill: "#35c2a080", shadow: [{ y: 5, blur: 6, color: "#13182a" }],
    states: { hover: { shadow: [{ y: 5, blur: 6, color: "#1d3f8f", showBehind: true, blendMode: "multiply" }] } } },
};

function design(assetId) {
  const nodes = [];
  const place = () => {
    const i = nodes.filter((node) => !node.parent).length;
    return { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP), width: WIDTH, height: HEIGHT };
  };
  const free = { layout: { mode: "free" } };
  const add = (parent, list) =>
    list.forEach(([kind, props, children], i) => {
      const id = `${parent}-${i}`;
      nodes.push({ id, kind, parent, props: { ...props, ...(kind === "frame" && free) } });
      if (children) add(id, children);
    });
  for (const [id, list] of Object.entries(cells(assetId))) {
    nodes.push({ id, kind: "frame", props: { ...place(), ...free, radius: 8 } });
    add(id, [["rectangle", { ...wide, fill: sky }], ...list]);
  }
  for (const [id, props] of Object.entries(hovered))
    nodes.push({ id, kind: "rectangle", props: { ...place(), radius: 8, ...props } });
  const rows = Math.ceil(nodes.filter((node) => !node.parent).length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "blend",
  design,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_SHADOW_NOT_EXPORTED", "SVG_EFFECT_NOT_EXPORTED"],
  allowed: (picture, id) => {
    if (picture === "svg" && id.includes("shadow")) return { off: 1, mean: 255 };
    // Chromium's glyphs differ at their edges.
    if (id.startsWith("text")) return { off: 0.08, mean: 6 };
    return { off: 0.015, mean: 2.5 };
  },
});
console.log("ok - what blends looks alike in the PNG, the SVG file and the preview");
