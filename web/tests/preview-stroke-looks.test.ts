// Dash patterns with caps, painted strokes and shadows of vectors in the HTML preview, without a
// browser: `test:paints` compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Scene, SceneNode, SceneStroke, SceneVector } from "../../renderer/types.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { strokeDeclarations } from "../src/preview/paintStyle.ts";
import { filterMarkup } from "../src/preview/shadowFilter.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { ringDeclarations, ringMarkup, ringsBox, strokeRings } from "../src/preview/strokeRing.ts";
import { fillServers, vectorDeclarations } from "../src/preview/vectorPaint.ts";
import { serverMarkup } from "../src/preview/vectorServer.ts";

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

test("dashes are cut from the ring, whose corners may be round where the line of the dashes is square", () => {
  const ring = (width: number, radius: number) =>
    ringMarkup({ ...node({ radius }), stroke: stroke({ width: [width, width, width, width], dash: [9, 5], cap: "square", align: "inside" }) }, []).attributes;
  // A radius below the width leaves a square corner in the middle, and inside.
  const { d, "clip-path": clip } = ring(12, 10);
  assert.equal(d, "M6 6L94 6L94 44L6 44L6 6Z");
  const outer = "M10 0L90 0A10 10 0 0 1 100 10L100 40A10 10 0 0 1 90 50L10 50A10 10 0 0 1 0 40L0 10A10 10 0 0 1 10 0Z";
  assert.equal(clip, `path(evenodd, "${outer}M12 12L88 12L88 38L12 38L12 12Z") view-box`);
  // Solid, where there is no hole to dash along, it is that path itself.
  assert.deepEqual([ring(25, 10).d, ring(25, 10)["clip-path"]], [outer, undefined]);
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

/** What `css` says of `property` of each element while all `states` hold: the last rule wins. */
function shown(css: string, states: string[], property: string) {
  const all = new Map<string, string>();
  for (const [, selector, body] of css.matchAll(/^([^{]*)\{(.*)\}$/gm)) {
    const [, state, element] = selector.match(/\](:[a-z-]+|\[[^\]]*\])>(.*)$/) ?? [];
    const own = body.split(";").find((one) => one.startsWith(`${property}:`));
    if (states.includes(state) && own)
      all.set(element, own.slice(property.length + 1).replace(" !important", ""));
  }
  return all;
}
const pressed = [":hover", ":active"];

test("a state that makes corners round keeps its dashes", () => {
  const dots = stroke({ dash: [8, 6], cap: "round" });
  const rest = node({ radius: 20, cornerSmoothing: 0.6, stroke: dots });
  for (const hover of [node({ radius: 20, stroke: dots }), node({ stroke: dots })]) {
    const { css, dressed: { rings } } = stateStyles(scene(rest), { hover: scene(hover) }, none);
    const n = rings.get("n")![0].findIndex((ring) => ring.radius === hover.radius && !ring.cornerSmoothing);
    assert.equal(shown(css, [":hover"], "display").get(`.oc-rings-0>.oc-ring-${n}`), "inline", css);
  }
});

test("a look is known again with the smoothing that a state writes, which has more digits", () => {
  const dots = (color: string) => stroke({ color: [color, color, color, color], dash: [8, 6], cap: "round" });
  const look = { radius: 20, stroke: dots("#000") };
  const rest = node({ ...look, cornerSmoothing: Math.fround(0.6) });
  const hover = node({ ...look, cornerSmoothing: 0.6, stroke: dots("#f00") });
  const down = node({ ...look, cornerSmoothing: 0.6, opacity: 0.5 });
  const { css, dressed: { rings } } = stateStyles(scene(rest), { hover: scene(hover), pressed: scene(down) }, none);
  assert.equal(rings.get("n")![0].length, 2);
  assert.deepEqual(ringDeclarations(down, 0, rings.get("n")![0]).map(({ display }) => display), ["inline", "none"]);
  // It says nothing of the stroke, so that of the pointer stays.
  assert.equal(shown(css, pressed, "display").get(".oc-rings-0>.oc-ring-1"), "inline");
});

test("the stroke of a state is alone, whatever an earlier one shows", () => {
  const looks: Record<string, Partial<SceneNode>> = {
    solid: { stroke: stroke() },
    wide: { stroke: stroke({ width: [9, 9, 9, 9] }) },
    round: { stroke: stroke({ dash: [4, 2], cap: "round" }) },
    long: { stroke: stroke({ dash: [4, 2], dashes: [4, 2, 1, 2] }) },
    two: { stroke: stroke(), extraStrokes: [stroke({ dash: [4, 2], cap: "square" })] },
    none: {},
  };
  const all = Object.entries(looks);
  for (const [first, rest] of all)
    for (const [second, hover] of all)
      for (const [third, down] of all) {
        // A state that says nothing else than the one at rest leaves what is there.
        if (third === first) continue;
        const states = { hover: scene(node(hover)), pressed: scene(node(down)) };
        const { css, dressed: { rings }, strokeCounts } = stateStyles(scene(node(rest)), states, none);
        const [borders, paths] = [[] as string[], [] as string[]];
        const alone = stateStyles(scene(node(down)), {}, none).dressed;
        const own = [node(down).stroke, ...(node(down).extraStrokes ?? [])].filter((one) => !!one);
        // An element that no rule names looks as at rest.
        const found = shown(css, pressed, "display");
        const strokes = [node(rest).stroke, ...(node(rest).extraStrokes ?? [])];
        for (let k = 0; k < (strokeCounts.get("n") ?? 0); k++) {
          const border = strokeDeclarations(strokes[k], 0, node({}).bounds).display;
          if ((found.get(`.oc-stroke-${k}`) ?? border) === "block") borders.push(`${k}`);
          const known = rings.get("n")?.[k] ?? [];
          const resting = ringDeclarations(node(rest), k, known);
          known.forEach((ring, n) => {
            const path = found.get(`.oc-rings-${k}>.oc-ring-${n}`) ?? resting[n].display;
            if (path !== "inline") return;
            assert.deepEqual(ring.stroke, own[k], `${first} ${second} ${third}`);
            paths.push(`${k}`);
          });
        }
        const wanted = own.map((_, k) => (alone.rings.get("n")?.[k] ? "path" : "border"));
        const is = (kind: string) => wanted.flatMap((one, k) => (one === kind ? [`${k}`] : []));
        assert.deepEqual([borders, paths], [is("border"), is("path")], `${first} ${second} ${third}`);
      }
});

test("a vector that is pressed has nothing of the stroke that it has when hovered", () => {
  const vector = (stroke: object) =>
    node({
      kind: "vector", fill: "transparent",
      vector: {
        viewBox: [0, 0, 24, 24],
        stroke: { color: "#7a2ad0", width: 1, cap: "square", join: "round", miterLimit: 4, ...stroke } as never,
        parts: [{ d: "M0 0h9" }, { d: "M0 9h9", stroke: { color: "#0f0" } }],
      },
    });
  const rest = vector({});
  const hover = vector({ width: 2.8, miterLimit: 2, dash: [4, 2] });
  const down = vector({ color: "#1f2a44" });
  const { css } = stateStyles(scene(rest), { hover: scene(hover), pressed: scene(down) }, none);
  const looks = vectorDeclarations(down.vector!).parts;
  const resting = vectorDeclarations(rest.vector!).parts;
  for (const [k, look] of looks.entries())
    for (const [key, value] of Object.entries(look)) {
      const own = shown(css, pressed, key).get(`.oc-box>.oc-vector>.oc-part-${k}`);
      assert.equal(own ?? resting[k][key], value, `${k} ${key}`);
    }
  // The second path has a color of its own: only what hover made of it is taken back.
  assert.match(css, /:active>\.oc-box>\.oc-vector>\.oc-part-1\{stroke-width:1px [^}]*stroke-dasharray:none/);
  // One that sets its fill leaves the stroke.
  const filled = structuredClone(rest);
  filled.vector!.fill = "#ff0000";
  const other = stateStyles(scene(rest), { hover: scene(hover), pressed: scene(filled) }, none).css;
  assert.doesNotMatch(other, /:active[^{]*\{[^}]*stroke/);
});

test("dashes with ends are there on a box without a height", () => {
  const flat = node({ bounds: { x: 0, y: 0, width: 40, height: 0 }, stroke: stroke({ dash: [4, 2], cap: "round" }) });
  assert.deepEqual(ringsBox(flat), { width: 40, height: 1 });
  assert.deepEqual(ringsBox(node({})), { width: 100, height: 50 });
});

test("a painted stroke is there on a box without a height", () => {
  const line = node({ bounds: { x: 0, y: 0, width: 100, height: 0 } });
  assert.deepEqual(ringsBox(line), { width: 100, height: 1 });
  const box: [number, number, number, number] = [0, 0, 100, 0];
  for (const type of ["linear", "conic"]) {
    const paint = { type, angle: 90, center: [0.5, 0.5], stops: sweep.stops } as never;
    const markup = serverMarkup({ id: "s", paint }, line.bounds, box, none);
    assert.ok(markup && !JSON.stringify(markup).includes("null"), JSON.stringify(markup));
    if (type === "conic") assert.ok(Number(markup.attributes.height) > 0);
  }
  // A vector that has none shows no path.
  assert.equal(serverMarkup({ id: "s", paint: sweep }, line.bounds, [0, 0, 24, 24], none), undefined);
});

/** The last rule for `key` of the element `at` while a node is hovered and pressed. */
const last = (css: string, at: string, key: string) => {
  const rules = css.split("\n").filter((rule) => /:hover|:active/.test(rule) && rule.includes(`${at}{`));
  const values = rules.flatMap((rule) => rule.match(new RegExp(`[{;]${key}:([^;}]*) !important`))?.[1] ?? []);
  return values.at(-1);
};

test("a property of the pressed state replaces that of the hovered one as a whole", () => {
  const plain = { color: ["#ccc", "#ccc", "#ccc", "#ccc"], width: [2, 2, 2, 2], align: "inside" } as const;
  const painted = { ...plain, paint: sweep } as unknown as SceneNode["stroke"];
  const css = (rest: Partial<SceneNode>, hover: Partial<SceneNode>, press: Partial<SceneNode>) =>
    stateStyles(scene(node(rest)), { hover: scene(node(hover)), pressed: scene(node(press)) }, none).css;
  const green = { ...plain, color: ["#0f0", "#0f0", "#0f0", "#0f0"] } as unknown as SceneNode["stroke"];
  const stroke = css({ stroke: plain as never }, { stroke: painted }, { stroke: green });
  assert.equal(last(stroke, ">.oc-rings-0>.oc-ring-0", "display"), "none");
  assert.equal(last(stroke, ">.oc-stroke-0", "display"), "block");
  const fills = css({}, { extraFills: [{ type: "solid", color: "#f00", blendMode: "multiply" }], fill: "#1118" }, { fill: "#0f0" });
  assert.equal(last(fills, ">.oc-box>.oc-layer-0", "display"), "none");
  const low = { ...shadow, showBehind: true };
  const cast = css({}, { shadow: [low] }, { shadow: [shadow] });
  assert.equal(last(cast, ">.oc-below-0", "display"), "none");
  // What it does not set stays that of the hovered one, as one state is not the whole look.
  const other = css({}, { fill: "#f00", shadow: [low] }, { opacity: 0.5 });
  assert.equal(last(other, ">.oc-box", "background-color"), "#f00");
  assert.ok(!/:active>/.test(other), other);
});
