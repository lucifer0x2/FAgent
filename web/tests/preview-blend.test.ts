/** Blend modes, lists of fills and the options of shadows as CSS (Task 65, P4). */
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneFill, SceneNode, SceneShadow } from "../../renderer/types.ts";
import { boxDeclarations, insetDeclarations, layersOf, nodeDeclarations } from "../src/preview/paintStyle.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { textDeclarations, textLooks } from "../src/preview/textLook.ts";
import { fillServers, vectorDeclarations } from "../src/preview/vectorPaint.ts";

const none = () => undefined;
const box = (extra: Partial<SceneNode> = {}): SceneNode => ({
  id: "a", parentId: null, kind: "rectangle", bounds: { x: 0, y: 0, width: 100, height: 80 },
  lines: [], fontId: null, fontSize: 0, lineHeight: 0, fill: "#eeeeee", assetId: null, fit: "contain",
  opacity: 1, clip: false, radius: 0, crop: null, ...extra,
});
const scene = (...nodes: SceneNode[]) => ({ nodes }) as Scene;
const solid = (color: string, blendMode: "multiply" | "screen" | "plus-lighter"): SceneFill => ({ type: "solid", color, blendMode });
const fade: SceneFill = { type: "linear", angle: 90, stops: [[0, "#fff"], [1, "#0000"]], blendMode: "screen" };
const shadow = (extra: Partial<SceneShadow> = {}): SceneShadow => ({ x: 2, y: 4, blur: 6, spread: 0, color: "#0008", inset: false, ...extra });

test("a node says its mode, and one without says nothing", () => {
  assert.equal(nodeDeclarations(box({ blendMode: "color-burn" }))["mix-blend-mode"], "color-burn");
  assert.deepEqual(Object.keys(nodeDeclarations(box())), ["opacity", "filter"]);
  // A state without the mode of the resting node has to say so.
  const css = stateStyles(scene(box({ blendMode: "multiply" })), { hover: scene(box()), focus: scene(box({ blendMode: "hue" })) }, none).css;
  assert.match(css, /:hover\{mix-blend-mode:normal !important\}/);
  assert.match(css, /:focus-visible\{mix-blend-mode:hue !important\}/);
});

test("fills over one that hides everything are one background, with its modes", () => {
  const list = box({ fill: "#336699", extraFills: ["#ff000040", solid("#00ff00", "multiply"), fade] });
  const css = boxDeclarations(list, none);
  assert.equal(css["background-color"], "#336699");
  // The first of CSS is on top.
  assert.equal(css["background-blend-mode"], "screen,multiply,normal");
  assert.equal(css["background-image"].split("linear-gradient").length, 4);
  assert.deepEqual(layersOf(list, none).fills, []);
  assert.equal(boxDeclarations(box({ extraFills: ["#ff000040"] }), none)["background-blend-mode"], undefined);
});

test("a fill that meets what is behind the box is an element", () => {
  const glass = box({ fill: "#33669980", extraFills: ["#ff000040", solid("#00ff00", "multiply"), "#111111", "#22222280", fade] });
  const css = boxDeclarations(glass, none);
  assert.deepEqual([css["background-color"], css["background-blend-mode"]], ["#33669980", undefined]);
  const { fills } = layersOf(glass, none);
  assert.deepEqual(fills.map((one) => one["mix-blend-mode"]), ["multiply", "normal", "screen"]);
  assert.deepEqual(fills.map((one) => one["background-color"]), ["#00ff00", "#111111", "transparent"]);
  assert.match(fills[1]["background-image"], /#22222280/);
  // CSS has no background with `plus-lighter`, and none that fades.
  const lighter = box({ extraFills: [solid("#00ff00", "plus-lighter")] });
  assert.equal(layersOf(lighter, none).fills[0]["mix-blend-mode"], "plus-lighter");
  const photo = box({ extraFills: [{ type: "image", assetId: "p", fit: "cover", opacity: 0.25 }] });
  const find = () => ({ url: "/p.png", width: 4, height: 4 });
  const [layer] = layersOf(photo, find).fills;
  assert.deepEqual([layer.opacity, layer["background-image"]], ["0.25", 'url("/p.png")']);
});

test("shadows with a mode or behind the box are elements, bottom first", () => {
  const plain = box({ shadow: [shadow(), shadow({ inset: true })] });
  assert.deepEqual(layersOf(plain, none), { below: [], fills: [], above: [] });
  const node = box({
    radius: 10,
    shadow: [
      shadow({ blendMode: "multiply" }),
      shadow({ showBehind: true, spread: 4, color: "#123456" }),
      shadow({ inset: true, blendMode: "overlay", color: "#ffffff" }),
    ],
  });
  assert.equal(boxDeclarations(node, none)["box-shadow"], "none");
  assert.equal(insetDeclarations(node)["box-shadow"], "none");
  const { below, above } = layersOf(node, none);
  assert.deepEqual(
    [below[0].inset, below[0].filter, below[0]["background-color"], below[0]["border-radius"], below[0]["mix-blend-mode"]],
    ["0px -6px -8px -2px", "blur(3px)", "#123456", "14px 14px 14px 14px", "normal"],
  );
  assert.deepEqual([below[1]["box-shadow"], below[1]["mix-blend-mode"]], ["2px 4px 6px 0px #0008", "multiply"]);
  assert.deepEqual([above[0]["box-shadow"], above[0]["mix-blend-mode"]], ["inset 2px 4px 6px 0px #ffffff", "overlay"]);
  // One that a negative spread leaves nothing of.
  const gone = box({ shadow: [shadow({ showBehind: true, spread: -40 })] });
  assert.equal(layersOf(gone, none).below[0].display, "none");
});

test("a state shows and hides these elements", () => {
  const rest = box({ fill: "#eee8", shadow: [shadow({ blendMode: "multiply" })] });
  const hover = box({ fill: "#eee8", extraFills: [solid("#00ff00", "screen")], shadow: [shadow()] });
  const { css, dressed } = stateStyles(scene(rest), { hover: scene(hover) }, none);
  const counts = dressed.layers.get("a")!;
  assert.deepEqual([counts.below.length, counts.fills.length, counts.above.length], [1, 1, 0]);
  assert.match(css, /:hover>\.oc-below-0\{display:none !important\}/);
  assert.match(css, /:hover>\.oc-box>\.oc-layer-0\{display:block !important;mix-blend-mode:screen/);
  assert.match(css, /:hover>\.oc-box\{box-shadow:2px 4px 6px 0px #0008 !important\}/);
  assert.equal(dressedNodes(scene(box({ shadow: [shadow()] }))).layers.size, 0);
});

test("the fills of a vector are paths over one another, below its stroke", () => {
  const vector = (extraFills?: SceneFill[]) => ({
    viewBox: [0, 0, 24, 24] as [number, number, number, number], fill: "#ff0000", extraFills,
    stroke: { color: "#222222", width: 2, cap: "round" as const, join: "round" as const },
    parts: [{ d: "M4 4h16v16z", opacity: 0.5 }, { d: "M1 1h2", fill: "#333333" }],
  });
  const list = box({ kind: "vector", fill: "transparent", vector: vector([solid("#00ff00", "multiply"), fade]) });
  const servers = fillServers(scene(list)).get("a")!;
  assert.equal(servers.length, 1);
  const { parts, over } = vectorDeclarations(list.vector!, servers, 2);
  assert.deepEqual([parts[0].fill, parts[0].stroke], ["inherit", "none"]);
  const [green, faded, line] = over[0];
  assert.deepEqual([green.fill, green["mix-blend-mode"], green["fill-opacity"]], ["#00ff00", "multiply", "0.5"]);
  assert.deepEqual([faded.fill, faded["mix-blend-mode"]], ['url("#oc-fill-0-0")', "screen"]);
  assert.deepEqual([line.fill, line.stroke, line["stroke-opacity"]], ["none", "#222222", "0.5"]);
  // A part with a fill of its own has no others.
  assert.deepEqual(over[1].map((one) => one.display), ["none", "none", undefined]);
  const one = vectorDeclarations(vector(), []);
  assert.deepEqual([one.over, one.parts[0].stroke], [[[], []], "#222222"]);
  const css = stateStyles(scene(box({ kind: "vector", vector: vector() })), { hover: scene(list) }, none).css;
  assert.match(css, /\.oc-part-0-0\{display:inline !important;fill:#00ff00/);
});

test("each shadow of a text is a filter of its own when one of them blends", () => {
  const text = (textShadow: SceneShadow[]) => box({ kind: "text", fill: "#111111", textShadow });
  const [top, low] = [shadow({ blendMode: "screen" }), shadow({ y: 9 })];
  const node = text([top, low]);
  const look = textLooks(scene(node)).get("a")!;
  assert.deepEqual([look.layers, look.filters.map((filter) => filter.shadows)], [2, [[low], [top]]]);
  const { shadows } = textDeclarations(node, look);
  assert.deepEqual(shadows.map((one) => one["mix-blend-mode"]), ["normal", "screen"]);
  assert.equal(textLooks(scene(text([low, low]))).get("a")!.layers, 1);
});
