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
  "hover-text-glass": { ...pane({ type: "blur", radius: 0 }), states: { hover: { effects: [{ type: "glass" }] } } },
  "hover-text-from-glass": { ...glass(), states: { hover: { effects: [{ type: "backdrop-blur", radius: [0, 8] }] } } },
};

function design(assetId) {
  const nodes = Object.entries(cells).flatMap(([id, props], i) => {
    const place = { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP) };
    const [ground, parent] = [id.replace("hover-", "").split("-")[0], `${id}-ground`];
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
      { id, kind: "rectangle", parent, props },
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
    // The lines of text beside a pane alone have 3.6 % of their pixels off.
    return /glass|clear|splayed|smooth/.test(id) ? { off: 0.22, mean: 11 } : { off: 0.07, mean: 8 };
  },
});
console.log("ok - glass and growing blurs are near to the PNG in the preview");
