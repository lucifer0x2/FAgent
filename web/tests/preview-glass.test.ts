/** Glass and blurs that grow in the preview (Task 65, P11). */
import assert from "node:assert/strict";
import test from "node:test";
import type { Effect, Scene, SceneNode } from "../../renderer/types.ts";
import { behind, blursOf, reachBehind } from "../src/preview/backdrop.ts";
import { boxLayers, layerCounts } from "../src/preview/boxLayers.ts";
import { findImage } from "../src/preview/fillStyle.ts";
import { layerFilter, textureFilters } from "../src/preview/made.ts";
import { boxDeclarations, nodeDeclarations } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";

const box = (extra: Partial<SceneNode> = {}): SceneNode => ({
  id: "a", parentId: null, kind: "rectangle", bounds: { x: 10, y: 20, width: 100, height: 80 },
  lines: [], fontId: null, fontSize: 0, lineHeight: 0, fill: "transparent", assetId: null, fit: "contain",
  opacity: 1, clip: false, radius: 9, crop: null, ...extra,
});
const scene = (...nodes: SceneNode[]) => ({ nodes, assets: [] }) as unknown as Scene;
const image = findImage([], { images: new Map() } as never);
const glass: Effect = {
  type: "glass", radius: 3, refraction: 0.8, depth: 20, dispersion: 0.3, splay: 0, lightIntensity: 1, lightAngle: 0,
};
type Ends = [number, number];
const growing = (type: "blur" | "backdrop-blur", radius: Ends, angle = 180): Effect => ({ type, radius, angle });

test("a backdrop that grows is blurs under the box, each let in where it is due", () => {
  const down = behind(box({ effects: [growing("backdrop-blur", [0, 8])] }));
  // 2, 4 and 8 px, each over what the ones before have blurred.
  assert.deepEqual(down.map((css) => css["backdrop-filter"]), ["blur(2px)", "blur(3.464px)", "blur(6.928px)"]);
  assert.deepEqual(down.map((css) => css["mask-image"]), [
    "linear-gradient(180deg,transparent 0%,#000 25%)",
    "linear-gradient(180deg,transparent 25%,#000 50%)",
    "linear-gradient(180deg,transparent 50%,#000 100%)",
  ]);
  const up = behind(box({ effects: [growing("backdrop-blur", [6, 2], 90)] }));
  assert.deepEqual(up.map((css) => css["backdrop-filter"]), ["blur(2px)", "blur(2.236px)", "blur(5.196px)"]);
  assert.equal(up[0]["mask-image"], "none", "all of it is blurred at least that much");
  assert.equal(up[2]["mask-image"], "linear-gradient(90deg,#000 0%,transparent 75%)");
  const node = box({ effects: [growing("backdrop-blur", [0, 8])] });
  assert.equal(boxDeclarations(node, image)["backdrop-filter"], "none");
  assert.equal(boxLayers(node, image, () => ({})).below[0]["border-radius"], "9px 9px 9px 9px");
  assert.equal(reachBehind(node), 24);
});

test("glass is a blur with light on the edge that faces it", () => {
  const [css, ...others] = behind(box({ effects: [glass] }));
  assert.equal(others.length, 0);
  assert.equal(css["backdrop-filter"], "blur(3px)");
  const shadows = css["box-shadow"].split(/,(?=inset)/);
  // From above: a line at the top, a weaker one at the bottom.
  assert.equal(shadows[0], "inset 0px 1.25px 0.5px rgba(255,255,255,0.6)");
  assert.equal(shadows[1], "inset 0px -1.25px 0.5px rgba(255,255,255,0.36)");
  const flat = behind(box({ effects: [{ ...glass, radius: 0, lightIntensity: 0 }] }));
  assert.deepEqual([flat[0]["backdrop-filter"], flat[0]["box-shadow"]], ["none", "none"]);
  assert.equal(reachBehind(box({ effects: [glass] })), 9);
});

test("a layer that grows is one filter of even blurs whose shares add up", () => {
  const effect = growing("blur", [0, 8]);
  const node = box({ effects: [effect, { type: "blur", radius: 2 }] });
  const [filter, ...others] = textureFilters([scene(node, box({ id: "b", effects: [effect] }))]);
  assert.equal(others.length, 0, "one for boxes of a size");
  assert.equal(layerFilter(node), `url("#${filter.attributes.id}") blur(2px)`);
  const blurs = filter.children!.filter(({ tag }) => tag === "feGaussianBlur");
  assert.deepEqual(blurs.map(({ attributes }) => attributes.stdDeviation), [0, 2, 4, 8]);
  const shares = filter.children!.filter(({ tag }) => tag === "feImage").map(({ attributes }) => {
    const svg = decodeURIComponent(String(attributes.href));
    assert.match(svg, /x1="50" y1="0" x2="50" y2="80"/);
    return [...svg.matchAll(/offset="([\d.]+)" stop-opacity="(\d)"/g)].map(([, at, share]) => [+at, +share]);
  });
  for (const [k, stops] of shares.entries()) {
    assert.deepEqual(stops.map(([at]) => at), [0, 0.25, 0.5, 1]);
    assert.deepEqual(stops.map(([, share]) => share), [0, 1, 2, 3].map((i) => +(i === k)));
  }
  // The other way round the stops still go from 0 to 1.
  assert.deepEqual(blursOf(growing("blur", [8, 0]) as never).map(({ at }) => at), [1, 0.75, 0.5, 0]);
});

test("a state puts one in place of another, or of a shadow", () => {
  const shadow = { x: 0, y: 4, blur: 8, spread: 0, color: "#0008", inset: false, blendMode: "multiply" as const };
  const resting = box({ shadow: [shadow], effects: [growing("backdrop-blur", [0, 8])] });
  const hovered = box({ effects: [glass] });
  assert.equal(layerCounts([scene(resting), scene(hovered)]).get("a")!.below.length, 4);
  const { css } = stateStyles(scene(resting), { hover: scene(hovered) }, image);
  const rule = (k: number) => css.split("\n").find((line) => line.includes(`:hover>.oc-below-${k}{`))!;
  assert.match(rule(0), /mix-blend-mode:normal !important.*backdrop-filter:blur\(3px\) !important/);
  assert.match(rule(0), /mask-image:none !important/);
  for (const k of [1, 2, 3]) assert.match(rule(k), /\{display:none !important\}/);
  const back = stateStyles(scene(hovered), { hover: scene(resting) }, image).css.split("\n");
  assert.match(back.find((line) => line.includes("oc-below-0{"))!, /backdrop-filter:none !important;mask-image:none !important/);
});

test("a node that is a group has the blur of what is behind it itself", () => {
  const even: Effect = { type: "backdrop-blur", radius: 6 };
  const own = (node: SceneNode) =>
    [nodeDeclarations(node)["backdrop-filter"], boxDeclarations(node, image)["backdrop-filter"]];
  assert.deepEqual(own(box({ effects: [even] })), [undefined, "blur(6px)"]);
  assert.deepEqual(own(box({ opacity: 0.5 })), [undefined, "none"]);
  for (const group of [
    { opacity: 0.5 }, { mask: "#000" }, { blendMode: "multiply" as const },
    { effects: [even, { type: "blur", radius: 2 } as Effect] },
  ]) {
    const node = box({ effects: [even], radius: 9, ...group });
    assert.deepEqual(own(node), ["blur(6px)", "none"], JSON.stringify(group));
    assert.equal(nodeDeclarations(node)["border-radius"], "9px 9px 9px 9px");
  }
  // The light of a glass stays where it is, and a blur that grows is an even one.
  const pane = box({ opacity: 0.5, effects: [glass] });
  assert.deepEqual(own(pane), ["blur(3px)", "none"]);
  const [light] = behind(pane);
  assert.equal(light["backdrop-filter"], "none");
  assert.match(light["box-shadow"], /^inset/);
  assert.deepEqual(own(box({ opacity: 0.5, effects: [growing("backdrop-blur", [0, 8])] })), ["blur(4px)", "none"]);
  // A state that fades the node moves it there.
  const { css } = stateStyles(scene(box({ effects: [even] })), { hover: scene(box({ effects: [even], opacity: 0.5 })) }, image);
  assert.match(css, /:hover\{[^}]*opacity:0\.5 !important[^}]*\}/);
  assert.match(css, /:hover\{[^}]*backdrop-filter:blur\(6px\) !important/);
  assert.match(css, /:hover>\.oc-box\{backdrop-filter:none !important\}/);
});
