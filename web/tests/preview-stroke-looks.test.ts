// Dash patterns with caps, painted strokes and shadows of vectors in the HTML preview, without a
// browser: `test:paints` compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneStroke, SceneVector } from "../../renderer/types.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { strokeDeclarations } from "../src/preview/paintStyle.ts";
import { filterMarkup } from "../src/preview/shadowFilter.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { ringMarkup, strokeRings } from "../src/preview/strokeRing.ts";
import { fillServers, vectorDeclarations } from "../src/preview/vectorPaint.ts";

const none = () => undefined;
const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "rectangle", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "#111111", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;
const stroke = (patch: Partial<SceneStroke> = {}): SceneStroke => ({
  color: ["#f00", "#f00", "#f00", "#f00"], width: [4, 4, 4, 4], align: "center", ...patch,
});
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

test("a dash that CSS cannot have is a path along the middle of the ring", () => {
  const border = strokeDeclarations(stroke({ dash: [4, 2] }), 0, node({}).bounds);
  assert.equal(border["border-style"], "dashed", "one pair stays a border");
  assert.equal(strokeRings(scene(node({ stroke: stroke({ dash: [4, 2] }) }))).size, 0);
  for (const more of [{ dashes: [4, 2, 1, 2] }, { cap: "round" as const }, { dashOffset: -3 }]) {
    const own = stroke({ dash: [4, 2], ...more });
    assert.deepEqual(strokeDeclarations(own, 0, node({}).bounds), { display: "none" });
    const [ring] = strokeRings(scene(node({ stroke: own }))).get("n")![0];
    const { attributes } = ringMarkup(ring, []);
    assert.deepEqual(
      ["stroke", "stroke-width", "stroke-dasharray", "stroke-linecap", "stroke-dashoffset", "d"].map(
        (name) => attributes[name],
      ),
      [
        "#f00", 4, "dashes" in more ? "4 2 1 2" : "4 2", "cap" in more ? "round" : "butt",
        "dashOffset" in more ? -3 : 0, "M0 0L100 0L100 50L0 50L0 0Z",
      ],
    );
  }
});

test("a state shows its ring in place of a border", () => {
  const rest = node({ stroke: stroke() });
  const hover = node({ stroke: stroke({ dash: [4, 2], cap: "round" }) });
  const { css } = stateStyles(scene(rest), { hover: scene(hover) }, none);
  assert.match(css, /:hover>\.oc-stroke-0\{display:none !important\}/);
  assert.match(css, /:hover>\.oc-rings-0>\.oc-ring-0\{display:inline !important\}/);
});

test("a painted stroke of a vector is a server, and a part may have a color", () => {
  const vector = icon({
    stroke: { color: sweep, width: 2, cap: "butt", join: "miter", miterLimit: 9, dash: [4, 2, 1, 2], dashOffset: 1 },
    parts: [{ d: "M0 0h9" }, { d: "M0 0h9", stroke: { color: "#0f0", dash: [] } }],
  });
  const servers = fillServers(scene(vector)).get("n")!;
  const [first, second] = vectorDeclarations(vector.vector!, servers).parts;
  assert.equal(first.stroke, `url("#${servers[0].id}")`);
  assert.deepEqual(
    [first["stroke-miterlimit"], first["stroke-dasharray"], first["stroke-dashoffset"]],
    ["9", "4px 2px 1px 2px", "1px"],
  );
  assert.deepEqual([second.stroke, second["stroke-dasharray"]], ["#0f0", "none"]);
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
