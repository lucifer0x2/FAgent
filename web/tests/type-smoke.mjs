// OpenType features, variation axes and every look of an underline (Task 65, P6) in all three
// pictures (`pictures.mjs`), and the glyphs as wide in the browser as in the layout.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { comparePictures } from "./pictures.mjs";

const [COLUMNS, WIDTH, HEIGHT, GAP] = [4, 210, 64, 14];
const noto = await readFile(new URL("../../renderer/fonts/NotoSans.ttf", import.meta.url));

/** Noto Sans with other tags, as `fixtures/fonts/patched.rs` has it. */
function patched(table, at, from, to) {
  const font = Buffer.from(noto);
  const records = Array.from({ length: font.readUInt16BE(4) }, (_, i) => 12 + 16 * i);
  const record = records.find((r) => font.toString("latin1", r, r + 4) === table);
  for (const place of at(font, font.readUInt32BE(record + 8)))
    if (font.toString("latin1", place, place + 4) === from) font.write(to, place, "latin1");
  assert.notDeepEqual(font, noto);
  return font;
}
/** Digits as wide as they look, unless `tnum` is on. */
const proportional = patched("GSUB", (font, gsub) => {
  const list = gsub + font.readUInt16BE(gsub + 6);
  return Array.from({ length: font.readUInt16BE(list) }, (_, i) => list + 2 + 6 * i);
}, "pnum", "calt");
/** The weight as an axis `GRAD`. */
const graded = patched("fvar", (font, fvar) => [fvar + font.readUInt16BE(fvar + 4)], "wght", "GRAD");

const fonts = [["digits", proportional], ["graded", graded]].map(([id, bytes]) => ({
  mediaType: "font/ttf", base64: bytes.toString("base64"),
  font: { id, family: id, weight: 400, style: "normal" },
}));

const digits = { fontId: "digits", text: "1,117.11\n8,880.88" };
const texts = {
  "digits-plain": digits,
  "digits-tnum": { ...digits, fontFeatures: { tnum: 1 } },
  "sets-plain": { text: "office 0123 agy" },
  "sets-ss03": { text: "office 0123 agy", fontFeatures: { ss03: 1, zero: 1, onum: 1 } },
  "liga-on": { text: "ffi fl office", letterSpacing: 1, fontFeatures: { liga: 1 } },
  "liga-off": { text: "ffi fl office", fontFeatures: { liga: 0 } },
  "axis-plain": { fontId: "graded", text: "Agency" },
  "axis-wdth": { fontId: "graded", text: "Agency", fontVariations: { wdth: 62.5 } },
  "axis-grad": { fontId: "graded", text: "Agency", fontVariations: { GRAD: 850 } },
  "axis-both": { fontId: "graded", text: "Agency", fontVariations: { GRAD: 850, wdth: 75 } },
  smcp: { text: "Small Caps", fontFeatures: { smcp: 1 }, textTransform: "none" },
};
const red = "#e11d48";
const lines = Object.fromEntries(
  ["solid", "double", "dotted", "dashed", "wavy"].flatMap((style) => {
    const look = (more) => ({ line: "underline", style, color: red, ...more });
    return [
      [`${style}`, { textDecoration: look({}) }],
      [`${style}-skip`, { textDecoration: look({ skipInk: true, thickness: 2 }) }],
      [`${style}-thick`, { fontSize: 32, textDecoration: look({ skipInk: true, thickness: 5, offset: 4 }) }],
      [`${style}-through`, { textDecoration: look({ line: "line-through", color: undefined, thickness: 3 }) }],
    ];
  }),
);
const sweep = { type: "linear", angle: 90, stops: [[0, "#7a2ad0"], [1, "#ff7a18"]] };
const mixed = {
  "gradient-wavy": { fill: sweep, textDecoration: { line: "underline", style: "wavy", thickness: 3 } },
  "outline-under": { fill: "#ffffff", stroke: { color: "#1f2a44", width: 3 }, textDecoration: { line: "underline", thickness: 6, color: red, offset: 1 } },
  "outline-set": { fontId: "graded", text: "Agency 1177", fill: "#ffffff", stroke: { color: "#1f2a44", width: 3 }, fontVariations: { wdth: 70, GRAD: 700 }, fontFeatures: { onum: 1 }, textDecoration: { line: "underline", style: "dotted", thickness: 5, offset: 5 } },
  "shadow-set": { fontId: "graded", text: "Agency 1177", fill: sweep, shadow: [{ x: 3, y: 4, blur: 2, color: "#13182acc" }], fontVariations: { wdth: 70 }, textDecoration: { line: "underline", style: "wavy", thickness: 3, color: red, skipInk: true } },
  "faint-dotted": { opacity: 0.5, textDecoration: { line: "underline", style: "dotted", thickness: 5, color: "#e11d4880", skipInk: true } },
};
/** Far under its box, in a frame of its own. */
const far = { fontSize: 16, lineHeight: 20, shadow: [{ x: 4, y: 3, blur: 1, color: "#13182acc" }], textDecoration: { line: "underline", style: "wavy", thickness: 2, offset: 36 } };
const TYPE = { text: "Typography jig", fontId: "font_bundled", fontSize: 24, lineHeight: 30, fill: "#1f2a44", textWrap: "nowrap" };

function design() {
  const text = (id, props) => ({ id, kind: "text", props: { ...TYPE, ...JSON.parse(JSON.stringify(props)) } });
  const nodes = [
    ...Object.entries({ ...texts, ...lines, ...mixed }).map(([id, props]) => text(id, props)),
    text("hover-line", { textDecoration: { line: "underline", style: "wavy", thickness: 2 }, states: { hover: { fill: red } } }),
    { id: "shadow-far", kind: "frame", props: { layout: { mode: "free" } } },
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    return { ...node, props: { ...node.props, x, y, width: WIDTH, height: HEIGHT } };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  nodes.push({ ...text("far", { ...far, x: 0, y: 0, width: WIDTH, height: 20 }), parent: "shadow-far" });
  return { nodes, size: [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)] };
}

/** The width of each line in the browser is the one that the layout measured. */
async function inspect(page, scene) {
  const widths = await page.evaluate(() =>
    Object.fromEntries([...document.querySelectorAll("[data-oc-id]")].map((node) => [
      node.dataset.ocId,
      [...node.querySelectorAll(":scope > .oc-box text")].map((text) => text.getComputedTextLength()),
    ])));
  let checked = 0;
  for (const { id, kind, lines } of scene.nodes.filter((node) => node.kind === "text")) {
    assert.equal(widths[id].length, lines.length, `${kind} ${id}`);
    lines.forEach((line, i) => {
      assert.ok(Math.abs(widths[id][i] - line.width) < 0.1, `${id}: ${widths[id][i]} and ${line.width}`);
      checked++;
    });
  }
  assert.ok(checked > 30);
  const [ones, eights] = widths["digits-tnum"];
  assert.ok(Math.abs(ones - eights) < 0.01 && widths["digits-plain"][0] < ones - 5);
}

await comparePictures({
  name: "type",
  design,
  fonts,
  codes: ["SVG_TEXT_NOT_OUTLINED", "SVG_SHADOW_NOT_EXPORTED"],
  // Chromium's glyphs differ at their edges: plain text is off by 3.6 % and 2.4 on average. An outline
  // has edges on both sides.
  allowed: (picture, id) => {
    if (picture === "svg" && id.includes("shadow")) return { off: 1, mean: 255 };
    return { off: 0.08, mean: id === "outline-under" ? 5.2 : 3.6 };
  },
  inspect,
});
console.log("ok - features, axes and underlines look alike in the PNG, the SVG file and the preview");
