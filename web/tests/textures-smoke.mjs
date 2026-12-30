// Paints and effects that are pictures to the renderer (Task 65, P10) in all three pictures
// (`pictures.mjs`): noise, patterns and meshes, a texture, a halftone and a dither.
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [6, 100, 80, 24];
const photo = { type: "linear", angle: 120, stops: [[0, "#fde68a"], [0.5, "#ef4444"], [1, "#1e1b4b"]] };
const mesh = { type: "mesh", points: [[0, 0, "#f97316"], [1, 0.1, "#ec4899"], [0.9, 1, "#6366f1"], [0.1, 0.9, "#22d3ee"], [0.5, 0.5, "#fef9c3"]] };
const tiles = (more) => ({ type: "pattern", nodeId: "tile", ...more });
const effect = (...effects) => ({ fill: "#334155", radius: 12, effects });
const drawn = (...effects) => ({ fill: photo, effects });
const words = { text: "Ragü", fontId: "font_bundled", fontSize: 40, lineHeight: 52 };
const ICON = { viewBox: [24, 24], path: "M12 1a11 11 0 1 0 0 22a11 11 0 1 0 0-22zM12 7a5 5 0 1 1 0 10a5 5 0 1 1 0-10z", fillRule: "evenodd" };

const cells = {
  "noise-over-color": ["rectangle", { fill: ["#fde68a", { type: "noise", density: 0.4, opacity: 0.4 }] }],
  "noise-colors": ["rectangle", { fill: ["#1e293b", { type: "noise", size: 2, density: 0.3, colors: ["#ffffff80", "#38bdf880"], seed: 7 }] }],
  "noise-large": ["rectangle", { radius: 20, fill: { type: "noise", size: 6, colors: ["#ef4444", "#22c55e", "#3b82f6"] } }],
  "noise-blended": ["rectangle", { fill: [photo, { type: "noise", size: 3, colors: ["#888888"], blendMode: "overlay" }] }],
  "noise-stroke": ["rectangle", { fill: "#ffffff", radius: 16, stroke: { color: { type: "noise", size: 2 }, width: 10 } }],
  "noise-text": ["text", { ...words, fill: { type: "noise", density: 0.7 } }],
  "pattern": ["rectangle", { fill: tiles() }],
  "pattern-row": ["rectangle", { fill: tiles({ offset: "row", gap: 4 }) }],
  "pattern-column": ["rectangle", { radius: 40, fill: tiles({ offset: "column", scale: 0.5 }) }],
  "pattern-faded": ["rectangle", { fill: ["#fff7ed", tiles({ scale: 1.7, gap: 9, opacity: 0.5 })] }],
  "pattern-stroke": ["rectangle", { fill: "#ffffff", radius: 16, stroke: { color: tiles({ scale: 0.5 }), width: 12 } }],
  "pattern-icon": ["vector", { ...ICON, fill: tiles({ scale: 0.5 }) }],
  "mesh": ["rectangle", { fill: mesh }],
  "mesh-round": ["rectangle", { radius: 40, fill: { type: "mesh", points: [[0, 0, "#0000"], [1, 0, "#2563eb"], [0.5, 1, "#db2777"]] } }],
  "mesh-stroke": ["rectangle", { fill: "#ffffff", stroke: { color: mesh, width: 8 } }],
  "mesh-line": ["vector", { path: "M3 20C3 4 21 20 21 4", stroke: { color: mesh, width: 6 } }],
  "mesh-text": ["text", { ...words, fill: mesh }],
  "mesh-icon": ["vector", { ...ICON, fill: mesh }],
  "texture-fine": ["rectangle", effect({ type: "texture", size: 2, radius: 4 })],
  "texture": ["rectangle", effect({ type: "texture", size: 10, radius: 12 })],
  "texture-blur": ["rectangle", effect({ type: "texture", size: 3, radius: 6 }, { type: "blur", radius: 1 })],
  "texture-of-tiles": ["rectangle", { fill: tiles(), effects: [{ type: "texture", size: 20, radius: 16 }] }],
  "texture-text": ["text", { ...words, fill: "#13182a", effects: [{ type: "texture", size: 1.5, radius: 3 }] }],
  "halftone": ["rectangle", drawn({ type: "halftone", size: 4 })],
  "halftone-colors": ["rectangle", drawn({ type: "halftone", size: 8, colors: ["#111827", "#fef3c7"] })],
  "halftone-blur": ["rectangle", { ...drawn({ type: "blur", radius: 4 }, { type: "halftone", size: 6, colors: ["#000000"] }) }],
  "dither": ["rectangle", drawn({ type: "dither", size: 2 })],
  "dither-colors": ["rectangle", { ...drawn({ type: "dither", size: 4, colors: ["#1e1b4b", "#db2777", "#fde68a", "#ffffff"] }), radius: 24 }],
  "dither-faded": ["rectangle", { ...drawn({ type: "dither", size: 2, colors: ["#000000", "#ffffff"] }), opacity: 0.5 }],
  "hover-noise": ["rectangle", { fill: "#cbd5e1", states: { hover: { fill: { type: "noise", size: 4 } } } }],
  "hover-pattern": ["rectangle", { fill: "#cbd5e1", states: { hover: { fill: tiles() } } }],
  "hover-texture": ["rectangle", { fill: "#cbd5e1", states: { hover: { effects: [{ type: "texture", size: 8, radius: 8 }] } } }],
  "hover-dither": ["rectangle", { fill: photo, states: { hover: { effects: [{ type: "dither", size: 4 }] } } }],
  "hover-plain": ["rectangle", { ...drawn({ type: "halftone", size: 6 }), states: { hover: { effects: [] } } }],
};

/** What the patterns repeat, beside the cells and not drawn itself. */
const tile = [
  { id: "tile", kind: "frame", props: { x: 0, y: 0, width: 24, height: 24, fill: "#e0e7ff", opacity: 0, layout: { mode: "free" } } },
  { id: "tile-dot", kind: "rectangle", parent: "tile", props: { x: 4, y: 4, width: 10, height: 10, radius: 5, fill: "#4338ca" } },
  { id: "tile-line", kind: "rectangle", parent: "tile", props: { x: 16, y: 0, width: 2, height: 24, fill: "#f59e0b" } },
  { id: "tile-out", kind: "rectangle", parent: "tile", props: { x: 20, y: 18, width: 12, height: 12, fill: "#dc2626" } },
];

function design() {
  const all = Object.entries(cells).map(([id, [kind, props]], i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    return { id, kind, props: { ...props, x, y, width: WIDTH, height: HEIGHT } };
  });
  const rows = Math.ceil(all.length / COLUMNS);
  return { nodes: [...tile, ...all], size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "textures",
  design,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_STROKE_NOT_EXPORTED", "SVG_EFFECT_NOT_EXPORTED"],
  allowed: (picture, id) => {
    if (picture === "svg" && /stroke|halftone|dither|hover-plain/.test(id)) return { off: 1, mean: 255 };
    // A browser takes the nearest pixel where Vello takes what is between them.
    if (id.startsWith("texture")) return { off: 0.13, mean: 11 };
    // Chromium's glyphs differ at their edges.
    return id.endsWith("text") ? { off: 0.06, mean: 6 } : { off: 0.02, mean: 2 };
  },
});
console.log("ok - made textures look alike in the PNG, the SVG file and the preview");
