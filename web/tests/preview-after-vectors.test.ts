// Joined shapes and tapered strokes in the HTML preview, without a browser: `after-vectors-smoke.mjs`
// compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneVector } from "../../renderer/types.ts";
import { shapeMarkup } from "../src/preview/joined.ts";
import { madePictures, needsPictures } from "../src/preview/made.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { vectorDeclarations } from "../src/preview/vectorPaint.ts";

const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "vector", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "transparent", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const icon = (vector: Partial<SceneVector>) =>
  node({ vector: { viewBox: [0, 0, 24, 24], parts: [{ d: "M0 0h9" }], ...vector } });
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;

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

test("a shape has the vector's fill once, however many entries it has", () => {
  const parts = [{ d: "A" }, { d: "B", op: "exclude" as const }];
  const { svg, parts: painted, over } = vectorDeclarations(icon({ parts, fill: "#f00" }).vector!);
  assert.equal(svg.fill, "#f00");
  assert.equal(painted.length, 1);
  assert.equal(painted[0].fill, "inherit");
  assert.deepEqual(over, [[]]);
});

const line = (stroke: object) => icon({ stroke: { color: "#00f", width: 4, ...stroke } as never });

test("the outline of a taper is filled in place of its stroke", () => {
  const taper = line({ taper: [1, 0] });
  assert.equal(needsPictures(scene(taper)), true);
  assert.equal(needsPictures(scene(line({}))), false);
  const made = madePictures([
    { scene: scene(taper), pictures: { outlines: [{ nodeId: "n", parts: ["ONE"] }] } },
  ]);
  const all = vectorDeclarations(taper.vector!, [], made.tapers(taper));
  assert.equal(all.parts[0].stroke, "none");
  const [own, outline] = all.over[0];
  assert.equal(own.stroke, "none");
  assert.deepEqual(outline, { display: "inline", fill: "#00f", "fill-opacity": "1" });
});

test("a state shows its own outline, or the stroke when that is even", () => {
  const [rest, hover, focus] = [line({ taper: [1, 0] }), line({ taper: [1, 0.5] }), line({})];
  const [atRest, hovered] = [scene(rest), scene(hover)];
  const made = madePictures([
    { scene: atRest, pictures: { outlines: [{ nodeId: "n", parts: ["ONE"] }] } },
    { scene: hovered, pictures: { outlines: [{ nodeId: "n", parts: ["TWO"] }] } },
  ]);
  const { css } = stateStyles(atRest, { hover: hovered, focus: scene(focus) }, made);
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-part-0-2\{display:inline !important;fill:#00f/);
  assert.match(css, /:focus[^{]*>\.oc-box>\.oc-vector>\.oc-part-0-0\{[^}]*stroke:#00f !important/);
});

test("while two states hold, only the later one's stroke shows", () => {
  const [rest, hover, down] = [line({}), line({ taper: [1, 0] }), line({ taper: [0, 1] })];
  const [resting, hovered, pressed] = [rest, hover, down].map((one) => scene(one));
  const outline = (d: string) => ({ outlines: [{ nodeId: "n", parts: [d] }] });
  const made = madePictures([
    { scene: hovered, pictures: outline("ONE") },
    { scene: pressed, pictures: outline("TWO") },
  ]);
  const css = (states: object) => stateStyles(resting, states, made).css;
  const both = css({ hover: hovered, pressed });
  assert.match(both, /:active>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  assert.match(both, /:active>\.oc-box>\.oc-vector>\.oc-part-0-2\{display:inline !important/);
  // A solid one hides both outlines.
  const solid = css({ hover: hovered, pressed: scene(line({ color: "#0f0" })) });
  assert.match(solid, /:active>\.oc-box>\.oc-vector>\.oc-part-0-0\{[^}]*stroke:#0f0 !important/);
  assert.match(solid, /:active>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  // One that changes something else leaves the stroke of the other.
  const faint = css({ hover: hovered, pressed: scene({ ...rest, opacity: 0.5 }) });
  assert.doesNotMatch(faint, /:active>\.oc-box/);
});
