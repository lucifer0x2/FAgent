import assert from "node:assert/strict";
import test from "node:test";
import type { ImagePaint, Scene, SceneNode, ScenePaint } from "../../renderer/types.ts";
import { declaredStates, rootFrames } from "../src/preview/model.ts";
import {
  boxDeclarations,
  insetDeclarations,
  nodeDeclarations,
} from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { backgroundDeclarations } from "../src/preview/fillStyle.ts";
import type { DesignNode } from "../src/types.ts";

/** No image is there. */
const none = () => undefined;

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
  const styles = stateStyles(base, { hover, focus }, none);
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
  const css = stateStyles(base, { hover }, none).css;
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
  const styles = stateStyles(base, { focus }, none);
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
  const styles = stateStyles(base, { focus, hover }, none);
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
  const styles = stateStyles(base, { hover, focus }, none);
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
  const same = stateStyles(base, { hover, pressed: base }, none);
  assert.ok(!same.css.includes(":active"), same.css);
});

test("pressed and so hovered, a node has what it says of the fill or the shadow, and the rest of hover", () => {
  const cast = (inset: boolean) => ({ x: 0, y: 0, blur: 0, spread: 2, color: "#00f", inset });
  const fade = { type: "linear", angle: 90, stops: [[0, "#f00"], [1, "#00f"]] } as SceneNode["fill"];
  const base = scene([sceneNode("a")]);
  const hover = scene([sceneNode("a", { fill: fade, shadow: [cast(false)], radius: 9 })]);
  const last = (pressed: Partial<SceneNode>, at: string, key: string) => {
    const { css } = stateStyles(base, { hover, pressed: scene([sceneNode("a", pressed)]) }, () => undefined);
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

/** As a node has it: where it is in the frame does not matter to its paint. */
const box = { x: 70, y: 30, width: 200, height: 100 };
const photo = (id: string) =>
  id === "photo" ? { url: "/a?b=\"c\"", width: 40, height: 20 } : undefined;
const background = (...paints: ScenePaint[]) => {
  const css = backgroundDeclarations(paints, box, photo);
  const of = (key: string) => css[`background-${key}`];
  return { color: of("color"), image: of("image"), size: of("size"), position: of("position"), repeat: of("repeat") };
};
const two: [number, string][] = [[0, "#fff"], [1, "#0000"]];

test("a solid and the first gradients are the CSS they were", () => {
  assert.deepEqual(backgroundDeclarations(["#fff"], box, photo), {
    "background-color": "#fff",
    "background-image": "none",
  });
  const linear = background({ type: "linear", angle: 90, stops: two });
  assert.equal(linear.image, "linear-gradient(90deg,#fff 0%,#0000 100%)");
  assert.equal(linear.color, "transparent");
  const radial = background({ type: "radial", center: [0.5, 0], radius: null, stops: two });
  assert.equal(radial.image, "radial-gradient(ellipse farthest-corner at 50% 0%,#fff 0%,#0000 100%)");
});

test("handles move the stops along the line that CSS draws through the center", () => {
  const between = (from: [number, number], to: [number, number]) =>
    background({ type: "linear", from, to, stops: two }).image;
  assert.equal(between([0, 0.5], [1, 0.5]), "linear-gradient(90deg,#fff 0px,#0000 200px)");
  assert.equal(between([0.25, 0], [0.75, 0]), "linear-gradient(90deg,#fff 50px,#0000 150px)");
  assert.equal(between([0, 1], [0, 0.5]), "linear-gradient(0deg,#fff 0px,#0000 50px)");
  // Across, its line is as long as the box is high and wide along it: 200·sin + 100·cos.
  assert.match(between([0, 0], [1, 1]), /^linear-gradient\(116\.56\d+deg,#fff 0px,#0000 223\.607px\)$/);
});

test("conic gradients are CSS, turned ellipses and diamonds a picture", () => {
  const conic = background({ type: "conic", angle: 30, center: [0.25, 1], stops: two });
  assert.equal(conic.image, "conic-gradient(from 30deg at 25% 100%,#fff 0%,#0000 100%)");
  const picture = (paint: ScenePaint) => decodeURIComponent(background(paint).image);
  const turned = picture({ type: "radial", center: [0.5, 0.5], radius: [40, 20], angle: 30, stops: two });
  assert.match(turned, /^url\("data:image\/svg\+xml,<svg [^>]*width="200" height="100" viewBox="0 0 200 100">/);
  assert.match(turned, /translate\(100 50\) rotate\(30\) scale\(40 20\)/);
  // A stop that fades to nothing keeps the color before it, as in CSS.
  assert.match(turned, /<stop offset="1" stop-color="rgba\(255,255,255,0\)"\/>/);
  const diamond = picture({ type: "diamond", center: [0.5, 0.5], radius: null, stops: two });
  // The last ring goes through the corners, where the parts of both radii are a half. The path is
  // turned and placed, so its gradient is not.
  assert.match(diamond, /gradientTransform="scale\(200 100\)"/);
  assert.match(diamond, /<path [^>]*transform="translate\(100 50\) rotate\(0\)"/);
  assert.equal(diamond.match(/<linearGradient/g)!.length, 2);
  assert.equal(diamond.match(/offset="0"/g)!.length, 4, "mirrored: its last stop comes first");
});

test("images are placed like image nodes, tiles in their size", () => {
  const image = (more: Partial<ImagePaint>) =>
    background({ type: "image", assetId: "photo", fit: "cover", ...more });
  assert.deepEqual(image({}), {
    color: "transparent",
    image: 'url("/a?b=\\"c\\"")',
    size: "cover",
    position: "50% 50%",
    repeat: "no-repeat",
  });
  assert.equal(image({ fit: "contain" }).size, "contain");
  assert.equal(image({ fit: "fit" }).size, "100% 100%");
  const tile = image({ fit: "tile", scale: 0.5 });
  assert.deepEqual([tile.size, tile.position, tile.repeat], ["20px 10px", "0px 0px", "repeat"]);
  // The right half, 20 × 20, five times as large in both directions, and centered.
  const crop = image({ crop: { x: 0.5, y: 0, width: 0.5, height: 1 } });
  assert.deepEqual([crop.size, crop.position], ["400px 200px", "-200px -50px"]);
  const missing = background({ type: "image", assetId: "gone", fit: "cover" });
  assert.equal(missing.color + missing.image, "transparentlinear-gradient(#ffe4e6,#ffe4e6)");
});

test("several fills are layers, the last one on top", () => {
  const css = background("#111", { type: "image", assetId: "photo", fit: "tile" }, "#0003");
  assert.equal(css.color, "#111");
  assert.equal(css.image, 'linear-gradient(#0003,#0003),url("/a?b=\\"c\\"")');
  assert.equal(css.size, "100% 100%,40px 20px");
  assert.equal(css.repeat, "no-repeat,repeat");
});

test("a state may bring an image, or take the size of the resting one away", () => {
  const filled = (paint: ScenePaint) =>
    scene([sceneNode("a", { fill: "transparent", extraFills: [paint] })]);
  const tile = filled({ type: "image", assetId: "photo", fit: "tile" });
  const plain = scene([sceneNode("a", { fill: { type: "linear", angle: 0, stops: two } })]);
  const box = (base: Scene, hover: Scene) =>
    stateStyles(base, { hover }, photo).css.split("\n").find((rule) => rule.includes(".oc-box"))!;
  assert.match(box(scene([sceneNode("a")]), tile), /background-size:40px 20px !important/);
  assert.match(box(tile, plain), /background-size:100% 100% !important/);
  assert.match(box(tile, plain), /background-repeat:no-repeat !important/);
  assert.match(box(tile, scene([sceneNode("a")])), /background-image:none !important/);
});

test("blurs are CSS filters of the node and of what is behind its box; a state replaces them", () => {
  const glass = sceneNode("bar", {
    effects: [
      { type: "backdrop-blur", radius: 12.5 },
      { type: "blur", radius: 3 },
    ],
  });
  assert.equal(nodeDeclarations(glass).filter, "blur(3px)");
  // An element with a filter is a group, in which nothing is behind the box.
  assert.equal(boxDeclarations(glass)["backdrop-filter"], "none");
  assert.equal(nodeDeclarations(glass)["backdrop-filter"], "blur(12.5px)");
  assert.equal(nodeDeclarations(sceneNode("bar")).filter, "none");
  assert.equal(boxDeclarations(sceneNode("bar"))["backdrop-filter"], "none");

  const sharp = sceneNode("bar");
  const icon = (radius: number) =>
    sceneNode("icon", { kind: "vector", effects: [{ type: "blur", radius }] });
  const hover = scene([sharp, icon(8)]);
  const css = stateStyles(scene([glass, icon(2)]), { hover }, photo).css;
  assert.match(css, /"bar"\]:hover\{backdrop-filter:none !important;filter:none !important\}/);
  assert.match(css, /"icon"\]:hover\{filter:blur\(8px\) !important\}/);
});
