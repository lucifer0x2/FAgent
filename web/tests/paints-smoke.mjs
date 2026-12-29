// Every kind of paint (Task 65, P1) in all three pictures (`pictures.mjs`), for boxes and icons.
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [5, 120, 84, 12];

const two = [[0, "#ffffff"], [0.5, "#ff2d55"], [1, "#13182a"]];
const fade = [[0, "#7a2ad0"], [1, "#7a2ad000"]];
const palette = [[0, "#ff2d55"], [0.33, "#ffcc00"], [0.66, "#34c759"], [1, "#ff2d55"]];
const crop = { x: 0.25, y: 0.25, width: 0.5, height: 0.5 };
const paints = (assetId) => {
  const image = (more) => ({ type: "image", assetId, ...more });
  return {
    linear: { type: "linear", angle: 30, stops: two },
    handles: { type: "linear", from: [0.2, 0.1], to: [0.7, 0.9], stops: two },
    radial: { type: "radial", radius: [60, 20], angle: 35, stops: two },
    conic: { type: "conic", stops: palette },
    "conic-fade": { type: "conic", angle: -60, center: [0.3, 0.8], stops: fade },
    diamond: { type: "diamond", stops: two },
    "diamond-turned": { type: "diamond", center: [0.3, 0.35], radius: [60, 40], angle: 25, stops: two },
    "diamond-fade": { type: "diamond", stops: fade },
    cover: image({}),
    contain: image({ fit: "contain" }),
    fit: image({ fit: "fit" }),
    crop: image({ crop }),
    "crop-fit": image({ fit: "fit", crop }),
    tile: image({ fit: "tile" }),
    "tile-small": image({ fit: "tile", scale: 0.77 }),
  };
};
/** A ring over most of a 24 × 24 view box, and a square with a color of its own. */
const ICON = {
  viewBox: [24, 24],
  path: [
    { d: "M12 1a11 11 0 1 0 0 22a11 11 0 1 0 0-22zM12 7a5 5 0 1 1 0 10a5 5 0 1 1 0-10z", fillRule: "evenodd" },
    { d: "M10 10h4v4h-4z", fill: "#13182a" },
  ],
};

function design(assetId) {
  const all = Object.entries(paints(assetId));
  const nodes = [
    ...all.map(([id, fill]) => ({ id, kind: "rectangle", props: { fill, radius: [16, 16, 4, 16] } })),
    ...all.map(([id, fill]) => ({ id: `icon-${id}`, kind: "vector", props: { ...ICON, fill } })),
    // At rest a color; what the pointer brings is nowhere else in the frame.
    ...["conic", "tile"].flatMap((id) => {
      const states = { hover: { fill: paints(assetId)[id] } };
      return [
        { id: `hover-${id}`, kind: "rectangle", props: { fill: "#cbd5e1", states } },
        { id: `hover-icon-${id}`, kind: "vector", props: { ...ICON, fill: "#cbd5e1", states } },
      ];
    }),
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    return { ...node, props: { ...node.props, x, y, width: WIDTH, height: HEIGHT } };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  const size = [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)];
  return { nodes, size };
}

await comparePictures({
  name: "paints",
  design,
  codes: ["SVG_PAINT_APPROXIMATED"],
  // Vello blends the first and the last pixels of neighboring tiles, a browser ends each one.
  allowed: (_, id) => (id.includes("tile") ? { off: 0.1, mean: 6 } : { off: 0.02, mean: 3 }),
});
console.log("ok - every paint looks alike in the PNG, the SVG file and the preview");
