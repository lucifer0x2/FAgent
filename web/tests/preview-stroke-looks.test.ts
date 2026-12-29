// Painted strokes and shadows of vectors in the HTML preview, without a browser: `test:paints` compares
// the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneVector } from "../../renderer/types.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { filterMarkup } from "../src/preview/shadowFilter.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { fillServers, vectorDeclarations } from "../src/preview/vectorPaint.ts";

const none = () => undefined;
const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "rectangle", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "#111111", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;
const sweep = { type: "linear", angle: 90, stops: [[0, "#f00"], [1, "#00f"]] } as Extract<
  NonNullable<SceneVector["fill"]>, { type: string }
>;
const shadow = { x: 2, y: 4, blur: 6, spread: 0, color: "#0008", inset: false };
const icon = (vector: Partial<SceneVector>) =>
  node({
    kind: "vector",
    fill: "transparent",
    vector: { viewBox: [0, 0, 25, 25], parts: [{ d: "M0 0h9" }], ...vector },
  });

test("a painted stroke of a vector is a server, and a part may have a color", () => {
  const vector = icon({
    stroke: { color: sweep, width: 2, cap: "butt", join: "miter", dash: [4, 2] },
    parts: [{ d: "M0 0h9" }, { d: "M0 0h9", stroke: { color: "#0f0", dash: [1, 3] } }],
  });
  const servers = fillServers(scene(vector)).get("n")!;
  const [first, second] = vectorDeclarations(vector.vector!, servers).parts;
  assert.equal(first.stroke, `url("#${servers[0].id}")`);
  assert.equal(first["stroke-dasharray"], "4px 2px");
  assert.deepEqual([second.stroke, second["stroke-dasharray"]], ["#0f0", "1px 3px"]);
  // From a paint to a color.
  const hover = structuredClone(vector);
  hover.vector!.stroke!.color = "#123456";
  const { css } = stateStyles(scene(vector), { hover: scene(hover) }, none);
  assert.match(css, /\.oc-part-0\{stroke:#123456 !important\}/);
  assert.doesNotMatch(css, /oc-part-1|oc-cast/);
});

test("a shadow is a filter over black copies of what is painted", () => {
  const parts: SceneVector["parts"] = [
    { d: "M0 0h9", opacity: 0.4 },
    { d: "M0 0h9", fill: "#ff000000", stroke: { color: "#00f8", width: 3, dash: [2, 2] } },
    { d: "M0 0h9", fill: "none" },
    { d: "M0 0h9", opacity: 0 },
  ];
  const cast = icon({ fill: "#fff4", parts, shadow: [shadow] });
  const { casts } = dressedNodes(scene(cast));
  const layers = casts.get("n")!;
  const look = vectorDeclarations(cast.vector!, [], 0, layers);
  const plain = { display: "inline", "mix-blend-mode": "normal" };
  assert.deepEqual(look.casts, [{ ...plain, filter: 'url("#oc-shadow-0-0")' }]);
  assert.deepEqual(look.copies.map((copy) => [copy.fill, copy.stroke, copy["fill-opacity"]]), [
    ["#000", "none", undefined], ["none", "#000", undefined],
    ["none", "none", undefined], ["none", "none", undefined],
  ]);
  assert.equal(look.copies[1]["stroke-dasharray"], "2px 2px");
  // A px is half a unit of its view box here.
  const area = { x: 0, y: 0, width: 9, height: 9 };
  const [blur, offset] = filterMarkup(layers.filters[0], area, 0.5).children!;
  assert.deepEqual([blur.attributes.stdDeviation, offset.attributes.dx, offset.attributes.dy], [1.5, 1, 2]);
});

test("a state changes the shadow of a vector, and a vector without any has no copies", () => {
  const rest = icon({});
  assert.equal(dressedNodes(scene(rest)).casts.size, 0);
  const other = icon({ shadow: [{ ...shadow, y: 9 }] });
  const cast = icon({ shadow: [shadow], fill: "#00000000" });
  const { css, dressed } = stateStyles(scene(rest), { hover: scene(cast), focus: scene(other) }, none);
  assert.equal(dressed.casts.get("n")!.filters.length, 2);
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-cast-0\{display:inline !important;filter:url\("#oc-shadow-0-0"\)/);
  assert.match(css, /:hover>.*\.oc-copy-0\{fill:none !important\}/);
  assert.match(css, /:focus-visible>.*\.oc-cast-0\{display:inline !important;filter:url\("#oc-shadow-0-1"\)/);
});

test("a shadow of a vector that blends is an element of its own, over all fills of a part", () => {
  const low = { ...shadow, y: 9, blendMode: "multiply" as const };
  const extraFills = [{ type: "solid" as const, color: "#0f0" }];
  const cast = icon({ fill: "#0000", extraFills, shadow: [shadow, low] });
  const { casts, extraFills: counts } = dressedNodes(scene(cast));
  const look = vectorDeclarations(cast.vector!, [], counts.get("n"), casts.get("n"));
  assert.deepEqual(look.casts, [
    { display: "inline", filter: 'url("#oc-shadow-0-0")', "mix-blend-mode": "multiply" },
    { display: "inline", filter: 'url("#oc-shadow-0-1")', "mix-blend-mode": "normal" },
  ]);
  assert.equal(look.copies[0].fill, "#000");
});
