// Adjusted images (Task 65, P7) in all three pictures (`pictures.mjs`): every slider at -1, -0.5, 0.5
// and 1, and an adjusted image wherever one can be. Vello has the pixels changed before it draws them, a
// browser gets the same curves and matrix as a filter.
import { encodePNG } from "../../spikes/native-paint-parity/png.mjs";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [4, 120, 90, 10];
const SLIDERS = ["exposure", "contrast", "saturation", "temperature", "tint", "highlights", "shadows"];

/** Like a photo: an evening sky with a sun over hills and water, some grain, and a corner that lets through. */
export function scenery(width = 240, height = 180) {
  const data = Buffer.alloc(width * height * 4);
  const mix = (a, b, t) => a.map((v, k) => v + (b[k] - v) * Math.min(1, Math.max(0, t)));
  let seed = 7;
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const [u, v] = [x / width, y / height];
      let color = mix([38, 62, 120], [250, 176, 120], v * 1.7);
      const sun = Math.hypot((u - 0.68) * 1.33, v - 0.34);
      color = mix([255, 246, 214], color, (sun - 0.05) * 9);
      const hill = 0.55 + 0.07 * Math.sin(u * 7) + 0.03 * Math.sin(u * 23);
      if (v > hill) color = mix([70, 96, 52], [18, 30, 24], (v - hill) * 5);
      if (v > 0.8) color = mix([44, 88, 110], [200, 150, 120], 0.5 + 0.5 * Math.sin(v * 160 + 4 * Math.sin(u * 9)));
      if (u < 0.2 && v > 0.62 && v < 0.78) color = [196, 40, 44];
      if (u > 0.3 && u < 0.42 && v > 0.64 && v < 0.78) color = [240, 240, 236];
      seed = (seed * 1103515245 + 12345) % 2 ** 31;
      const grain = (seed / 2 ** 31 - 0.5) * 9;
      const alpha = 1 - Math.min(1, Math.max(0, (u - 0.8) * 5)) * Math.min(1, Math.max(0, (v - 0.75) * 4));
      data.set([...color.map((c) => Math.min(255, Math.max(0, Math.round(c + grain)))), Math.round(alpha * 255)], (y * width + x) * 4);
    }
  return encodePNG({ width, height, data });
}

const mixed = { exposure: 0.25, contrast: 0.3, saturation: 0.5, temperature: 0.4, tint: -0.2, highlights: -0.6, shadows: 0.5 };
const fill = (assetId, more = {}) => ({ type: "image", assetId, adjust: mixed, ...more });

function design(assetId) {
  const nodes = [];
  const add = (id, kind, props) => {
    const i = nodes.length;
    const place = { x: GAP + (i % COLUMNS) * (WIDTH + GAP), y: GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP), width: WIDTH, height: HEIGHT };
    nodes.push({ id, kind, props: { ...place, ...props } });
  };
  for (const slider of SLIDERS)
    for (const value of [-1, -0.5, 0.5, 1])
      add(`${slider}_${value}`.replace(".", "_"), "image", { assetId, fit: "fit", adjust: { [slider]: value } });
  add("none", "image", { assetId, fit: "fit", adjust: { exposure: 0 } });
  add("mixed", "image", { assetId, fit: "fit", adjust: mixed });
  add("crop", "image", { assetId, fit: "cover", crop: { x: 0.1, y: 0.2, width: 0.5, height: 0.6 }, radius: 20, adjust: mixed });
  add("fill", "rectangle", { fill: fill(assetId), radius: 16 });
  add("list", "rectangle", { fill: ["#ffffff", fill(assetId, { opacity: 0.6 }), "#ff2d5530"] });
  add("tiles", "rectangle", { fill: fill(assetId, { fit: "tile", scale: 0.25 }) });
  add("icon", "vector", { viewBox: [24, 24], path: "M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z", fill: fill(assetId) });
  add("line", "vector", { viewBox: [24, 24], path: "M3 21C3 3 21 21 21 3", stroke: { color: fill(assetId), width: 4 } });
  add("text", "text", { text: "Sun", fontId: "font_bundled", fontSize: 60, lineHeight: 80, fill: fill(assetId) });
  add("hover-fill", "rectangle", { fill: "#35c2a0", states: { hover: { fill: fill(assetId, { adjust: { saturation: -1 } }) } } });
  add("hover-other", "rectangle", { fill: fill(assetId), states: { hover: { fill: { type: "image", assetId } } } });
  const rows = Math.ceil(nodes.length / COLUMNS);
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

if (import.meta.filename === process.argv[1]) {
  await comparePictures({
    name: "adjust",
    design,
    image: scenery(),
    codes: ["SVG_TEXT_NOT_OUTLINED"],
    allowed: (picture, id) => {
      // A pixel of the image is one of the picture here, and nothing but the filter is between them. Opaque
      // ones are 2 of 255 apart at most, a few of the translucent ones 3.
      const [slider] = id.split("_");
      if (SLIDERS.includes(slider) || ["none", "mixed"].includes(id)) return { off: 0, mean: 1, largest: 3 };
      // Scaled before it is adjusted, or with edges of glyphs.
      return { off: 0.035, mean: 2.5 };
    },
  });
  console.log("ok - adjusted images look alike in the PNG, the SVG file and the preview");
}
