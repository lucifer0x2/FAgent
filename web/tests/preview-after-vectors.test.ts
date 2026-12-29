// Joined shapes, tapered strokes and text along a path in the HTML preview, without a browser:
// `after-vectors-smoke.mjs` compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneVector } from "../../renderer/types.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { shapeMarkup } from "../src/preview/joined.ts";
import { madePictures, needsPictures } from "../src/preview/made.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { textPathMarkup } from "../src/preview/textPath.ts";
import { vectorDeclarations } from "../src/preview/vectorPaint.ts";

const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "vector", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "transparent", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const icon = (vector: Partial<SceneVector>) =>
  node({ vector: { viewBox: [0, 0, 24, 24], parts: [{ d: "M0 0h9" }], ...vector } });
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;
const none = { paints: [], nodes: [] };

test("each entry of a shape is drawn into a mask by its operation", () => {
  const vector = icon({
    parts: [
      { d: "A" },
      { d: "B", op: "subtract" },
      { d: "C", op: "intersect", fillRule: "evenodd" },
      { d: "D", op: "exclude" },
      { d: "E", op: "union" },
    ],
  }).vector!;
  const area = { x: 0, y: 0, width: 24, height: 24 };
  const { url, masks } = shapeMarkup(vector, area, "s");
  assert.equal(url, 'url("#s-1")');
  assert.deepEqual(masks.map(({ attributes }) => attributes.id), ["s-0", "s-1"]);
  const looks = (k: number) =>
    masks[k].children!.map(({ tag, attributes: { d, fill, mask, style } }) => [tag, d, fill, mask ?? style]);
  assert.deepEqual(looks(0), [
    ["rect", undefined, "#000", undefined],
    ["path", "A", "#fff", undefined],
    ["path", "B", "#000", undefined],
  ]);
  assert.deepEqual(looks(1), [
    ["rect", undefined, "#000", undefined],
    ["path", "C", "#fff", 'url("#s-0")'],
    ["path", "D", "#fff", "mix-blend-mode:difference"],
    ["path", "E", "#fff", undefined],
  ]);
  assert.equal(masks[1].children![1].attributes["fill-rule"], "evenodd");
});

test("a shape has the vector's fills once, however many entries it has", () => {
  const parts = [{ d: "A" }, { d: "B", op: "exclude" as const }];
  const { svg, parts: painted, over } = vectorDeclarations(
    icon({ parts, fill: "#f00", extraFills: [{ type: "solid", color: "#0f0" } as never] }).vector!,
    [],
    1,
  );
  assert.equal(svg.fill, "#f00");
  assert.equal(painted.length, 1);
  assert.equal(painted[0].fill, "inherit");
  assert.equal(over[0].length, 2);
});

const line = (stroke: object) => icon({ stroke: { color: "#00f", width: 4, ...stroke } as never });

test("the outline of a taper is filled in place of its stroke", () => {
  const taper = line({ taper: [1, 0] });
  assert.equal(needsPictures(scene(taper)), true);
  assert.equal(needsPictures(scene(line({}))), false);
  const made = madePictures([
    { scene: scene(taper), pictures: { ...none, outlines: [{ nodeId: "n", parts: ["ONE"] }] } },
  ]);
  const cast = { filters: [], layers: 1 };
  const all = vectorDeclarations(taper.vector!, [], 0, cast, made.tapers(taper));
  assert.equal(all.parts[0].stroke, "none");
  const [own, outline] = all.over[0];
  assert.equal(own.stroke, "none");
  assert.deepEqual(outline, { display: "inline", fill: "#00f", "fill-opacity": "1" });
  assert.deepEqual(all.copies.map(({ fill, stroke }) => [fill, stroke]), [["none", "none"], ["#000", undefined]]);
});

test("a state shows its own outline, or the stroke when that is even", () => {
  const [rest, hover, focus] = [line({ taper: [1, 0] }), line({ taper: [1, 0.5] }), line({})];
  const image = Object.assign(() => undefined, {
    made: madePictures([
      { scene: scene(rest), pictures: { ...none, outlines: [{ nodeId: "n", parts: ["ONE"] }] } },
      { scene: scene(hover), pictures: { ...none, outlines: [{ nodeId: "n", parts: ["TWO"] }] } },
    ]),
  });
  const states = { hover: scene(hover), focus: scene(focus) };
  const { css } = stateStyles(scene(rest), states, image, undefined, dressedNodes(scene(rest)));
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-part-0-2\{display:inline !important;fill:#00f/);
  assert.match(css, /:focus[^{]*>\.oc-box>\.oc-vector>\.oc-part-0-0\{stroke:#00f !important/);
});

test("a text path is placed as its view box says", () => {
  const bounds = { x: 0, y: 0, width: 1, height: 1 };
  const text = (textPath: object) =>
    node({ kind: "text", textPath: { path: "M0 0h9", offset: 3.5, bounds, ...textPath } });
  assert.equal(textPathMarkup(node({ kind: "text" }), "w"), undefined);
  const { defs, attributes } = textPathMarkup(text({}), "w")!;
  assert.deepEqual(defs.children![0].attributes, { id: "w", d: "M0 0h9" });
  assert.deepEqual(attributes, { href: "#w", startOffset: "3.5" });
  // 100 × 50 px hold 10 × 10 units five times as large, 25 px from the left.
  const placed = textPathMarkup(text({ viewBox: [2, 0, 10, 10] }), "w")!;
  assert.equal(placed.defs.children![0].attributes.transform, "matrix(5 0 0 5 15 0)");
});
