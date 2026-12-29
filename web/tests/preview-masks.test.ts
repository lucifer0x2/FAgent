/** Masks as CSS, and which nodes are behind one (Task 65, P7); `mask-smoke.mjs` draws them. */
import assert from "node:assert/strict";
import test from "node:test";
import type { SceneNode } from "../../renderer/types.ts";
import { maskDeclarations } from "../src/preview/fillStyle.ts";
import { areaOf, childrenOf, runsOf } from "../src/preview/masks.ts";
import { nodeDeclarations } from "../src/preview/paintStyle.ts";
import { outline } from "../src/preview/strokeRing.ts";

const none = () => undefined;
const node = (id: string, extra: Partial<SceneNode> = {}): SceneNode => ({
  id, parentId: "f", kind: "rectangle", bounds: { x: 10, y: 20, width: 100, height: 80 },
  lines: [], fontId: null, fontSize: 0, lineHeight: 0, fill: "#eeeeee", assetId: null, fit: "contain",
  opacity: 1, clip: false, radius: 0, crop: null, ...extra,
});
const size = { width: 100, height: 80 };

test("a mask is written like a background, and only where there is one", () => {
  const fade: SceneNode["mask"] = { type: "linear", angle: 0, stops: [[0, "#000"], [1, "#0000"]] };
  const css = nodeDeclarations(node("a", { mask: fade, radius: 12 }));
  assert.equal(css["mask-image"], "linear-gradient(0deg,#000 0%,#0000 100%)");
  assert.deepEqual([css["mask-size"], css["mask-repeat"]], ["100% 100%", "no-repeat"]);
  // It ends at the corners of the element, which are those of the node.
  assert.equal(css["border-radius"], "12px 12px 12px 12px");
  assert.deepEqual(Object.keys(nodeDeclarations(node("a", { radius: 12 }))), ["opacity", "filter"]);
  assert.equal(maskDeclarations("#0008", size, none)["mask-image"], "linear-gradient(#0008,#0008)");
});

test("the image of a mask fades by a second layer, and hides nothing while it is missing", () => {
  const find = () => ({ url: "/p.png", width: 4, height: 4 });
  const image = { type: "image", assetId: "p", fit: "cover" } as const;
  assert.equal(maskDeclarations(image, size, find)["mask-image"], 'url("/p.png")');
  const half = maskDeclarations({ ...image, opacity: 0.5 }, size, find);
  assert.equal(half["mask-image"], 'url("/p.png"),linear-gradient(rgb(0 0 0/0.5),rgb(0 0 0/0.5))');
  assert.deepEqual([half["mask-size"], half["mask-composite"]], ["cover,100% 100%", "intersect"]);
  assert.match(maskDeclarations(image, size, none)["mask-image"], /^linear-gradient\(#ffe4e6/);
});

test("a mask is for the siblings after it, up to the next, and a hidden one is none", () => {
  const all = [
    node("a"), node("m", { isMask: "alpha" }), node("b"), node("h", { isMask: "alpha", hidden: true }), node("c"),
    node("n", { isMask: "luminance" }),
  ];
  const runs = runsOf(all).map(({ mask, nodes }) => [mask?.id, ...nodes.map(({ id }) => id)]);
  assert.deepEqual(runs, [[undefined, "a"], ["m", "b", "h", "c"], ["n"]]);
});

test("the area of a mask holds what it paints with all that is in it", () => {
  const frame = node("m", { effects: [{ type: "blur", radius: 5 }] });
  const inside = node("i", { parentId: "m", bounds: { x: 100, y: 90, width: 40, height: 10 },
    shadow: [{ x: 0, y: 8, blur: 10, spread: 2, color: "#000", inset: false }] });
  const area = areaOf(frame, childrenOf([node("f", { parentId: null }), frame, inside]));
  // 3 deviations around everything, 8 + 15 + 2 for the shadow and 1 for each of the two.
  assert.deepEqual(area, { x: -6, y: 4, width: 100 + 40 + 42 + 6, height: 100 + 42 - 4 });
  assert.ok(areaOf(node("t", { kind: "text", fontSize: 30 }), new Map()).x <= 10 - 30);
});

test("an outline has the corners of its box, and those of CSS around it", () => {
  const round = node("a", { radius: 10 });
  assert.match(outline(round), /^M10 0L90 0A10 10 0 0 1 100 10/);
  assert.match(outline(round, 5), /^M10 -5L90 -5A15 15 0 0 1 105 10/);
  assert.equal(outline(node("b", { bounds: { x: 0, y: 0, width: 4, height: 4 } }), -3), "");
});
