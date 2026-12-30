// What a text and a stroke have beyond CSS in the HTML preview, without a browser:
// `test:paints` compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneStroke, TextStroke } from "../../renderer/types.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { boxDeclarations, strokeDeclarations } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { ringMarkup, strokeRings } from "../src/preview/strokeRing.ts";
import { textDeclarations, textLooks, textMarkup } from "../src/preview/textLook.ts";
import { fillServers } from "../src/preview/vectorPaint.ts";

/** No image is there. */
const none = () => undefined;
const node = (id: string, kind: string, patch: Partial<SceneNode>) =>
  ({
    id, kind, parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 }, fontSize: 20,
    lines: [{ text: "Hi", x: 0, y: 20, width: 30 }], fill: "#111111", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const text = (patch: Partial<SceneNode> = {}) => node("t", "text", patch);
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;
const sweep = { type: "linear", angle: 90, stops: [[0, "#f00"], [1, "#00f"]] } as const;
const faded = { ...sweep, stops: [[0, "#f00"], [1, "#00f8"]] } as const;
const paint = sweep as unknown as Extract<TextStroke["paint"], { type: string }>;
const line = (patch: Partial<TextStroke> = {}): TextStroke => ({
  paint: "#ff0000", width: 3, align: "outside", ...patch,
});
const shadow = { x: 2, y: 4, blur: 6, spread: 0, color: "#0008", inset: false };

const dressed = (one: SceneNode) => {
  const all = scene(one);
  const look = textLooks(all).get("t")!;
  return { look, parts: textDeclarations(one, look, fillServers(all).get("t")) };
};

test("a text in one color stays as it is", () => {
  assert.equal(textLooks(scene(text())).size, 0);
  assert.equal(stateStyles(scene(text()), { hover: scene(text({ fill: "#222" })) }, none).css,
    '[data-oc-id="t"]:hover>.oc-box{color:#222 !important}');
});

test("a paint fills the glyphs, which stay the text", () => {
  const { parts } = dressed(text({ fill: paint }));
  assert.equal(parts.fill.fill, 'url("#oc-fill-0-0")');
  assert.equal(boxDeclarations(text({ fill: paint }), none).color, "transparent");
  assert.deepEqual([parts.under, parts.over, ...parts.shadows].map((part) => part.display), ["none", "none"]);
});

test("an outline is under the glyphs outside, over them otherwise", () => {
  const { parts } = dressed(text({ fill: "#fff", textStroke: line({ paint: "#ff000080" }) }));
  assert.deepEqual(parts.under, {
    display: "inline", stroke: "#ff0000", "stroke-width": "6px", opacity: String(128 / 255), mask: "none",
  });
  assert.equal(parts.over.display, "none");
  assert.equal(parts.svg["--oc-line"], "6px");
  const center = dressed(text({ textStroke: line({ align: "center", paint }) })).parts;
  assert.equal(center.over.stroke, 'url("#oc-fill-0-0")');
  assert.deepEqual([center.over["stroke-width"], center.under.display], ["3px", "none"]);
  const inside = dressed(text({ textStroke: line({ align: "inside" }) })).parts;
  assert.equal(inside.over.mask, 'url("#oc-inside-0")');
  assert.equal(inside.svg["--oc-line"], "0px", "and adds nothing to a shadow");
});

test("under a fill that is seen through there is no outline", () => {
  const cuts = ["#fff8", "transparent", faded as unknown as typeof paint].map((fill) => {
    const { parts } = dressed(text({ fill, textStroke: line() }));
    return [parts.under.mask, parts.fill["mix-blend-mode"], parts.face.isolation];
  });
  for (const cut of cuts) assert.deepEqual(cut, ['url("#oc-cut-0")', "plus-lighter", "isolate"]);
  const solid = dressed(text({ fill: paint, textStroke: line() })).parts;
  assert.deepEqual([solid.under.mask, solid.fill["mix-blend-mode"]], ["none", "normal"]);
});

test("shadows are one filter over glyphs, outline and underline, the first on top", () => {
  const one = text({ textShadow: [shadow, { ...shadow, blur: 0, color: "#f00" }] });
  const { look, parts } = dressed(one);
  assert.equal(parts.shadows[0].filter, 'url("#oc-shadow-0-0")');
  const [filter] = textMarkup(one, look, 0);
  assert.equal(filter.tag, "filter");
  const steps = filter.children!;
  assert.deepEqual(steps[0].attributes, { in: "SourceAlpha", stdDeviation: 3, result: "b0" });
  assert.equal(steps.filter((step) => step.tag === "feGaussianBlur").length, 1, "one is sharp");
  assert.deepEqual(steps.at(-1)!.children!.map((from) => from.attributes.in), ["s1", "s0"]);
  // Its region holds the glyphs, from 0 to below 20 px, moved by 4 px and blurred by 9.
  const { y, height } = filter.attributes as Record<string, number>;
  assert.ok(y <= -9 && y + height >= 28 + 4 + 9);
});

test("masks and filters reach as far as an underline, and as the letters on a path", () => {
  const area = (patch: Partial<SceneNode>) => {
    const one = text({ textShadow: [shadow], textStroke: line({ align: "center" }), ...patch });
    const { look } = dressed(one);
    return textMarkup(one, look, 3).map(({ attributes: { x, y, width, height } }) =>
      [x, y, +x + +width, +y + +height].map(Number));
  };
  const under = { line: "underline", offset: 200, thickness: 10, style: "wavy" } as const;
  // The wave ends 26 px under its top.
  for (const [, , , bottom] of area({ decoration: under })) assert.ok(bottom >= 20 + 200 + 26, String(bottom));
  const over = { ...under, offset: -200 };
  for (const [, top] of area({ decoration: over })) assert.ok(top <= 20 - 200, String(top));
  const path = { path: "M0 20h100", offset: 0, bounds: { x: 0, y: 20, width: 100, height: 0 } };
  const near = area({ textPath: path });
  const far = area({ textPath: path, letterSpacing: -80 });
  near.forEach(([x, y, right, bottom], i) =>
    assert.deepEqual(far[i], [x - 40, y - 40, right + 40, bottom + 40]));
});

test("a state changes only the parts that differ, and all IDs are there for it", () => {
  const base = scene(text({ textStroke: line(), textShadow: [shadow] }));
  const hover = scene(text({ fill: paint, textShadow: [{ ...shadow, y: 9 }] }));
  const { css, dressed: found, servers } = stateStyles(base, { hover }, none);
  const rules = css.split("\n");
  const svg = '[data-oc-id="t"]:hover>.oc-box>.oc-text';
  assert.ok(rules.includes(`${svg}{--oc-line:0px !important}`), css);
  assert.ok(rules.includes(`${svg}>.oc-shadow{filter:url("#oc-shadow-0-1") !important}`), css);
  assert.ok(rules.includes(`${svg}>.oc-face>.oc-under{display:none !important}`), css);
  assert.ok(rules.includes(`${svg}>.oc-face>.oc-fill{fill:url("#oc-fill-0-0") !important}`), css);
  assert.equal(rules.length, 5, css);
  assert.equal(found.texts.get("t")!.filters.length, 2);
  assert.equal(servers.get("t")!.length, 1);
  // Equal states add nothing.
  assert.equal(stateStyles(base, { hover: base }, none).css, "");
});

const stroke = (patch: Partial<SceneStroke> = {}): SceneStroke => ({
  color: ["#888", "#888", "#888", "#888"], width: [4, 4, 4, 4], align: "inside", paint, ...patch,
});

test("a painted stroke is a ring in place of a border", () => {
  const one = node("b", "rectangle", { stroke: stroke(), radius: 10 });
  assert.deepEqual(strokeDeclarations(one.stroke, 10, one.bounds), { display: "none" });
  const servers = fillServers(scene(one)).get("b")!;
  const [[ring]] = strokeRings(scene(one)).get("b")!;
  const { d, fill } = ringMarkup(ring, servers).attributes;
  assert.equal(fill, 'url("#oc-fill-0-0")');
  assert.equal(d,
    "M10 0L90 0A10 10 0 0 1 100 10L100 40A10 10 0 0 1 90 50L10 50A10 10 0 0 1 0 40L0 10A10 10 0 0 1 10 0Z" +
    "M10 4L90 4A6 6 0 0 1 96 10L96 40A6 6 0 0 1 90 46L10 46A6 6 0 0 1 4 40L4 10A6 6 0 0 1 10 4Z");
  // Wider than the box there is no hole.
  const full = ringMarkup({ ...ring, stroke: stroke({ width: [60, 60, 60, 60] }) }, servers);
  assert.equal(String(full.attributes.d).match(/M/g)!.length, 1);
  const dashed = ringMarkup({ ...ring, stroke: stroke({ dash: [6, 3], align: "outside" }) }, servers);
  assert.equal(dashed.attributes["stroke-dasharray"], "6 3");
  assert.ok(String(dashed.attributes.d).startsWith("M10 -2L90 -2A12 12 0 0 1 102 10"), String(dashed.attributes.d));
});

/** The points are those of `corners.rs`; both edges start as far beyond their radius. */
test("a painted ring follows smoothed corners", (t) => {
  // As in a browser that smooths those of the box.
  Object.defineProperty(globalThis, "CSS", { value: { supports: () => true }, configurable: true });
  t.after(() => Reflect.deleteProperty(globalThis, "CSS"));
  const one = node("b", "rectangle", { stroke: stroke(), radius: 10, cornerSmoothing: 0.5 });
  const [[ring]] = strokeRings(scene(one)).get("b")!;
  const d = String(ringMarkup(ring, []).attributes.d);
  assert.ok(d.startsWith("M15 0L85 0C89.6594 0 "), d);
  assert.equal(d.match(/C/g)!.length, 8, d);
  assert.ok(d.includes("ZM15 4L85 4C"), d);
  // An arc of 45° is left in the middle of a corner: 10 × (1 - cos 22.5°) from the edge.
  const arc = 10 * (1 - Math.cos(Math.PI / 8));
  assert.ok(d.includes(` ${Math.round((100 - 10 * (1 - Math.sin(Math.PI / 8))) * 1e4) / 1e4} ${Math.round(arc * 1e4) / 1e4} `), d);
});

test("a state shows its own rings and hides the others", () => {
  const plain = { ...stroke({ paint: undefined }) };
  const base = scene(node("b", "rectangle", { stroke: plain, extraStrokes: [stroke()] }));
  const hover = scene(node("b", "rectangle", { stroke: stroke({ width: [1, 1, 1, 1] }) }));
  const { rings } = dressedNodes(base, [hover]);
  assert.deepEqual(rings.get("b")!.map((list) => list.length), [1, 1]);
  const rules = stateStyles(base, { hover }, none).css.split("\n");
  const at = '[data-oc-id="b"]:hover>';
  assert.ok(rules.includes(`${at}.oc-stroke-0{display:none !important}`), rules.join("\n"));
  assert.ok(rules.includes(`${at}.oc-rings-0>.oc-ring-0{display:inline !important}`));
  assert.ok(rules.includes(`${at}.oc-rings-1>.oc-ring-0{display:none !important}`));
});
