/** Adjusted images as SVG filters (Task 65, P7), with the numbers of the painters. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import type { Adjust, ImagePaint, Scene, SceneNode } from "../../renderer/types.ts";
import { adjustFilters, adjustUrl, curves } from "../src/preview/adjust.ts";
import { layersOf } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { serverMarkup } from "../src/preview/vectorServer.ts";

const find = () => ({ url: "/p.png", width: 40, height: 20 });
const node = (extra: Partial<SceneNode> = {}): SceneNode => ({
  id: "a", parentId: null, kind: "rectangle", bounds: { x: 0, y: 0, width: 100, height: 80 },
  lines: [], fontId: null, fontSize: 0, lineHeight: 0, fill: "#eeeeee", assetId: null, fit: "contain",
  opacity: 1, clip: false, radius: 0, crop: null, ...extra,
});
const scene = (...nodes: SceneNode[]) => ({ nodes }) as Scene;
const photo = (adjust?: Adjust, more = {}): ImagePaint => ({ type: "image", assetId: "p", fit: "cover", ...(adjust && { adjust }), ...more });
const gray = { saturation: -1 };

test("curves and matrix are those of the painters", () => {
  const known: { adjust: Adjust; channels: number[][]; matrix: number[][] }[] = JSON.parse(
    readFileSync(new URL("../../fixtures/adjust.json", import.meta.url), "utf8"),
  );
  assert.equal(known.length, 16);
  for (const { adjust, channels, matrix } of known) {
    const own = curves(adjust);
    const pairs = [[own.channels, channels], [own.matrix, matrix]].flatMap(([a, b]) =>
      a.flatMap((row, i) => row.map((v, k) => [v, b[i][k]])));
    assert.equal(pairs.length, 3 * 33 + 9);
    for (const [v, expected] of pairs) assert.ok(Math.abs(v - expected) < 1e-5, JSON.stringify(adjust));
  }
});

test("there is one filter for each way an image is adjusted, in any place and state", () => {
  const warm = { temperature: 0.5 };
  const base = scene(
    node({ kind: "image", assetId: "p", adjust: gray }),
    node({ id: "b", fill: "transparent", extraFills: [photo(gray)] }),
    node({ id: "c", stroke: { color: ["#0", "#0", "#0", "#0"], width: [1, 1, 1, 1], align: "inside", paint: photo(warm) } }),
    node({ id: "d", extraFills: [photo()] }),
  );
  const state = scene(node({ id: "d", extraFills: [photo({ tint: 1 })] }));
  const filters = adjustFilters([base, state]);
  const urls = (all: typeof filters) => all.map(({ attributes }) => `url("#${attributes.id}")`);
  assert.deepEqual(urls(filters), [adjustUrl(gray), adjustUrl(warm), adjustUrl({ tint: 1 })]);
  const line = (color: ImagePaint) => scene(node({ kind: "vector", fill: "transparent", vector: {
    viewBox: [0, 0, 9, 9], stroke: { color, width: 1, cap: "round", join: "round" }, parts: [{ d: "M0 0h9" }],
  } }));
  assert.deepEqual(urls(adjustFilters([line(photo(gray)), line(photo(warm))])), [adjustUrl(gray), adjustUrl(warm)]);
  assert.deepEqual(filters[0].children!.map(({ tag }) => tag), ["feComponentTransfer", "feColorMatrix"]);
  assert.deepEqual(adjustFilters([scene(node({ extraFills: [photo()] }))]), []);
});

test("an adjusted fill is an element of its own, and a picture in a pattern has the filter", () => {
  const { fills } = layersOf(node({ extraFills: [photo(gray), "#0003"] }), find);
  assert.deepEqual(fills.map((fill) => fill.filter), [adjustUrl(gray), "none"]);
  assert.deepEqual(layersOf(node({ extraFills: [photo()] }), find).fills, []);
  const bounds = { x: 0, y: 0, width: 100, height: 80 };
  const crop = { x: 0, y: 0, width: 0.5, height: 1 };
  for (const more of [{}, { fit: "tile" }, { crop }]) {
    const server = serverMarkup({ id: "s", paint: photo(gray, more) }, bounds, [0, 0, 100, 80], find)!;
    assert.match(JSON.stringify(server), /"filter":"url\(\\"#oc-adjust-0_0_-1_0_0_0_0\\"\)"/);
  }
});

test("a state gives an image another filter, and takes it away", () => {
  const css = (from: SceneNode, to: SceneNode) => stateStyles(scene(from), { hover: scene(to) }, find).css;
  const [plain, faded] = [photo(undefined, { opacity: 0.5 }), photo(gray, { opacity: 0.5 })].map((paint) => node({ extraFills: [paint] }));
  assert.match(css(plain, faded), /oc-layer-0\{[^}]*filter:url\("#oc-adjust-0_0_-1/);
  assert.match(css(faded, plain), /oc-layer-0\{[^}]*filter:none/);
});
