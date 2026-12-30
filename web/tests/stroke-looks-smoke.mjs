// Dash patterns, caps and miters (Task 65) in all three pictures (`pictures.mjs`), with icons of
// Task 61. SVG files leave out the strokes of a box.
import { readFile } from "node:fs/promises";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [6, 120, 96, 12];
const fixtures = JSON.parse(
  await readFile(new URL("../../crates/vector/fixtures/icons.json", import.meta.url), "utf8"),
);
const INK = "#1f2a44";

/** An icon with room around it. */
const icon = ({ viewBox: [x, y, w, h], d, parts, strokeWidth }) => ({
  viewBox: [x - w / 4, y - h / 4, 1.5 * w, 1.5 * h],
  path: parts ?? d,
  stroke: { color: INK, width: strokeWidth },
});
const stroked = (stroke, path = "M3 20C3 4 21 20 21 4M3 5h7v5") => ({ path, stroke: { width: 2, ...stroke } });
const [first, second] = fixtures.filter((one) => one.strokeWidth);

const vectors = {
  entries: stroked({ color: "#7a2ad0", width: 3, dash: [4, 4, 1, 4] }, [
    { d: "M2 5h20" },
    { d: "M2 12h20", stroke: { color: "#22c55e", dash: [] } },
    { d: "M2 19h20", opacity: 0.4, stroke: { width: 5, cap: "butt", dashOffset: 3 } },
  ]),
  "dash-4": stroked({ color: INK, cap: "butt", dash: [4, 2, 1, 2] }),
  "dash-6": stroked({ color: "#7a2ad0", dash: [4, 3, 0.01, 3, 0.01, 3], dashOffset: 2 }),
  "dash-8": stroked({ color: INK, cap: "square", dash: [5, 3, 3, 3, 1.5, 3, 0.5, 3], dashOffset: -7.5 }),
  "dash-closed": stroked({ color: INK, dash: [3, 3, 1, 3] }, "M4 4h16v16H4z"),
  miter: stroked({ color: INK, join: "miter", cap: "butt", miterLimit: 12 }, "M8 21 12 6l2 15"),
  "miter-cut": stroked({ color: INK, join: "miter", cap: "butt" }, "M8 21 12 6l2 15"),
};
const strokes = {
  "box-butt": { color: INK, width: 4, dash: [12, 6, 3, 6] },
  "box-round": { color: INK, width: 4, dash: [12, 8, 0.01, 8], cap: "round" },
  "box-square": { color: INK, width: 4, dash: [12, 9, 6, 9, 3, 9], cap: "square", dashOffset: 5 },
  "box-dots": { color: "#e11d4880", width: 6, dash: [0.01, 10], cap: "round", align: "center" },
  "box-8": { color: "#7a2ad0", width: 5, dash: [14, 6, 5, 6, 2, 6, 5, 6], align: "center", dashOffset: -11 },
};

function design() {
  const vector = (id, props) => ({ id, kind: "vector", props });
  const box = (id, props) => ({ id, kind: "rectangle", props: { radius: [22, 22, 0, 22], ...props } });
  const states = (hover, pressed) => ({ states: { hover, ...(pressed && { pressed }) } });
  const used = (id, props) => ({ id, kind: "instance", props: { componentId: "component", ...props } });
  const own = icon(first);
  const other = icon(second);
  const nodes = [
    ...Object.entries(vectors).map(([id, props]) => vector(id, props)),
    // An icon with a dashed stroke is a component, whose stroke an instance changes.
    vector("component", { ...own, component: { name: "component" }, stroke: { ...own.stroke, dash: [3, 4, 0.01, 4] } }),
    used("use-color", { stroke: { color: "#e11d48" } }),
    used("use-dash", { stroke: { dash: [5, 3], cap: "butt", width: 4 } }),
    ...Object.entries(strokes).map(([id, stroke]) => box(id, { stroke })),
    box("box-smooth", { stroke: strokes["box-round"], radius: 30, cornerSmoothing: 1 }),
    // Radii below, at and just above the width, for which the line of the dashes is square or an arc.
    box("box-below", { stroke: { ...strokes["box-butt"], width: 30 }, radius: 28 }),
    box("box-at", { stroke: { ...strokes["box-butt"], width: 4 }, radius: 4, cornerSmoothing: 0.6 }),
    box("box-above", { stroke: { ...strokes["box-butt"], width: 6 }, radius: [8, 40, 8, 8], cornerSmoothing: 0.6 }),
    box("box-flat", { stroke: { ...strokes["box-round"], align: "outside" }, height: 0 }),
    // What the pointer brings is nowhere else in the frame.
    vector("hover-dash", { ...other, states: { hover: { stroke: { color: "#ff2d55", dash: [3, 4, 0.01, 4] } } } }),
    vector("hover-solid", { ...other, stroke: { ...other.stroke, dash: [3, 4, 1, 4] }, states: { hover: { stroke: { dash: [] } } } }),
    used("hover-use", { states: { hover: { stroke: { color: "#e11d48", dashOffset: 5 } } } }),
    box("hover-box", { stroke: { color: "#cbd5e1", width: 3 }, states: { hover: { stroke: strokes["box-8"] } } }),
    box("hover-box-corners", { stroke: strokes["box-round"], cornerSmoothing: 0.6, ...states({ cornerSmoothing: 0 }) }),
    // What is pressed is hovered too, and shows nothing of that.
    box("press-box", { stroke: { color: "#cbd5e1", width: 3 }, ...states({ stroke: strokes["box-8"] }, { stroke: strokes["box-round"] }) }),
    box("press-box-solid", {
      stroke: strokes["box-round"],
      ...states({ stroke: strokes["box-8"] }, { stroke: { color: INK, width: 3 } }),
    }),
    vector("press-vector", {
      ...stroked({ color: "#7a2ad0", width: 1, cap: "square" }), viewBox: [-4, -4, 32, 32], fill: "none",
      ...states({ stroke: { width: 2.8, miterLimit: 2, dash: [4, 3] } }, { stroke: { color: INK } }),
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
    return { ...node, props: { ...node.props, ...cell } };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "stroke-looks",
  design,
  codes: ["SVG_STROKE_NOT_EXPORTED"],
  allowed: (picture, id) =>
    picture === "svg" && id.includes("box") ? { off: 1, mean: 255 } : { off: 0.02, mean: 1.5 },
});
console.log("ok - dashes and miters look alike in the PNG, the SVG file and the preview");
