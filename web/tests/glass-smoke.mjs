// Glass and blurs that grow (Task 65, P11) in all three pictures (`pictures.mjs`). CSS does not bend what is
// at the edge of a glass, and takes nothing from beside a box; the middle and the ends of a blur are alike.
import { scenery } from "./adjust-smoke.mjs";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [4, 200, 120, 24];
const words = { text: "The lanes open at noon", fontId: "font_bundled", fontSize: 16, lineHeight: 24, fill: "#111318" };
const pane = (effect, more) => ({ x: 20, y: 25, width: 160, height: 70, radius: 24, effects: [effect], ...more });
const glass = (more, look) => pane({ type: "glass", ...more }, look);
const flat = { refraction: 0, lightIntensity: 0 };
const growing = (type, radius, angle, look) => pane({ type, radius, ...(angle !== undefined && { angle }) }, look);

const fade = { type: "linear", angle: 90, stops: [[0, "#000"], [1, "#0000"]] };
/** What makes a node a group, which would hide what is behind it from an element in it. */
const groups = {
  faded: { opacity: 0.6 }, masked: { mask: fade }, mode: { blendMode: "multiply" }, soft: { effects: [{ type: "blur", radius: 2 }] },
};
const grouped = (name, effect, look) => Object.fromEntries(Object.entries(groups).map(([group, { effects = [], ...more }]) =>
  [`text-${name}-${group}`, pane(effect, { ...look, ...more, effects: [effect, ...effects] })]));

/** What lies on a photo, on black text on white, or on white text on black. */
const cells = {
  "photo-glass": glass(),
  "text-glass": glass(),
  "dark-glass": glass(),
  "photo-clear": glass({ radius: 0 }),
  "photo-tinted": glass({ radius: 8, depth: 10 }, { fill: "#ffffff40" }),
  "dark-splayed": glass({ splay: 1, lightAngle: 90 }),
  "photo-smooth": glass({ depth: 30, dispersion: 1 }, { cornerSmoothing: 0.6 }),
  "text-frost": glass({ ...flat, radius: 6 }),
  "photo-down": growing("backdrop-blur", [12, 0]),
  "text-across": growing("backdrop-blur", [0, 8], 90),
  "dark-corner": growing("backdrop-blur", [3, 14], 135, { radius: 0 }),
  "text-tinted": growing("backdrop-blur", [0, 10], 0, { fill: "#2563eb40" }),
  "photo-layer": growing("blur", [0, 10], 90, { fill: "#be123c" }),
  "text-layer": growing("blur", [6, 1], 45, { fill: "#be123c", stroke: { color: "#111318", width: 4 } }),
  ...grouped("even", { type: "backdrop-blur", radius: 6 }, { fill: "#ffcc0040" }),
  ...grouped("pane", { type: "glass", ...flat, radius: 6 }, { fill: "#ffcc0040" }),
  ...grouped("grown", { type: "backdrop-blur", radius: [0, 10], angle: 90 }, { fill: "#ffcc0040" }),
  "hover-text-faded": { ...pane({ type: "backdrop-blur", radius: 6 }), states: { hover: { opacity: 0.6 } } },
  "press-text-group": { ...pane({ type: "backdrop-blur", radius: 6 }), states: { hover: { opacity: 0.6 }, pressed: { effects: [{ type: "backdrop-blur", radius: 3 }] } } },
  // In a group that shows only itself there is nothing but its stripe to blur.
  "text-within-even": pane({ type: "backdrop-blur", radius: 6 }, { within: { opacity: 0.6 } }),
  "text-within-both": pane({ type: "backdrop-blur", radius: 6 }, { within: { opacity: 0.6 }, opacity: 0.7 }),
  "text-within-pane": pane({ type: "glass", ...flat, radius: 6 }, { within: { mask: fade }, opacity: 0.7 }),
  "hover-text-glass": { ...pane({ type: "blur", radius: 0 }), states: { hover: { effects: [{ type: "glass" }] } } },
  "hover-text-from-glass": { ...glass(), states: { hover: { effects: [{ type: "backdrop-blur", radius: [0, 8] }] } } },
};

/** How much of a cell is off, and by how much in the mean, where a pane bends what is behind it: a blur in its place
 * is off by more. */
const panes = {
  "photo-glass": [0.07, 4.5], "text-glass": [0.155, 8.2], "dark-glass": [0.21, 10.5], "photo-clear": [0.06, 4.5],
  "photo-tinted": [0.02, 2.5], "dark-splayed": [0.205, 10.7], "photo-deep": [0.155, 9], "photo-smooth": [0.22, 11],
};

function design(assetId) {
  const nodes = Object.entries(cells).flatMap(([id, { within, ...props }], i) => {
    const place = { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP) };
    const [ground, parent] = [id.replace(/^(hover|press)-/, "").split("-")[0], `${id}-ground`];
    const fill = ground === "dark" ? "#0f1115" : "#ffffff";
    const box = { ...place, width: WIDTH, height: HEIGHT, clip: true, layout: { mode: "free" }, fill };
    const lines = Array.from({ length: 5 }, (_, k) => ({
      id: `${id}-line${k}`, kind: "text", parent,
      props: { ...words, x: 6, y: 24 * k, width: 190, height: 24, ...(ground === "dark" && { fill: "#f4f4f5" }) },
    }));
    return [
      { id: parent, kind: "frame", props: box },
      ...(ground === "photo"
        ? [{ id: `${id}-photo`, kind: "image", parent, props: { x: 0, y: 0, width: WIDTH, height: HEIGHT, assetId, fit: "cover" } }]
        : lines),
      ...(within
        ? [
          { id: `${id}-group`, kind: "group", parent, props: { x: 0, y: 0, width: WIDTH, height: HEIGHT, layout: { mode: "free" }, ...within } },
          { id: `${id}-stripe`, kind: "rectangle", parent: `${id}-group`, props: { x: 80, y: 0, width: 30, height: HEIGHT, fill: "#2563eb" } },
        ]
        : []),
      { id, kind: "rectangle", parent: within ? `${id}-group` : parent, props },
    ];
  });
  const rows = Math.ceil(Object.keys(cells).length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "glass",
  design,
  image: scenery(),
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_STROKE_NOT_EXPORTED", "SVG_EFFECT_NOT_EXPORTED"],
  allowed: (picture, id) => {
    if (picture === "svg") return { off: 1, mean: 255 };
    const cell = id.replace("-ground", "");
    const isGlass = (picture === "hover" ? "hover-text-glass" : "hover-text-from-glass") === cell;
    const pane = panes[isGlass ? "text-glass" : cell];
    if (pane) return { off: pane[0], mean: pane[1] };
    // Chromium puts the blur in the place of what is behind, and blends only what is over it.
    if (/-mode-/.test(id)) return { off: id.includes("grown") ? 0.25 : 0.15, mean: 18 };
    // The lines of text beside a pane alone have 3.6 % of their pixels off, and all of them 7 %.
    return { off: /grown/.test(id) ? 0.1 : 0.075, mean: 8 };
  },
});
console.log("ok - glass and growing blurs are near to the PNG in the preview");
