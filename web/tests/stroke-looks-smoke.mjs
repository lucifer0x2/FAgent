// Dash patterns, caps, painted strokes and shadows of vectors (Task 65, P5) in all three pictures
// (`pictures.mjs`), with icons of Task 61. SVG files leave out the strokes of a box.
import { readFile } from "node:fs/promises";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [6, 120, 96, 12];
const fixtures = JSON.parse(
  await readFile(new URL("../../crates/vector/fixtures/icons.json", import.meta.url), "utf8"),
);
const INK = "#1f2a44";
const dusk = { type: "linear", angle: 90, stops: [[0, "#7a2ad0"], [1, "#ff7a18"]] };
const wheel = { type: "conic", stops: [[0, "#ff2d55"], [0.33, "#ffcc00"], [0.66, "#34c759"], [1, "#ff2d55"]] };
const mesh = { type: "mesh", points: [[0, 0, "#f97316"], [1, 0, "#ec4899"], [0.5, 1, "#22d3ee"]] };
const diamond = { type: "diamond", stops: [[0, "#ff2d55"], [1, "#13182a"]] };
const soft = [{ y: 4, blur: 8, color: "#13182a99" }];
const hard = [{ x: 3, y: 3, color: "#ff0000" }, { x: 6, y: 6, color: "#0000ff80" }];
const blended = [{ x: 3, y: 3, color: "#ffcc00", blendMode: "multiply" }, { x: 8, y: 6, blur: 2, color: "#00aaff" }];

/** An icon with room around it, so that its shadow is in its box. */
function icon({ viewBox: [x, y, w, h], d, parts, strokeWidth, fillRule }, color = INK) {
  return {
    viewBox: [x - w / 4, y - h / 4, 1.5 * w, 1.5 * h],
    path: parts ?? d,
    ...(fillRule && { fillRule }),
    ...(strokeWidth ? { stroke: { color, width: strokeWidth } } : { fill: color }),
  };
}
const stroked = (stroke, path = "M3 20C3 4 21 20 21 4M3 5h7v5") => ({ path, stroke: { width: 2, ...stroke } });
const [first, second] = fixtures.filter((one) => one.strokeWidth);

const vectors = (assetId) => ({
  ...Object.fromEntries(fixtures.map((one) => [`shadow-${one.name}`, { ...icon(one), shadow: soft }])),
  "shadow-hard": { ...icon(first), shadow: hard },
  "shadow-faint": { ...icon(second, "#2456d640"), shadow: hard, opacity: 0.6 },
  "shadow-far": { ...stroked({ color: INK }, "M2 2h9"), shadow: [{ x: 60, y: 40, blur: 6, color: "#e11d48" }] },
  gradient: stroked({ color: dusk, width: 3 }),
  conic: stroked({ color: wheel, width: 5 }),
  diamond: stroked({ color: diamond, width: 5, cap: "butt" }),
  // Chromium cuts a strip off some strokes with an image, by where on the page they are; not off this one.
  picture: stroked({ color: { type: "image", assetId }, width: 6 }),
  entries: stroked({ color: dusk, width: 3 }, [
    { d: "M2 5h20" },
    { d: "M2 12h20", stroke: { color: "#22c55e" } },
    { d: "M2 19h20", opacity: 0.4, stroke: { width: 5 } },
  ]),
  "dash-4": stroked({ color: INK, cap: "butt", dash: [4, 2, 1, 2] }),
  "dash-6": stroked({ color: dusk, dash: [4, 3, 0.01, 3, 0.01, 3], dashOffset: 2 }),
  "dash-8": stroked({ color: INK, cap: "square", dash: [5, 3, 3, 3, 1.5, 3, 0.5, 3], dashOffset: -7.5 }),
  "dash-closed": stroked({ color: INK, dash: [3, 3, 1, 3] }, "M4 4h16v16H4z"),
  miter: stroked({ color: INK, join: "miter", cap: "butt", miterLimit: 12 }, "M8 21 12 6l2 15"),
  "miter-cut": stroked({ color: INK, join: "miter", cap: "butt" }, "M8 21 12 6l2 15"),
  "shadow-blend": { ...icon(second), shadow: blended },
});
const strokes = {
  "box-butt": { color: INK, width: 4, dash: [12, 6, 3, 6] },
  "box-round": { color: INK, width: 4, dash: [12, 8, 0.01, 8], cap: "round" },
  "box-square": { color: INK, width: 4, dash: [12, 9, 6, 9, 3, 9], cap: "square", dashOffset: 5 },
  "box-dots": { color: "#e11d4880", width: 6, dash: [0.01, 10], cap: "round", align: "center" },
  "box-paint": { color: dusk, width: 5, dash: [14, 6, 5, 6, 2, 6, 5, 6], align: "center", dashOffset: -11 },
};
const pictured = (assetId) => ({
  "box-photo": { color: { type: "image", assetId }, width: 12, align: "outside" },
  "box-photo-dash": { color: { type: "image", assetId, fit: "fit" }, width: 10, dash: [16, 8], align: "center" },
});

function design(assetId) {
  const vector = (id, props) => ({ id, kind: "vector", props });
  const box = (id, props, kind = "rectangle") => ({ id, kind, props: { radius: [22, 22, 0, 22], ...props } });
  const states = (hover, pressed) => ({ states: { hover, ...(pressed && { pressed }) } });
  const used = (id, props) => ({ id, kind: "instance", props: { componentId: "component", ...props } });
  const own = icon(first);
  const other = icon(second);
  const nodes = [
    ...Object.entries(vectors(assetId)).map(([id, props]) => vector(id, props)),
    // An icon with a painted stroke is a component, whose stroke an instance changes.
    vector("component", { ...own, component: { name: "component" }, stroke: { ...own.stroke, color: dusk }, shadow: soft }),
    used("use-color", { stroke: { color: "#e11d48" } }),
    used("use-paint", { stroke: { color: wheel, width: 4 }, shadow: hard }),
    ...Object.entries(strokes).map(([id, stroke]) => box(id, { stroke })),
    box("box-smooth", { stroke: strokes["box-round"], radius: 30, cornerSmoothing: 1 }),
    ...Object.entries(pictured(assetId)).map(([id, stroke]) => ({ ...box(id, { stroke }), around: 12 })),
    // Paints that are pictures, and all of it in a node that is painted several times.
    box("box-image", { stroke: { ...strokes["box-round"], color: { type: "image", assetId }, width: 10 }, cornerSmoothing: 0.6 }),
    box("box-mesh", { stroke: { color: mesh, width: 8, dash: [24, 12, 6, 12], cap: "butt" }, radius: 40, cornerSmoothing: 0.6 }),
    box("box-copies", {
      width: 60, height: 40, radius: 14, cornerSmoothing: 0.6, stroke: { ...strokes["box-paint"], align: "inside", width: 4 },
      repeat: { type: "linear", count: 3, offset: [28, 26] },
    }, "frame"),
    // What is seen through the dashes of a box.
    box("box-mask", { fill: "#e2e8f0", radius: 0, layout: { mode: "free" } }, "frame"),
    // Radii below, at and just above the width, for which the line of the dashes is square or an arc.
    box("box-below", { stroke: { ...strokes["box-butt"], width: 30 }, radius: 28 }),
    box("box-at", { stroke: { ...strokes["box-butt"], width: 4 }, radius: 4, cornerSmoothing: 0.6 }),
    box("box-above", { stroke: { ...strokes["box-butt"], width: 6 }, radius: [8, 40, 8, 8], cornerSmoothing: 0.6 }),
    box("box-flat", { stroke: { ...strokes["box-round"], align: "outside" }, height: 0 }),
    box("box-flat-paint", { stroke: { ...strokes["box-round"], color: dusk, align: "outside" }, height: 0 }),
    // At rest one color; what the pointer brings is nowhere else in the frame.
    vector("hover-paint", { ...other, states: { hover: { stroke: { color: wheel, dash: [3, 4, 0.01, 4] }, shadow: hard } } }),
    vector("hover-dash", { ...other, states: { hover: { stroke: { color: "#ff2d55", dash: [3, 4, 0.01, 4] } } } }),
    vector("hover-solid", {
      ...other, stroke: { ...other.stroke, color: dusk, dash: [3, 4, 1, 4] }, shadow: soft,
      states: { hover: { stroke: { color: INK, dash: [] }, shadow: [] } },
    }),
    used("hover-use", { states: { hover: { stroke: { color: "#e11d48", dashOffset: 5 } } } }),
    box("hover-box", { stroke: { color: "#cbd5e1", width: 3 }, states: { hover: { stroke: strokes["box-paint"] } } }),
    box("hover-box-corners", { stroke: strokes["box-round"], cornerSmoothing: 0.6, ...states({ cornerSmoothing: 0 }) }),
    // What is pressed is hovered too, and shows nothing of that.
    box("press-box", { stroke: { color: "#cbd5e1", width: 3 }, ...states({ stroke: strokes["box-paint"] }, { stroke: strokes["box-round"] }) }),
    box("press-box-solid", {
      stroke: strokes["box-round"],
      ...states({ stroke: strokes["box-paint"] }, { stroke: { color: INK, width: 3 } }),
    }),
    vector("press-vector", {
      ...stroked({ color: "#7a2ad0", width: 1, cap: "square" }), viewBox: [-4, -4, 32, 32], fill: "none",
      ...states({ stroke: { color: wheel, width: 2.8, miterLimit: 2, dash: [4, 3] }, shadow: hard }, { stroke: { color: INK }, shadow: soft }),
    }),
    box("press-box-corners", {
      radius: 10, stroke: { color: INK, width: 5 }, fill: "#fde047", ...states({ cornerSmoothing: 1 }, { radius: 40 }),
    }),
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    const cell = { x, y, width: WIDTH, height: HEIGHT };
    if (node.props.height === 0)
      return { ...node, props: { ...node.props, ...cell, y: y + HEIGHT / 2, height: 0 }, area: cell };
    const out = node.around ?? 0;
    const area = { x: x - out, y: y - out, width: WIDTH + 2 * out, height: HEIGHT + 2 * out };
    return { ...node, props: { ...cell, ...node.props, x, y }, area };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  const all = { x: 0, y: 0, width: WIDTH, height: HEIGHT };
  const dashed = { color: dusk, width: 12, dash: [20, 12, 8, 12] };
  nodes.push(
    { id: "mask-by", kind: "rectangle", parent: "box-mask", props: { ...all, radius: 30, cornerSmoothing: 0.6, stroke: dashed, isMask: true } },
    { id: "mask-seen", kind: "rectangle", parent: "box-mask", props: { ...all, fill: wheel } },
  );
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "stroke-looks",
  design,
  codes: ["SVG_STROKE_NOT_EXPORTED", "SVG_PAINT_APPROXIMATED"],
  allowed: (picture, id) =>
    picture === "svg" && id.includes("box") ? { off: 1, mean: 255 } : { off: 0.02, mean: 1.5 },
});
console.log("ok - dashes, strokes and shadows of vectors look alike in the PNG, the SVG file and the preview");
