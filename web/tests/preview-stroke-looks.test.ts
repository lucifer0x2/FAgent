// Dash patterns with caps in the HTML preview, without a browser: `test:paints` compares the
// pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneStroke } from "../../renderer/types.ts";
import { strokeDeclarations } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { ringMarkup, strokeRings } from "../src/preview/strokeRing.ts";
import { vectorDeclarations } from "../src/preview/vectorPaint.ts";

const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "rectangle", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "#111111", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;
const stroke = (patch: Partial<SceneStroke> = {}): SceneStroke => ({
  color: ["#f00", "#f00", "#f00", "#f00"], width: [4, 4, 4, 4], align: "center", ...patch,
});

test("a dash that CSS cannot have is a path along the middle of the ring", () => {
  const border = strokeDeclarations(stroke({ dash: [4, 2] }), 0, node({}).bounds);
  assert.equal(border["border-style"], "dashed", "one pair stays a border");
  assert.equal(strokeRings(scene(node({ stroke: stroke({ dash: [4, 2] }) }))).size, 0);
  for (const more of [{ dashes: [4, 2, 1, 2] }, { cap: "round" as const }, { dashOffset: -3 }]) {
    const own = stroke({ dash: [4, 2], ...more });
    assert.deepEqual(strokeDeclarations(own, 0, node({}).bounds), { display: "none" });
    const [ring] = strokeRings(scene(node({ stroke: own }))).get("n")![0];
    const { attributes } = ringMarkup(ring);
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
  const { css } = stateStyles(scene(rest), { hover: scene(hover) });
  assert.match(css, /:hover>\.oc-stroke-0\{display:none !important\}/);
  assert.match(css, /:hover>\.oc-rings-0>\.oc-ring-0\{display:inline !important\}/);
});

test("the stroke of a vector has its pattern and miters, and a part may take the pattern away", () => {
  const vector = node({
    kind: "vector",
    fill: "transparent",
    vector: {
      viewBox: [0, 0, 25, 25],
      stroke: { color: "#00f", width: 2, cap: "butt", join: "miter", miterLimit: 9, dash: [4, 2, 1, 2], dashOffset: 1 },
      parts: [{ d: "M0 0h9" }, { d: "M0 0h9", stroke: { color: "#0f0", dash: [] } }],
    },
  });
  const [first, second] = vectorDeclarations(vector.vector!).parts;
  assert.deepEqual(
    [first["stroke-miterlimit"], first["stroke-dasharray"], first["stroke-dashoffset"]],
    ["9", "4px 2px 1px 2px", "1px"],
  );
  assert.deepEqual([second.stroke, second["stroke-dasharray"]], ["#0f0", "none"]);
  // A color alone leaves the rest as it is.
  const hover = structuredClone(vector);
  hover.vector!.stroke!.color = "#123456";
  const { css } = stateStyles(scene(vector), { hover: scene(hover) });
  assert.match(css, /\.oc-part-0\{stroke:#123456 !important\}/);
  assert.doesNotMatch(css, /oc-part-1/);
});
