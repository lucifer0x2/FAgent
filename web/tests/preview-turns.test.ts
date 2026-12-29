/** Turned and repeated nodes as CSS and SVG (Task 65, P8); `turns-smoke.mjs` draws them. */
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode } from "../../renderer/types.ts";
import { paintOverlay } from "../src/engine/overlay.ts";
import { buildAnimation } from "../src/preview/keyframes.ts";
import { areaOf, childrenOf } from "../src/preview/masks.ts";
import { nodeDeclarations } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { copyDeclarations, copyTransforms, seenBox, turnTransform, waysOf } from "../src/preview/turns.ts";

const node = (extra: Partial<SceneNode> = {}): SceneNode => ({
  id: "a", parentId: "f", kind: "frame", bounds: { x: 10, y: 20, width: 40, height: 20 },
  lines: [], fontId: null, fontSize: 0, lineHeight: 0, fill: "#eeeeee", assetId: null, fit: "contain",
  opacity: 1, clip: false, radius: 0, crop: null, ...extra,
});

test("a turn is a CSS rotate and scale, and only where there is one", () => {
  const css = (extra: Partial<SceneNode>) => {
    const { opacity, filter, ...own } = nodeDeclarations(node(extra));
    return own;
  };
  assert.deepEqual(css({}), {});
  assert.deepEqual(css({ rotate: -12.5 }), { rotate: "-12.5deg" });
  assert.deepEqual(css({ flip: "x" }), { scale: "-1 1" });
  assert.deepEqual(css({ rotate: 90, flip: "xy" }), { rotate: "90deg", scale: "-1 -1" });
  // What blends in a turned element ends there by itself, in one that has copies it has to be said.
  assert.deepEqual(css({ repeat: { type: "radial", count: 3 } }), { isolation: "isolate" });
});

test("an SVG transform is about the middle of the box", () => {
  assert.equal(turnTransform(node()), "");
  assert.equal(turnTransform(node({ rotate: 30 })), "rotate(30 20 10)");
  assert.equal(turnTransform(node({ flip: "y" })), "translate(20 10) scale(1 -1) translate(-20 -10)");
  // The first is applied last.
  assert.match(turnTransform(node({ rotate: 30, flip: "x" })), /^rotate\(30 20 10\) translate/);
});

test("copies are the other places of a node", () => {
  const linear = node({ repeat: { type: "linear", count: 3, offset: [12.5, -4] } });
  assert.deepEqual(copyDeclarations(linear), [{ inset: "-4px -12.5px 4px 12.5px" }, { inset: "-8px -25px 8px 25px" }]);
  assert.deepEqual(copyTransforms(linear), ["translate(12.5 -4)", "translate(25 -8)"]);
  const radial = node({ repeat: { type: "radial", count: 7, center: [0, 2] } });
  const [first, , , , , last] = copyDeclarations(radial);
  assert.deepEqual(first, { "transform-origin": "0% 200%", rotate: "51.429deg" });
  assert.equal(last.rotate, "308.571deg");
  assert.equal(copyTransforms(radial)[0], "rotate(51.429 0 40)");
  const fan = node({ repeat: { type: "radial", count: 2, angle: -10 } });
  assert.deepEqual(copyDeclarations(fan), [{ "transform-origin": "50% 50%", rotate: "-10deg" }]);
  assert.deepEqual(copyDeclarations(node()), []);
});

test("ways lead from layout to where a node is seen, through what is around it", () => {
  const box = (one: SceneNode, k = 0, around?: Parameters<typeof waysOf>[1]) => {
    const { left, top, right, bottom } = seenBox(one.bounds, waysOf(one, around)[k]);
    return [left, top, right, bottom].map(Math.round);
  };
  assert.deepEqual(box(node()), [10, 20, 50, 40]);
  assert.deepEqual(box(node({ rotate: 90 })), [20, 10, 40, 50]);
  const [outer] = waysOf(node({ bounds: { x: 0, y: 0, width: 100, height: 100 }, rotate: 90 }));
  assert.deepEqual(box(node(), 0, outer), [60, 10, 80, 50]);
  // First the place, then the turn.
  const both = node({ rotate: 90, repeat: { type: "linear", count: 2, offset: [30, 0] } });
  assert.deepEqual(box(both, 1), [20, 40, 40, 80]);
});

test("the area of a mask holds it turned, and its copies", () => {
  const mask = node({ rotate: 90, repeat: { type: "linear", count: 2, offset: [30, 0] } });
  assert.deepEqual(areaOf(mask, childrenOf([mask])), { x: 19, y: 9, width: 22, height: 72 });
});

test("what moves goes on from the resting turn", () => {
  const rest = { opacity: 1, fill: "#ffffff", text: false, rotate: 30, flip: [-1, 1] as [number, number] };
  const table = { theme: "default", tokens: new Map() } as never;
  const frames = (keyframes: object[], own = rest) => {
    const built = buildAnimation({ name: "a", duration: 100, keyframes } as never, own, table);
    return built.animation!.motion.map(({ rotate, scale }) => ({ rotate, scale }));
  };
  assert.deepEqual(frames([{ offset: 0, rotate: -90 }]).map((f) => f.rotate), ["-60deg", "30deg"]);
  assert.deepEqual(frames([{ scale: 1.5 }]).map((f) => f.scale), ["-1 1", "-1.5 1.5"]);
  const upright = { opacity: 1, fill: "#ffffff", text: false } as typeof rest;
  assert.deepEqual(frames([{ rotate: 90, scale: 2 }], upright), [
    { rotate: "0deg", scale: "1" }, { rotate: "90deg", scale: "2" }]);
});

test("a state changes a repeated node in all its places", () => {
  const scene = (one: SceneNode) => ({ nodes: [one], provenance: {} }) as unknown as Scene;
  const css = (repeat?: SceneNode["repeat"]) =>
    stateStyles(scene(node({ repeat })), { hover: scene(node({ repeat, fill: "#ff0000", opacity: 0.5 })) }, () => undefined).css;
  const own = '[data-oc-id="a"]:hover';
  assert.ok(css().includes(`${own}>.oc-box{`));
  const repeated = css({ type: "radial", count: 2 });
  assert.ok(repeated.includes(`:is(${own},${own}>.oc-copy)>.oc-box{`));
  // Its opacity is that of all of them together.
  assert.ok(repeated.includes(`${own}{opacity:0.5 !important}`));
});

test("the outline of a turned node goes along its corners", () => {
  const calls: unknown[][] = [];
  const context = new Proxy({ canvas: { width: 9, height: 9 } } as Record<string, unknown>, {
    get: (own, key: string) => own[key] ?? ((...args: unknown[]) => calls.push([key, ...args])),
  });
  const draw = (selection: object) => {
    calls.length = 0;
    const transform = { x: 0, y: 0, scale: 1 };
    paintOverlay(context as never, { frames: [], transform, pixelRatio: 1, labels: false, selection } as never);
    return calls.filter(([name]) => name === "lineTo" || name === "strokeRect").map((call) => call.join(" "));
  };
  const box = { x: 1, y: 2, width: 3, height: 4 };
  assert.deepEqual(draw(box), ["strokeRect 1 2 3 4"]);
  const quad = [[5, 0], [5, 3], [1, 3], [1, 0]];
  assert.deepEqual(draw({ ...box, quad }), ["lineTo 5 0", "lineTo 5 3", "lineTo 1 3", "lineTo 1 0"]);
});
