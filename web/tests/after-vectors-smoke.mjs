// Joined shapes and strokes that taper (Task 65) in all three pictures (`pictures.mjs`).
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [6, 132, 96, 12];
const INK = "#1f2a44";
const DISC = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const SQUARE = "M10 9h13v14h-13z";
const STAR = "M12 1L18.5 21L1.5 8.5h21L5.5 21z";
const DOT = "M12 7a5 5 0 1 0 0 10 5 5 0 1 0 0-10z";
const WAVE = "M2 14C6 2 10 2 12 12S18 22 22 10";
const CHECK = "M4 13l5 5L20 6";
const dusk = { type: "linear", angle: 90, stops: [[0, "#7a2ad0"], [1, "#ff7a18"]] };
const glow = { type: "radial", stops: [[0, "#fc0"], [1, "#07f8"]] };

/** Each entry a path, or a path with its operation and rule. */
const shape = (entries, look = {}) => ({
  viewBox: [-4, -3, 32, 30],
  path: entries.map((entry, i) => {
    const [d, op, fillRule] = [entry].flat();
    return { d, ...(op && i && { op }), ...(fillRule && { fillRule }) };
  }),
  fill: INK,
  ...look,
});
const line = (path, stroke, look = {}) => ({
  viewBox: [-4, -3, 32, 30], path, stroke: { color: INK, width: 4, ...stroke }, ...look,
});
const chain = [DISC, [SQUARE, "exclude"], ["M0 11h24v3h-24z", "subtract"], [STAR, "intersect", "evenodd"], [DOT, "union"]];

const vectors = {
  union: shape([DISC, [SQUARE, "union"]]),
  "union-faint": shape([DISC, [SQUARE, "union"]], { fill: "#2456d680" }),
  subtract: shape([DISC, [SQUARE, "subtract"]]),
  intersect: shape([DISC, [SQUARE, "intersect"]], { fill: dusk }),
  exclude: shape([DISC, [SQUARE, "exclude"]]),
  ring: shape([DISC, [DOT, "subtract"]], { fill: glow }),
  star: shape([DISC, [STAR, "subtract", "evenodd"]], { fill: "#0f766e", opacity: 0.6 }),
  chain: shape(chain, { fill: dusk }),
  many: shape([STAR, [DOT, "exclude"], [DISC, "exclude"], [SQUARE, "exclude"], ["M2 2h9v9h-9z", "exclude"]]),
  "taper-out": line(WAVE, { taper: [1, 0] }),
  "taper-in": line(WAVE, { taper: [0, 1], color: "#7a2ad0", cap: "butt" }),
  "taper-corner": line(CHECK, { taper: [0.2, 1], join: "miter", cap: "square" }),
  "taper-bevel": line(CHECK, { taper: [1, 0.3], join: "bevel", cap: "butt" }),
  "taper-closed": line(DISC, { taper: [1, 0.1], color: "#e11d4899" }, { fill: "#fde047" }),
  "taper-parts": line([{ d: WAVE }, { d: CHECK, stroke: { taper: [1, 1], color: "#22c55e", width: 1.5 } }], { taper: [0.1, 1] }),
  // Nothing is seen of the first one: a stroke begins without a width.
  "taper-point": line([{ d: "M12 6h0" }, { d: "M2 18h20" }], { taper: [0, 1] }),
};
/** A shape that is four times as wide as its box. */
const reach = shape(["M0 0h96v24h-96z", ["M30 8h40v8h-40z", "subtract"], [STAR, "exclude"]], { viewBox: [24, 24] });

function design() {
  const vector = (id, props) => ({ id, kind: "vector", props });
  const used = (id, props) => ({ id, kind: "instance", props: { componentId: "component", ...props } });
  const nodes = [
    ...Object.entries(vectors).map(([id, props]) => vector(id, props)),
    vector("component", { ...line(WAVE, { taper: [1, 0.2] }), component: { name: "component" } }),
    used("use-color", { stroke: { color: "#e11d48" } }),
    used("use-even", { stroke: { taper: [1, 1], dash: [3, 5] } }),
    // What the pointer brings is nowhere else in the frame.
    vector("hover-taper", { ...line(WAVE, { taper: [1, 0] }), states: { hover: { stroke: { width: 6, color: "#ff2d55" } } } }),
    vector("hover-even", { ...line(CHECK, { taper: [1, 0] }), states: { hover: { stroke: { taper: [1, 1] } } } }),
    vector("hover-shape", { ...shape(chain), states: { hover: { fill: dusk } } }),
    // What is pressed is hovered too, and shows nothing of that.
    vector("press-taper", { ...line(WAVE, {}), states: { hover: { stroke: { taper: [1, 0] } }, pressed: { stroke: { taper: [0, 1] } } } }),
    vector("press-even", {
      ...line(CHECK, { taper: [1, 0] }), states: { hover: { stroke: { taper: [0, 1] } }, pressed: { stroke: { taper: [1, 1], width: 2 } } },
    }),
    vector("reach", { ...reach, width: 30, height: 30 }),
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    const cell = { x, y, width: WIDTH, height: HEIGHT };
    return { ...node, props: { ...cell, ...node.props, x, y }, area: cell };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "after-vectors",
  design,
  codes: undefined,
  // The caps of a taper are 0.7 in the mean.
  allowed: () => ({ off: 0.015, mean: 0.5 }),
});
console.log("ok - shapes and tapers look alike in the PNG, the SVG file and the preview");
