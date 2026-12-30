// States one after the other (Task 65) in the preview: what is pressed is hovered too and shows nothing of that,
// against the PNG of the pressed state (`pictures.mjs`).
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [6, 100, 80, 24];
const GREEN = "#16a34a";
const sky = { type: "linear", angle: 120, stops: [[0, "#ffd36b"], [0.45, "#e0567a"], [1, "#1d3f8f"]] };
const wheel = { type: "conic", stops: [[0, "#ff2d55"], [0.5, "#ffcc00"], [1, "#ff2d55"]] };
const words = { text: "Ragü", fontId: "font_bundled", fontSize: 40, lineHeight: 52, fill: "#13182a" };
const icon = { viewBox: [24, 24], path: "M12 3l9 16H3z", fill: "#cbd5e1", stroke: { color: "#13182a", width: 1 } };
const gray = { fill: "#cbd5e1" };
const edge = { fill: "#ffffff", radius: 8, stroke: { color: "#cccccc", width: 6 } };
const tiles = { type: "pattern", nodeId: "tile" };
const faint = (more) => [{ y: 6, blur: 6, color: "#1d3f8f", ...more }];
const states = (hover, pressed) => ({ states: { hover, pressed } });

const cells = {
  "press-stroke": ["rectangle", { ...edge, ...states({ stroke: { color: sky, width: 12 } }, { stroke: { color: GREEN, width: 6 } }) }],
  "press-stroke-radius": ["rectangle", { ...edge, stroke: { color: wheel, width: 8 }, ...states({ radius: 40 }, { radius: 20 }) }],
  "press-stroke-corners": ["rectangle", { ...edge, ...states({ radius: 40 }, { stroke: { color: sky, width: 8 } }) }],
  "press-fills": ["rectangle", { ...gray, ...states({ fill: ["#ffffff80", { ...sky, blendMode: "multiply" }] }, { fill: GREEN }) }],
  "press-noise": ["rectangle", { ...gray, ...states({ fill: { type: "noise", size: 4 } }, { fill: GREEN }) }],
  "press-image": ["rectangle", { ...gray, ...states({ fill: tiles }, { fill: sky }) }],
  "press-halftone": ["rectangle", { fill: sky, ...states({ effects: [{ type: "halftone", size: 6 }] }, { effects: [{ type: "blur", radius: 3 }] }) }],
  "press-halftone-fill": ["rectangle", { fill: sky, ...states({ effects: [{ type: "halftone", size: 6 }] }, { fill: GREEN }) }],
  "press-shadow": ["rectangle", { fill: "#cbd5e180", ...states({ shadow: faint({ blendMode: "multiply", showBehind: true }) }, { shadow: faint({ color: GREEN }) }) }],
  "press-inset": ["rectangle", { ...gray, ...states({ shadow: faint({ inset: true, blendMode: "color-burn" }) }, { shadow: faint({ inset: true }) }) }],
  "press-shadow-fill": ["rectangle", { ...gray, ...states({ shadow: faint({ inset: true }), fill: sky }, { shadow: faint({ blur: 0 }), fill: GREEN }) }],
  "press-text": ["text", { ...words, ...states({ fill: sky }, { fill: GREEN }) }],
  "press-text-outline": ["text", { ...words, ...states({ stroke: { color: sky, width: 6, align: "center" } }, { fill: GREEN }) }],
  "press-text-shadow": ["text", { ...words, ...states({ shadow: [...faint(), ...faint({ x: 6, blendMode: "multiply" })] }, { shadow: faint({ color: GREEN, blur: 0 }) }) }],
  "press-icon": ["vector", { ...icon, ...states({ fill: [sky, { ...wheel, opacity: 0.5 }] }, { fill: GREEN }) }],
  "press-icon-stroke": ["vector", { ...icon, ...states({ stroke: { color: sky, width: 4, dash: [2, 2] } }, { stroke: { color: GREEN, width: 2 } }) }],
  "press-icon-shadow": ["vector", { ...icon, ...states({ shadow: [...faint(), ...faint({ x: 6, blendMode: "multiply" })] }, { shadow: faint({ color: GREEN, blur: 0 }) }) }],
  "press-mode": ["rectangle", { fill: sky, ...states({ blendMode: "difference" }, { blendMode: "multiply" }) }],
  // At rest its tiles are those of the resting node, which is drawn elsewhere.
  "tiles-at-rest": ["rectangle", { fill: tiles }],
  "hover-tiles": ["rectangle", { ...gray, states: { hover: { fill: tiles } } }],
  "tiles-of-text": ["text", { ...words, fill: tiles }],
  "tiles-of-stroke": ["rectangle", { ...edge, stroke: { color: tiles, width: 10 } }],
  "flat-stroke": ["rectangle", { height: 0, radius: 6, stroke: { color: sky, width: 12, align: "outside" } }],
  "flat-stroke-down": ["rectangle", { height: 0, stroke: { color: { ...sky, angle: 180 }, width: 12, align: "center" } }],
  "flat-stroke-handles": ["rectangle", { height: 0, stroke: { color: { type: "linear", from: [0.5, 0], to: [0.5, 1], stops: sky.stops }, width: 12, align: "center" } }],
  "flat-stroke-rings": ["rectangle", { height: 0, stroke: { color: { type: "radial", stops: sky.stops }, width: 12, align: "center" } }],
  "flat-stroke-diamond": ["rectangle", { height: 0, stroke: { color: { type: "diamond", stops: sky.stops }, width: 12, align: "center" } }],
  "flat-stroke-dashed": ["rectangle", { height: 0, stroke: { color: wheel, width: 8, align: "center", dash: [10, 5] } }],
};

const tile = [
  { id: "tile", kind: "rectangle", props: { x: 0, y: 0, width: 12, height: 12, radius: 6, fill: "#4338ca", opacity: 0, states: { hover: { fill: "#f59e0b" } } } },
];

function design() {
  const all = Object.entries(cells).map(([id, [kind, props]], i) => {
    const area = { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP), width: WIDTH, height: HEIGHT };
    const box = props.height === 0 ? { ...area, y: area.y + HEIGHT / 2 } : area;
    return { id, kind, area, props: { ...box, ...props } };
  });
  const rows = Math.ceil(all.length / COLUMNS);
  return { nodes: [...tile, ...all], size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "states",
  design,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_STROKE_NOT_EXPORTED"],
  allowed: (picture, id) => {
    if (picture === "svg" && id.includes("stroke")) return { off: 1, mean: 255 };
    // Round tiles have other edges in a browser's pattern.
    if (picture === "svg" && id === "tiles-at-rest") return { off: 0.06, mean: 3 };
    // Chromium's glyphs differ at their edges, and those of a sharp shadow as well.
    if (id.includes("text")) return { off: 0.1, mean: id.includes("shadow") ? 11 : 7 };
    return { off: 0.02, mean: 2 };
  },
});
console.log("ok - what is pressed shows nothing of being hovered");
