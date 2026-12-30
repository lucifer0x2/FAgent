import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode } from "../../renderer/types.ts";
import { declaredStates, rootFrames } from "../src/preview/model.ts";
import { insetDeclarations } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import type { DesignNode } from "../src/types.ts";

const node = (
  id: string,
  kind: string,
  parentId: string | null,
  props: Record<string, unknown> = {},
  sortKey = 0,
): DesignNode => ({ id, kind, parentId, props, sortKey });

test("declared states include instance masters; root frames keep page order", () => {
  const nodes = [
    node("page", "page", null),
    node("home", "frame", "page", {}, 0),
    node("button", "frame", "page", { component: { name: "Button" } }, 1),
    node("label", "text", "button", { states: { focus: { fill: "#000" } } }),
    node("cta", "instance", "home", {
      componentId: "button",
      overrides: { label: { states: { hover: { fill: "#fff" } } } },
    }),
    node("card", "rectangle", "home", {
      states: { hover: {}, disabled: { opacity: 0.4 } },
    }),
  ];
  assert.deepEqual(declaredStates(nodes, "home"), [
    "hover",
    "focus",
    "disabled",
  ]);
  assert.deepEqual(
    rootFrames(nodes).map((frame) => frame.id),
    ["home", "button"],
  );
});

const sceneNode = (id: string, extra: Partial<SceneNode> = {}): SceneNode => ({
  id,
  parentId: null,
  kind: "rectangle",
  bounds: { x: 0, y: 0, width: 10, height: 10 },
  lines: [],
  fontId: null,
  fontSize: 0,
  lineHeight: 0,
  fill: "#eeeeee",
  assetId: null,
  fit: "fit",
  opacity: 1,
  clip: false,
  radius: 4,
  crop: null,
  ...extra,
});
const scene = (nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;

test("state differences become !important rules on the state selector", () => {
  const base = scene([sceneNode("a"), sceneNode("b"), sceneNode('q"x')]);
  const hover = scene([
    sceneNode("a", { fill: "#ff0000" }),
    sceneNode("b"),
    sceneNode('q"x', { opacity: 0.5 }),
  ]);
  const focus = scene([
    sceneNode("a", {
      stroke: {
        color: ["#00f", "#00f", "#00f", "#00f"],
        width: [2, 2, 2, 2],
        align: "outside",
      },
    }),
    sceneNode("b"),
    sceneNode('q"x'),
  ]);
  const styles = stateStyles(base, { hover, focus });
  assert.deepEqual(styles.changedIds.get("hover"), ["a", 'q"x']);
  assert.deepEqual(styles.changedIds.get("focus"), ["a"]);
  assert.deepEqual([...styles.strokeCounts], [["a", 1]]);
  const rules = styles.css.split("\n");
  assert.ok(
    rules.includes(
      '[data-oc-id="a"]:hover>.oc-box{background-color:#ff0000 !important}',
    ),
  );
  assert.ok(
    rules.includes('[data-oc-id="q\\"x"]:hover{opacity:0.5 !important}'),
  );
  const stroke = rules.find((rule) =>
    rule.startsWith('[data-oc-id="a"]:focus-visible>.oc-stroke-0'),
  );
  assert.match(stroke!, /display:block !important/);
  assert.match(stroke!, /top:-2px !important/);
  assert.match(
    stroke!,
    /border-radius:6px 6px 6px 6px \/ 6px 6px 6px 6px !important/,
  );
  assert.ok(!styles.css.includes('"b"'));
});

test("a dashed state stroke previews as a CSS dashed border", () => {
  const stroke = (dash?: [number, number]): SceneNode["stroke"] => ({
    color: ["#00f", "#00f", "#00f", "#00f"],
    width: [1, 1, 1, 1],
    align: "inside",
    ...(dash ? { dash } : {}),
  });
  const base = scene([sceneNode("a", { stroke: stroke() })]);
  const hover = scene([sceneNode("a", { stroke: stroke([4, 2]) })]);
  const css = stateStyles(base, { hover }).css;
  assert.match(css, /:hover>\.oc-stroke-0\{[^}]*border-style:dashed !important/);
});

test("a state shadow becomes a box-shadow rule; an inset-only state adds the inset overlay", () => {
  const ring = { x: 0, y: 8, blur: 0, spread: 0, color: "#000", inset: false };
  const inner = { x: 0, y: 0, blur: 0, spread: 2, color: "#00f", inset: true };
  const base = scene([sceneNode("a"), sceneNode("b")]);
  const focus = scene([
    sceneNode("a", { shadow: [ring] }),
    sceneNode("b", { shadow: [inner] }),
  ]);
  const styles = stateStyles(base, { focus });
  const rules = styles.css.split("\n");
  assert.ok(
    rules.includes(
      '[data-oc-id="a"]:focus-visible>.oc-box{box-shadow:0px 8px 0px 0px #000 !important}',
    ),
    styles.css,
  );
  assert.deepEqual([...styles.insetIds], ["b"]);
  assert.ok(
    rules.includes(
      '[data-oc-id="b"]:focus-visible>.oc-box>.oc-inset{box-shadow:inset 0px 0px 0px 2px #00f !important}',
    ),
    styles.css,
  );
});

test("each stroke of a list gets an overlay rule; a state uses fewer and hides the rest", () => {
  const ring = (color: string, align: "inside" | "outside"): SceneNode["stroke"] => ({
    color: [color, color, color, color],
    width: [2, 2, 2, 2],
    align,
  });
  const base = scene([
    sceneNode("a", { stroke: ring("#000", "inside"), extraStrokes: [ring("#f00", "outside")] }),
  ]);
  const focus = scene([sceneNode("a", { stroke: ring("#00f", "inside") })]);
  const hover = scene([
    sceneNode("a", {
      stroke: ring("#000", "inside"),
      extraStrokes: [ring("#f00", "outside"), ring("#0f0", "outside")],
    }),
  ]);
  const styles = stateStyles(base, { focus, hover });
  assert.deepEqual([...styles.strokeCounts], [["a", 3]]);
  const rules = styles.css.split("\n");
  assert.ok(rules.some((r) => /focus-visible>\.oc-stroke-0\{[^}]*#00f/.test(r)), styles.css);
  assert.ok(rules.includes('[data-oc-id="a"]:focus-visible>.oc-stroke-1{display:none !important}'));
  assert.ok(!rules.some((r) => r.includes(":hover>.oc-stroke-1")), "unchanged entry");
  assert.ok(rules.some((r) => /:hover>\.oc-stroke-2\{display:block !important/.test(r)));
});

test("hovered and focused at once, the focus list hides an overlay only hover shows", () => {
  const ring = (color: string): SceneNode["stroke"] => ({
    color: [color, color, color, color],
    width: [1, 1, 1, 1],
    align: "inside",
  });
  const base = scene([sceneNode("a", { stroke: ring("#000"), extraStrokes: [ring("#111")] })]);
  const hover = scene([
    sceneNode("a", { stroke: ring("#000"), extraStrokes: [ring("#111"), ring("#0f0")] }),
  ]);
  const focus = scene([sceneNode("a", { stroke: ring("#00f") })]);
  const styles = stateStyles(base, { hover, focus });
  assert.deepEqual([...styles.strokeCounts], [["a", 3]]);
  // Both selectors match and weigh the same, so the last rule that says something of it wins; without
  // one an overlay is there as at rest.
  const display = (k: number) => {
    const rules = styles.css
      .split("\n")
      .filter((r) => r.includes(`>.oc-stroke-${k}{`))
      .filter((r) => r.includes(":hover") || r.includes(":focus-visible"));
    return rules.flatMap((r) => r.match(/display:(\w+)/)?.[1] ?? []).at(-1) ?? "block";
  };
  assert.deepEqual([display(0), display(1), display(2)], ["block", "none", "none"], styles.css);
  // A state equal to the resting strokes writes no stroke rule.
  const same = stateStyles(base, { hover, pressed: base });
  assert.ok(!same.css.includes(":active"), same.css);
});

test("pressed and so hovered, a node has what it says of the fill or the shadow, and the rest of hover", () => {
  const cast = (inset: boolean) => ({ x: 0, y: 0, blur: 0, spread: 2, color: "#00f", inset });
  const fade = { type: "linear", angle: 90, stops: [[0, "#f00"], [1, "#00f"]] } as SceneNode["fill"];
  const base = scene([sceneNode("a")]);
  const hover = scene([sceneNode("a", { fill: fade, shadow: [cast(false)], radius: 9 })]);
  const last = (pressed: Partial<SceneNode>, at: string, key: string) => {
    const { css } = stateStyles(base, { hover, pressed: scene([sceneNode("a", pressed)]) });
    const all = css.split("\n").filter((rule) => rule.includes(`>${at}{`));
    return all.flatMap((rule) => rule.match(new RegExp(`[{;]${key}:(.*?) !important`))?.[1] ?? []).at(-1);
  };
  // A gradient would be over the color.
  assert.equal(last({ fill: "#0f0" }, ".oc-box", "background-color"), "#0f0");
  assert.equal(last({ fill: "#0f0" }, ".oc-box", "background-image"), "none");
  assert.match(last({ fill: "#0f0" }, ".oc-box", "border-radius")!, /^9px /);
  assert.match(last({ fill: "#0f0" }, ".oc-box", "box-shadow")!, /#00f$/);
  // One inside takes the place of the one outside, which is an element's of its own.
  assert.equal(last({ shadow: [cast(true)] }, ".oc-box", "box-shadow"), "none");
  assert.match(last({ shadow: [cast(true)] }, ".oc-inset", "box-shadow")!, /^inset /);
  assert.match(last({ shadow: [cast(true)] }, ".oc-box", "background-image")!, /^linear/);
});

test("the inset overlay sits inside the widest inside stroke on each side", () => {
  const s = (width: [number, number, number, number]): NonNullable<SceneNode["stroke"]> => ({
    color: ["#000", "#000", "#000", "#000"],
    width,
    align: "inside",
  });
  const inner = { x: 0, y: 0, blur: 0, spread: 2, color: "#00f", inset: true };
  const node = sceneNode("a", {
    shadow: [inner],
    stroke: s([1, 4, 1, 1]),
    extraStrokes: [s([3, 1, 2, 1])],
  });
  const d = insetDeclarations(node);
  assert.deepEqual([d.top, d.right, d.bottom, d.left], ["3px", "4px", "2px", "1px"]);
});
