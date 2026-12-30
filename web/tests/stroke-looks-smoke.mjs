// Painted strokes and shadows of vectors (Task 65, P5) in all three pictures (`pictures.mjs`), with
// icons of Task 61. SVG files leave out the strokes of a box.
import { readFile } from "node:fs/promises";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [6, 120, 96, 12];
const fixtures = JSON.parse(
  await readFile(new URL("../../crates/vector/fixtures/icons.json", import.meta.url), "utf8"),
);
const INK = "#1f2a44";
const dusk = { type: "linear", angle: 90, stops: [[0, "#7a2ad0"], [1, "#ff7a18"]] };
const wheel = { type: "conic", stops: [[0, "#ff2d55"], [0.33, "#ffcc00"], [0.66, "#34c759"], [1, "#ff2d55"]] };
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
  "dash-round": stroked({ color: dusk, dash: [4, 3] }),
  "dash-closed": stroked({ color: wheel, cap: "butt", dash: [3, 3] }, "M4 4h16v16H4z"),
  "shadow-blend": { ...icon(second), shadow: blended },
});
const strokes = {
  "box-paint": { color: dusk, width: 5, dash: [14, 6], align: "center" },
  "box-wheel": { color: wheel, width: 4, dash: [12, 9] },
};
const pictured = (assetId) => ({
  "box-photo": { color: { type: "image", assetId }, width: 12, align: "outside" },
  "box-photo-dash": { color: { type: "image", assetId, fit: "fit" }, width: 10, dash: [16, 8], align: "center" },
});

function design(assetId) {
  const vector = (id, props) => ({ id, kind: "vector", props });
  const box = (id, props) => ({ id, kind: "rectangle", props: { radius: [22, 22, 0, 22], ...props } });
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
    ...Object.entries(pictured(assetId)).map(([id, stroke]) => ({ ...box(id, { stroke }), around: 12 })),
    // At rest one color; what the pointer brings is nowhere else in the frame.
    vector("hover-paint", { ...other, states: { hover: { stroke: { color: wheel, dash: [3, 4] }, shadow: hard } } }),
    vector("hover-solid", { ...other, stroke: { ...other.stroke, color: dusk }, shadow: soft, states: { hover: { stroke: { color: INK }, shadow: [] } } }),
    used("hover-use", { states: { hover: { stroke: { color: "#e11d48" } } } }),
    box("hover-box", { stroke: { color: "#cbd5e1", width: 3 }, states: { hover: { stroke: strokes["box-paint"] } } }),
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    const [out, props] = [node.around ?? 0, { ...node.props, x, y, width: WIDTH, height: HEIGHT }];
    const area = { x: x - out, y: y - out, width: WIDTH + 2 * out, height: HEIGHT + 2 * out };
    return { ...node, props, area };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "stroke-looks",
  design,
  codes: ["SVG_STROKE_NOT_EXPORTED", "SVG_PAINT_APPROXIMATED"],
  allowed: (picture, id) =>
    picture === "svg" && id.includes("box") ? { off: 1, mean: 255 } : { off: 0.02, mean: 1.5 },
});
console.log("ok - strokes and shadows of vectors look alike in the PNG, the SVG file and the preview");
