// Paints, outlines and shadows of texts and painted strokes (Task 65, P3) in all three pictures
// (`pictures.mjs`). SVG files leave out the shadows of a text and the strokes of a box.
import assert from "node:assert/strict";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [4, 190, 84, 14];
const dusk = { type: "linear", angle: 90, stops: [[0, "#7a2ad0"], [1, "#ff7a18"]] };
const wheel = { type: "conic", stops: [[0, "#ff2d55"], [0.33, "#ffcc00"], [0.66, "#34c759"], [1, "#ff2d55"]] };
const diamond = { type: "diamond", stops: [[0, "#ff2d55"], [1, "#13182a"]] };
const soft = [{ y: 5, blur: 8, color: "#13182a99" }];
const hard = [{ x: 2, y: 2, color: "#ff0000" }, { x: 4, y: 4, color: "#0000ff80" }];

const texts = (assetId) => ({
  gradient: { fill: dusk, textDecoration: "underline" },
  conic: { fill: wheel },
  diamond: { fill: diamond, stroke: { color: "#ffcc00", width: 2 } },
  image: { fill: { type: "image", assetId, fit: "tile", scale: 0.6 } },
  outside: { fill: "#ffffff", stroke: { color: "#1f2a44", width: 3 } },
  center: { fill: "#ffd34d", stroke: { color: "#1f2a44", width: 2, align: "center" } },
  inside: { fill: "#ffd34d", stroke: { color: "#1f2a44", align: "inside" } },
  painted: { fill: "#ffffff", stroke: { color: dusk, width: 3 } },
  glass: { fill: "#1f2a4440", stroke: { color: "#e11d48", width: 3 } },
  hollow: { fill: "#0000", stroke: { color: dusk, width: 2 } },
  faint: { fill: "#ffffff", stroke: { color: "#1f2a4480", width: 6 } },
  group: { fill: dusk, opacity: 0.5, stroke: { color: "#1f2a44", width: 2 } },
  lines: { fill: "#ffffff", text: "Tight gjy\nTwo Åç", lineHeight: 31, stroke: { color: "#1f2a44", width: 4 } },
  "shadow-soft": { fill: "#1f2a44", shadow: soft },
  "shadow-hard": { fill: "#ffffff", shadow: hard, stroke: { color: "#1f2a44" }, textDecoration: "underline" },
});
const strokes = (assetId) => ({
  ring: { color: dusk, width: 5 },
  "ring-outside": { color: wheel, width: [9, 3, 1, 5], align: "outside" },
  "ring-center": { color: diamond, width: 6, align: "center" },
  "ring-dash": { color: dusk, width: 4, align: "center", dash: [12, 7] },
  "ring-image": { color: { type: "image", assetId }, width: 8 },
  "ring-smooth": { color: dusk, width: 8 },
});
// A PNG at 2x has the baselines of a real 2x screen, and a browser that only emulates one keeps those
// of 1x: line heights at which both are the same.
const TYPE = { text: "Hamburg gyÅ", fontId: "font_bundled", fontSize: 30, lineHeight: 43, textWrap: "nowrap" };

function design(assetId) {
  const text = (id, props) => ({ id, kind: "text", props: { ...TYPE, ...props } });
  const box = (id, props) => ({ id, kind: "rectangle", props: { radius: [18, 18, 4, 18], ...props } });
  const { painted, "shadow-hard": both } = texts(assetId);
  const { ring, "ring-dash": dash } = strokes(assetId);
  const nodes = [
    ...Object.entries(texts(assetId)).map(([id, props]) => text(id, props)),
    ...Object.entries(strokes(assetId)).map(([id, stroke]) =>
      box(id, { stroke, ...(id === "ring-smooth" && { radius: 22, cornerSmoothing: 0.8 }) })),
    // At rest one color; what the pointer brings is nowhere else in the frame.
    text("hover-painted", { fill: "#1f2a44", states: { hover: painted } }),
    text("hover-inside", { ...painted, states: { hover: { fill: dusk, stroke: { color: "#13182a", align: "inside" } } } }),
    text("hover-shadow", { fill: "#1f2a44", shadow: soft, states: { hover: { shadow: both.shadow } } }),
    text("hover-nothing", { ...both, textDecoration: "none", states: { hover: { fill: "#1f2a44", stroke: [], shadow: [] } } }),
    box("hover-ring", { stroke: { color: "#cbd5e1", width: 3 }, states: { hover: { stroke: [ring, { ...dash, width: 1 }] } } }),
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    const { width, height, ...props } = node.props;
    return { ...node, props: { ...props, x, y, width: WIDTH, height: HEIGHT } };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

/** A text is read, selected and measured as one without any of this. */
async function inspect(page) {
  const found = await page.evaluate(() => {
    const of = (id) => document.querySelector(`[data-oc-id="${id}"]`);
    const selected = (id) => {
      const range = document.createRange();
      range.selectNodeContents(of(id));
      const selection = getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      const text = selection.toString().trim();
      selection.removeAllRanges();
      return text;
    };
    const widths = (id) => [...of(id).querySelectorAll("text")].map((text) => text.getComputedTextLength());
    return ["hover-painted", "hollow", "shadow-hard"].map((id) => [selected(id), widths(id)]);
  });
  const [[, width]] = found;
  for (const one of found) assert.deepEqual(one, ["Hamburg gyÅ", width]);
}

await comparePictures({
  name: "text-looks",
  design,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_STROKE_NOT_EXPORTED", "SVG_SHADOW_NOT_EXPORTED", "SVG_PAINT_APPROXIMATED"],
  allowed: (picture, id) => {
    if (picture === "svg" && /shadow|ring|nothing/.test(id)) return { off: 1, mean: 255 };
    // Chromium's glyphs differ at their edges: plain text is off by 3.6 % and 2.4 on average.
    return id.includes("ring") ? { off: 0.01, mean: 1 } : { off: 0.1, mean: 7 };
  },
  inspect,
});
console.log("ok - texts and strokes look alike in the PNG, the SVG file and the preview");
