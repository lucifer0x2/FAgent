// Text along a path in the HTML preview, without a browser: `after-vectors-smoke.mjs` compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { SceneNode } from "../../renderer/types.ts";
import { textPathMarkup } from "../src/preview/textPath.ts";

const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "text", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "transparent", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;

test("a text path is placed as its view box says", () => {
  const bounds = { x: 0, y: 0, width: 1, height: 1 };
  const text = (textPath: object) =>
    node({ textPath: { path: "M0 0h9", offset: 3.5, bounds, ...textPath } });
  assert.equal(textPathMarkup(node({}), "w"), undefined);
  const { defs, attributes } = textPathMarkup(text({}), "w")!;
  assert.deepEqual(defs.children![0].attributes, { id: "w", d: "M0 0h9" });
  assert.deepEqual(attributes, { href: "#w", startOffset: "3.5" });
  // 100 × 50 px hold 10 × 10 units five times as large, 25 px from the left.
  const placed = textPathMarkup(text({ viewBox: [2, 0, 10, 10] }), "w")!;
  assert.equal(placed.defs.children![0].attributes.transform, "matrix(5 0 0 5 15 0)");
});
