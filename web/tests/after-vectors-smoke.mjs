// Text along a path (Task 65) in all three pictures (`pictures.mjs`), with the looks of any other text.
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [4, 132, 96, 12];
const INK = "#1f2a44";
const dusk = { type: "linear", angle: 90, stops: [[0, "#7a2ad0"], [1, "#ff7a18"]] };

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
  "text-faint": words("Half as strong", { opacity: 0.5, fill: "#e11d48c0" }),
  "text-features": words("Office 1/2", { fontFeatures: { liga: 0, frac: 1 }, textTransform: "uppercase" }),
  "text-paint": words("Gradient text", { fill: dusk }),
  "text-outline": words("Outline", { stroke: { color: "#ff7a18", width: 2 }, fontSize: 26, textAlign: "center" }),
  "text-hollow": words("Hollow", { fill: "#ffffff00", stroke: { color: dusk, width: 1.5 }, fontSize: 26 }),
  "text-inside": words("Inside", { fill: "#fde047", stroke: { color: INK, width: 1, align: "inside" }, fontSize: 28 }),
  "text-shadow": words("Shadow", { shadow: [{ x: 2, y: 3, blur: 3, color: "#0008" }], fontSize: 24 }),
  "text-image": words("Picture", { fill: { type: "image", assetId }, fontSize: 28 }),
});

function design(assetId) {
  const nodes = [
    ...Object.entries(texts(assetId)).map(([id, props]) => ({ id, kind: "text", props })),
    { id: "hover-text", kind: "text", props: { ...words("Point at me"), states: { hover: { fill: dusk } } } },
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    return { ...node, props: { ...node.props, x, y, width: WIDTH, height: HEIGHT } };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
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
    return { off: 0.1, mean: ["text-outline", "text-inside"].includes(id) ? 2.6 : 2.2 };
  },
});
console.log("ok - text along a path looks alike in the PNG, the SVG file and the preview");
