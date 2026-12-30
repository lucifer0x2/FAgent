// Joined shapes, strokes that taper and text along a path (Task 65, P9) in all three pictures
// (`pictures.mjs`), with the looks of the other packages.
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
const soft = [{ y: 4, blur: 8, color: "#13182a99" }];
const blended = [{ x: 3, y: 3, color: "#ffcc00", blendMode: "multiply" }, { x: 6, y: 5, blur: 2, color: "#00aaff" }];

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

const vectors = (assetId) => ({
  union: shape([DISC, [SQUARE, "union"]]),
  "union-faint": shape([DISC, [SQUARE, "union"]], { fill: "#2456d680" }),
  subtract: shape([DISC, [SQUARE, "subtract"]]),
  intersect: shape([DISC, [SQUARE, "intersect"]], { fill: dusk }),
  exclude: shape([DISC, [SQUARE, "exclude"]], { shadow: soft }),
  ring: shape([DISC, [DOT, "subtract"]], { fill: glow }),
  star: shape([DISC, [STAR, "subtract", "evenodd"]], { fill: "#0f766e", opacity: 0.6 }),
  chain: shape(chain, { fill: dusk, shadow: blended }),
  image: shape([STAR, [DOT, "exclude"]], { fill: { type: "image", assetId } }),
  list: shape(chain.slice(0, 3), { fill: ["#fde047", { ...dusk, opacity: 0.5, blendMode: "multiply" }] }),
  many: shape([STAR, [DOT, "exclude"], [DISC, "exclude"], [SQUARE, "exclude"], ["M2 2h9v9h-9z", "exclude"]]),
  noise: shape([DISC, [STAR, "subtract"]], { fill: { type: "noise", size: 3, colors: ["#7a2ad0", "#ffcc00"] } }),
  "taper-out": line(WAVE, { taper: [1, 0] }),
  "taper-in": line(WAVE, { taper: [0, 1], color: dusk, cap: "butt" }),
  "taper-corner": line(CHECK, { taper: [0.2, 1], join: "miter", cap: "square" }),
  "taper-bevel": line(CHECK, { taper: [1, 0.3], join: "bevel", cap: "butt" }, { shadow: soft }),
  "taper-closed": line(DISC, { taper: [1, 0.1], color: "#e11d4899" }, { fill: "#fde047" }),
  "taper-parts": line([{ d: WAVE }, { d: CHECK, stroke: { taper: [1, 1], color: "#22c55e", width: 1.5 } }], { taper: [0.1, 1] }),
  // Nothing is seen of the first one: a stroke begins without a width.
  "taper-point": line([{ d: "M12 6h0" }, { d: "M2 18h20" }], { taper: [0, 1] }, { shadow: soft }),
  "taper-list": line(WAVE, { taper: [1, 0], color: dusk }, { fill: ["#fde04780", { ...dusk, opacity: 0.5, blendMode: "multiply" }] }),
});

const ARC = { path: "M8 76A62 62 0 0 1 124 76" };
const words = (text, look = {}) => ({
  text, fontId: "font_bundled", fontSize: 18, lineHeight: 24, fill: INK, textPath: ARC, ...look,
});
const texts = (assetId) => ({
  "text-left": words("Round and round"),
  "text-center": words("Centered", { textAlign: "center" }),
  "text-right": words("At the end", { textAlign: "right", letterSpacing: 2 }),
  "text-tracked": words("SPACED", { letterSpacing: 12 }),
  "text-tracked-end": words("FAR APART", { textAlign: "right", letterSpacing: 14 }),
  "text-start": words("Later", { textPath: { ...ARC, start: 0.5 } }),
  "text-start-end": words("More than half", { textAlign: "right", textPath: { ...ARC, start: 0.5 } }),
  "text-view": words("In a view box", { textPath: { path: "M1 9Q6 1 11 9", viewBox: [12, 10] } }),
  "text-wave": words("Up, down & up again", { textPath: { path: "M4 60C30 0 50 20 66 48S110 90 128 30" }, fontSize: 15 }),
  "text-long": words("Longer than what it runs along", { textAlign: "center" }),
  "text-paint": words("Gradient text", { fill: dusk }),
  "text-outline": words("Outline", { stroke: { color: "#ff7a18", width: 2 }, fontSize: 26, textAlign: "center" }),
  "text-hollow": words("Hollow", { fill: "#ffffff00", stroke: { color: dusk, width: 1.5 }, fontSize: 26 }),
  "text-inside": words("Inside", { fill: "#fde047", stroke: { color: INK, width: 1, align: "inside" }, fontSize: 28 }),
  "text-shadow": words("Shadow", { shadow: [{ x: 2, y: 3, blur: 3, color: "#0008" }], fontSize: 24 }),
  "text-faint": words("Half as strong", { opacity: 0.5, fill: "#e11d48c0" }),
  "text-image": words("Picture", { fill: { type: "image", assetId }, fontSize: 28 }),
  "text-features": words("Office 1/2", { fontFeatures: { liga: 0, frac: 1 }, textTransform: "uppercase" }),
});

const masks = {
  "seen-shape": ["vector", shape(chain, { fill: glow })],
  "seen-taper": ["vector", line(WAVE, { taper: [1, 0.2] })],
  "seen-text": ["text", words("Seen through", { fontSize: 20 })],
};
/** A shape that is four times as wide as its box. */
const reach = shape(["M0 0h96v24h-96z", ["M30 8h40v8h-40z", "subtract"], [STAR, "exclude"]], { viewBox: [24, 24] });

function design(assetId) {
  const vector = (id, props) => ({ id, kind: "vector", props });
  const used = (id, props) => ({ id, kind: "instance", props: { componentId: "component", ...props } });
  const nodes = [
    ...Object.entries(vectors(assetId)).map(([id, props]) => vector(id, props)),
    vector("component", { ...line(WAVE, { taper: [1, 0.2] }), component: { name: "component" } }),
    used("use-color", { stroke: { color: "#e11d48" } }),
    used("use-even", { stroke: { taper: [1, 1], dash: [3, 5] } }),
    ...Object.entries(texts(assetId)).map(([id, props]) => ({ id, kind: "text", props })),
    // What the pointer brings is nowhere else in the frame.
    vector("hover-taper", { ...line(WAVE, { taper: [1, 0] }), states: { hover: { stroke: { width: 6, color: dusk } } } }),
    vector("hover-even", { ...line(CHECK, { taper: [1, 0] }, { shadow: soft }), states: { hover: { stroke: { taper: [1, 1] } } } }),
    vector("hover-shape", { ...shape(chain, { shadow: soft }), states: { hover: { fill: dusk, shadow: [] } } }),
    { id: "hover-text", kind: "text", props: { ...words("Point at me"), states: { hover: { fill: dusk } } } },
    // What is pressed is hovered too, and shows nothing of that.
    vector("press-taper", { ...line(WAVE, {}), states: { hover: { stroke: { taper: [1, 0] } }, pressed: { stroke: { taper: [0, 1] } } } }),
    vector("press-even", {
      ...line(CHECK, { taper: [1, 0] }, { shadow: soft }),
      states: { hover: { stroke: { taper: [0, 1], color: dusk }, shadow: blended }, pressed: { stroke: { taper: [1, 1], width: 2 } } },
    }),
    vector("press-shape", {
      ...shape(chain), states: { hover: { fill: [dusk, "#00aaff80"], shadow: blended }, pressed: { fill: "#0f766e" } },
    }),
    vector("reach", { ...reach, width: 30, height: 30 }),
    vector("reach-shadow", { ...reach, shadow: [{ x: 4, y: 12, blur: 4, color: "#e11d48" }], width: 30, height: 30 }),
    // What is seen through a shape, a taper and a curved text.
    ...Object.keys(masks).map((id) => ({ id, kind: "frame", props: { fill: "#e2e8f0", layout: { mode: "free" } } })),
    // Both in a node that is painted several times.
    { id: "copies", kind: "frame", props: { width: 60, height: 36, layout: { mode: "free" }, repeat: { type: "linear", count: 3, offset: [30, 28] } } },
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    const cell = { x, y, width: WIDTH, height: HEIGHT };
    return { ...node, props: { ...cell, ...node.props, x, y }, area: cell };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  const all = { x: 0, y: 0, width: WIDTH, height: HEIGHT };
  for (const [parent, [kind, props]] of Object.entries(masks))
    nodes.push(
      { id: `${parent}-by`, kind, parent, props: { ...props, ...all, isMask: true } },
      { id: `${parent}-seen`, kind: "rectangle", parent, props: { ...all, fill: dusk } },
    );
  [shape(chain, { fill: glow, shadow: soft }), line(WAVE, { taper: [1, 0.2], color: dusk })].forEach((look, i) =>
    nodes.push({ id: `copies-${i}`, kind: "vector", parent: "copies", props: { ...look, x: 30 * i, y: 0, width: 30, height: 36 } }),
  );
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "after-vectors",
  design,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_SHADOW_NOT_EXPORTED"],
  allowed: (picture, id) => {
    // SVG files have no shadows of texts.
    if (picture === "svg" && id === "text-shadow") return { off: 1, mean: 255 };
    // Chromium's glyphs differ at their edges, as those on a line do; outlined ones have more of these.
    if (["text-outline", "text-inside"].includes(id)) return { off: 0.1, mean: 2.6 };
    return id.includes("text") ? { off: 0.1, mean: 2.2 } : { off: 0.02, mean: 1.5 };
  },
});
console.log("ok - shapes, tapers and text along a path look alike in the PNG, the SVG file and the preview");
