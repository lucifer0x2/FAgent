// Masks (Task 65, P7) in all three pictures (`pictures.mjs`): a paint a layer is seen through, and
// every kind of node that masks its siblings, by its alpha and by its luminance.
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [7, 120, 90, 12];
const sky = { type: "linear", angle: 120, stops: [[0, "#ffd36b"], [0.45, "#e0567a"], [1, "#1d3f8f"]] };
const fade = { type: "linear", angle: 180, stops: [[0, "#0000"], [0.3, "#000"], [0.7, "#000"], [1, "#0000"]] };
const across = { type: "linear", angle: 90, stops: [[0, "#000"], [0.5, "#ffd08080"], [1, "#fff"]] };
const ring = [[0, "#000000c0"], [0.5, "#0000"], [1, "#000"]];
const wide = { x: 0, y: 0, width: WIDTH, height: HEIGHT };
const ink = { x: 20, y: 14, width: 80, height: 62 };
const words = (props) => ["text", { fontId: "font_bundled", fontSize: 13, lineHeight: 18, fill: "#13182a", ...props }];

/** Cards with a border and a line of text, some of them over the edges. */
const list = [0, 1, 2].map((i) => ["frame", { x: 6, y: -8 + 34 * i, width: 130, height: 30, fill: "#ffffff", radius: 7 }, [
  ["rectangle", { x: 6, y: 6, width: 18, height: 18, radius: 6, fill: ["#ff2d55", "#34c759", "#ffcc00"][i] }],
  words({ x: 32, y: 6, width: 90, height: 18, text: "Swim lane" }),
]]);
const layer = (mask, more = {}) => [["frame", { ...ink, clip: true, radius: 12, fill: "#ffffffb0", mask, ...more }, list]];
const icon = { viewBox: [24, 24], path: [
  { d: "M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z", fill: "#f2b84b" }, { d: "M4 21h16v2h-16z", fill: "#8fd0ff" }] };

/** The nodes that mask, each by its alpha and by its luminance. */
const masks = (assetId) => ({
  box: ["rectangle", { ...ink, fill: "#c0e0ff", radius: [30, 4, 30, 4] }],
  smooth: ["rectangle", { ...ink, fill: ["#4080c0", "#ffffff40"], radius: 24, cornerSmoothing: 0.8 }],
  gradient: ["rectangle", { ...ink, fill: across }],
  text: words({ x: 2, y: 16, width: 116, height: 54, text: "MASK", fontSize: 40, lineHeight: 54, fill: "#ffc864" }),
  dressed: words({ x: 2, y: 16, width: 116, height: 54, text: "MASK", fontSize: 38, lineHeight: 54, fill: across, stroke: { color: "#ff8040", width: 3 } }),
  icon: ["vector", { x: 20, y: 5, width: 80, height: 80, ...icon }],
  image: ["image", { ...ink, assetId, fit: "cover", radius: 16 }],
  group: ["frame", { ...ink, clip: true, radius: 14, fill: "#ffffff70", stroke: { color: "#ffffff", width: 3 } }, [
    ["rectangle", { x: -10, y: 20, width: 60, height: 60, radius: 24, fill: "#ff8040" }],
    ["image", { x: 50, y: 4, width: 26, height: 26, assetId, fit: "fit" }],
  ]],
  soft: ["rectangle", { x: 34, y: 26, width: 52, height: 38, radius: 14, fill: "#fff0c0", effects: [{ type: "blur", radius: 6 }] }],
  faint: ["rectangle", { ...ink, fill: "#ffe0c0", opacity: 0.45, mask: fade }],
  // What the other packages draw: a shadow of paths, paints that are pictures, and effects on pixels.
  shaded: ["vector", { x: 20, y: 5, width: 80, height: 80, viewBox: [24, 24], path: icon.path[0].d, fill: "none",
    stroke: { color: across, width: 4 }, shadow: [{ x: 5, y: 5, blur: 6, color: "#a0ffa0" }] }],
  noise: ["rectangle", { ...ink, fill: { type: "noise", size: 6, colors: ["#ffffff", "#4080c0"] } }],
  mesh: ["rectangle", { ...ink, radius: 20, fill: { type: "mesh", points: [[0, 0, "#fff"], [1, 0, "#4080c080"], [0, 1, "#ff8040"]] } }],
  rough: ["rectangle", { ...ink, fill: "#c0e0ff", effects: [{ type: "texture", size: 12, radius: 6 }] }],
  dots: ["frame", { ...ink, clip: true, fill: across, opacity: 0.8, effects: [{ type: "halftone", size: 8 }] }, [
    ["rectangle", { x: 30, y: 10, width: 40, height: 40, radius: 20, fill: "#ff8040" }],
  ]],
  // What blends meets its group: a turned node is one, a frame that clips is none.
  "blend-turned": ["frame", { ...ink, fill: "#000000", clip: false }, [
    ["rectangle", { x: 0, y: 0, width: 80, height: 62, fill: "#a0a0a0" }],
    ["group", { x: 14, y: 12, width: 52, height: 38, rotate: 15 }, [["rectangle", { x: 0, y: 0, width: 52, height: 38, fill: "#808080", blendMode: "multiply" }]]],
    ["rectangle", { x: 4, y: 40, width: 30, height: 18, rotate: 20, fill: ["#ffffffc0", { type: "solid", color: "#808080", blendMode: "multiply" }] }],
  ]],
  "blend-clipped": ["frame", { ...ink, fill: "#a0a0a0", radius: 20, stroke: { color: "#ffffff", width: 3 } }, [
    ["rectangle", { x: -10, y: 8, width: 60, height: 40, fill: "#808080", blendMode: "multiply" }],
    ["frame", { x: 30, y: 20, width: 70, height: 60, radius: 16, fill: "#ffffff40" }, [
      ["rectangle", { x: 4, y: 4, width: 20, height: 20, fill: "#ffffff" }],
      ["rectangle", { x: -8, y: 10, width: 60, height: 18, fill: "#606060", blendMode: "multiply", mask: across }],
      ["rectangle", { x: 24, y: 0, width: 60, height: 60, fill: ["#40ffffff", { type: "solid", color: "#909090", blendMode: "screen" }] }],
    ]],
  ]],
  "blend-faint": ["frame", { ...ink, fill: "#a0a0a0", opacity: 0.7, radius: 20 }, [
    ["rectangle", { x: -10, y: 8, width: 60, height: 70, fill: "#808080", blendMode: "multiply" }],
    ["rectangle", { x: 50, y: 30, width: 60, height: 70, fill: "#ffffff" }],
  ]],
  nested: ["frame", { ...ink, fill: "#0000" }, [
    ["rectangle", { x: 0, y: 0, width: 56, height: 56, radius: 28, fill: "#fff", isMask: true }],
    ["rectangle", { x: 0, y: 0, width: 80, height: 62, fill: across }],
  ]],
});

const cells = (assetId) => ({
  "paint-solid": layer("#0000ff80"),
  "paint-fade": layer(fade),
  "paint-radial": layer({ type: "radial", center: [0.4, 0.5], radius: [40, 26], stops: ring }),
  "paint-conic": layer({ type: "conic", stops: ring }),
  "paint-diamond": layer({ type: "diamond", stops: ring }),
  "paint-image": layer({ type: "image", assetId, fit: "fit" }),
  "paint-half": layer({ type: "image", assetId, fit: "contain", opacity: 0.6 }),
  "paint-tiles": layer({ type: "image", assetId, fit: "tile" }),
  "paint-group": layer(fade, { opacity: 0.7, blendMode: "multiply", effects: [{ type: "blur", radius: 1.5 }] }),
  "paint-text": [words({ x: 4, y: 20, width: 112, height: 50, text: "Fade", fontSize: 44, lineHeight: 50, fill: "#13182a", mask: { ...fade, angle: 90 } })],
  "paint-rough": layer(fade, { opacity: 0.8, effects: [{ type: "blur", radius: 1 }, { type: "texture", size: 8, radius: 4 }] }),
  "paint-icon": [["vector", { x: 20, y: 5, width: 80, height: 80, ...icon, mask: fade }]],
  ...Object.fromEntries(Object.entries(masks(assetId)).flatMap(([name, [kind, props, children]]) =>
    ["alpha", "luminance"].map((isMask) => [`${isMask}-${name}`, [[kind, { ...props, isMask }, children], ...list]]))),
  // Only up to the next one, in the clip of the cell, and with things that need their group.
  "run-two": [
    ["rectangle", { x: 6, y: 6, width: 50, height: 78, fill: "#fff", isMask: true }], ...list,
    ["rectangle", { x: 64, y: 6, width: 50, height: 78, radius: 25, fill: "#fff", isMask: true }], ["rectangle", { ...wide, fill: "#35c2a0" }],
  ],
  "run-hidden": [
    ["rectangle", { ...ink, fill: "#fff", isMask: true, visible: false }], ...list,
  ],
  "run-blend": [
    ["rectangle", { ...ink, fill: "#fff", radius: 20, isMask: true }], ...list,
    ["rectangle", { x: 30, y: 10, width: 60, height: 40, fill: "#38c5b0", blendMode: "multiply" }],
  ],
  "run-bar": [
    ["rectangle", { ...ink, fill: "#fff", radius: 20, isMask: true }], ...list,
    ["frame", { x: 0, y: 36, width: 120, height: 28, fill: "#ffffff50", effects: [{ type: "backdrop-blur", radius: 4 }] }],
  ],
});

/** Seen through a mask, and repeated with one in it; `id` is that of the cell. */
const made = (assetId, id) => [
  ["rectangle", { ...ink, fill: "#ffe0c0", radius: 30, isMask: "luminance" }],
  ["frame", { x: 0, y: 0, width: 16, height: 16, fill: "#ffcc00", opacity: 0 }, [
    ["rectangle", { x: 2, y: 2, width: 12, height: 12, radius: 6, fill: "#fff", isMask: true }],
    ["rectangle", { x: 0, y: 0, width: 16, height: 16, fill: "#13182a" }],
  ]],
  ["rectangle", { x: 0, y: 0, width: 60, height: 90, fill: { type: "pattern", nodeId: `${id}-2` } }],
  ["image", { x: 60, y: 0, width: 60, height: 46, assetId, fit: "cover", adjust: { saturation: 1, exposure: 0.3 } }],
  ["vector", { x: 52, y: 34, width: 48, height: 48, ...icon, shadow: [{ x: 4, y: 4, blur: 4, color: "#d62456" }] }],
];

const hovered = {
  "hover-masked": { mask: fade, fill: "#e0567a", states: { hover: { fill: "#35c2a0", radius: 30, opacity: 0.8 } } },
};

function design(assetId) {
  const nodes = [];
  const place = () => {
    const i = nodes.filter((node) => !node.parent).length;
    return { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP), width: WIDTH, height: HEIGHT };
  };
  const free = { layout: { mode: "free" } };
  const add = (parent, list) =>
    list.forEach(([kind, props, children], i) => {
      const id = `${parent}-${i}`;
      nodes.push({ id, kind, parent, props: { ...props, ...(kind === "frame" && free) } });
      if (children) add(id, children);
    });
  const all = { ...cells(assetId), "run-made": made(assetId, "run-made") };
  for (const [id, list] of Object.entries(all)) {
    nodes.push({ id, kind: "frame", props: { ...place(), ...free, radius: 8 } });
    add(id, [["rectangle", { ...wide, fill: sky }], ...list]);
  }
  for (const [id, props] of Object.entries(hovered))
    nodes.push({ id, kind: "rectangle", props: { ...place(), radius: 8, ...props } });
  const rows = Math.ceil(nodes.filter((node) => !node.parent).length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

await comparePictures({
  name: "mask",
  design,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_STROKE_NOT_EXPORTED", "SVG_PAINT_APPROXIMATED", "SVG_EFFECT_NOT_EXPORTED"],
  allowed: (picture, id) => {
    // SVG files have no strokes of boxes and no backdrops.
    if (picture === "svg" && (/-(group|clipped)$/.test(id) || id === "run-bar")) return { off: 0.13, mean: 8 };
    // Chromium's glyphs differ at their edges, and here everything is seen through some.
    if (/-(text|dressed|hidden)$/.test(id)) return { off: 0.055, mean: 4.5 };
    // No halftones in SVG files, and a texture takes the nearest pixel in Chromium.
    if (picture === "svg" && id.endsWith("-dots")) return { off: 0.35, mean: 40 };
    if (id.endsWith("-rough")) return { off: 0.04, mean: 2.5 };
    if (id.endsWith("-shaded")) return { off: 0.03, mean: 2.5 };
    if (id === "paint-tiles") return { off: 0.035, mean: 2 };
    return { off: 0.025, mean: 2 };
  },
});
console.log("ok - masks look alike in the PNG, the SVG file and the preview");
