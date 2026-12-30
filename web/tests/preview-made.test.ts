/** Noise, patterns, meshes and the effects that are made textures in the preview (Task 65, P10). */
import assert from "node:assert/strict";
import test from "node:test";
import type { Effect, MadePaint, Scene, SceneNode } from "../../renderer/types.ts";
import { dressedNodes } from "../src/preview/dressed.ts";
import { backgroundDeclarations, findImage, type FindImage } from "../src/preview/fillStyle.ts";
import {
  layerFilter, madePictures, needsPictures, pictureDeclarations, readPictures, textureFilters,
} from "../src/preview/made.ts";
import { boxDeclarations, nodeDeclarations } from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { serverMarkup } from "../src/preview/vectorServer.ts";

const box = (extra: Partial<SceneNode> = {}): SceneNode => ({
  id: "a", parentId: null, kind: "rectangle", bounds: { x: 10, y: 20, width: 100, height: 80 },
  lines: [], fontId: null, fontSize: 0, lineHeight: 0, fill: "transparent", assetId: null, fit: "contain",
  opacity: 1, clip: false, radius: 0, crop: null, ...extra,
});
const scene = (...nodes: SceneNode[]) => ({ nodes, assets: [] }) as unknown as Scene;
const noise: MadePaint = { type: "noise", size: 1, density: 0.5, colors: ["#000"], seed: 0 };
const mesh: MadePaint = { type: "mesh", points: [[0, 0, "#fff"], [1, 0, "#000"], [0, 1, "#f00"]] };
const texture: Effect = { type: "texture", size: 4, radius: 6 };
const dither: Effect = { type: "dither", size: 2 };

const found = (of: Scene, nodes: { nodeId: string; uri: string; area: [number, number, number, number] }[] = []) => {
  const paints = [
    { paint: noise, uri: "data:noise", area: [0, 0, 128, 128] as [number, number, number, number] },
    { paint: mesh, uri: "data:mesh", area: [0, 0, 1, 1] as [number, number, number, number] },
  ];
  return { scene: of, pictures: { paints, nodes, outlines: [] } };
};
const images = (...all: ReturnType<typeof found>[]): FindImage =>
  findImage([], { images: new Map() } as never, madePictures(all));

test("only a scene with something that is a picture asks for them", () => {
  assert.equal(needsPictures(scene(box({ fill: "#fff", effects: [{ type: "blur", radius: 4 }, texture] }))), false);
  const blended = { ...noise, blendMode: "multiply" as const };
  for (const node of [
    box({ extraFills: [blended] }),
    box({ kind: "text", fill: mesh }),
    box({ vector: { viewBox: [0, 0, 1, 1], fill: noise, parts: [] } }),
    box({ stroke: { color: ["", "", "", ""], width: [1, 1, 1, 1], align: "inside", paint: noise } }),
    box({ effects: [{ type: "halftone", size: 4 }] }),
  ])
    assert.equal(needsPictures(scene(node)), true);
});

test("a tile repeats in its size, a mesh is stretched, and one without a picture is nothing", () => {
  const image = images(found(scene()));
  const css = boxDeclarations(box({ fill: "#fff", extraFills: [mesh, { ...noise, blendMode: "multiply" }] }), image);
  assert.equal(css["background-color"], "#fff");
  assert.equal(css["background-image"], 'url("data:noise"),url("data:mesh")');
  assert.equal(css["background-size"], "128px 128px,100% 100%");
  assert.equal(css["background-repeat"], "repeat,no-repeat");
  assert.equal(css["background-blend-mode"], "multiply,normal");
  const other = backgroundDeclarations([{ ...noise, seed: 4 }], box().bounds, image);
  assert.equal(other["background-image"], "linear-gradient(transparent,transparent)");
});

test("in an SVG they are patterns, for texts, strokes and vectors", () => {
  const image = images(found(scene()));
  const markup = (paint: MadePaint) => serverMarkup({ id: "s", paint }, box().bounds, [0, 0, 100, 80], image)!;
  const tile = markup(noise);
  assert.deepEqual([tile.tag, tile.attributes.width, tile.children![0].attributes.href], ["pattern", 128, "data:noise"]);
  const whole = markup(mesh);
  // Its cell is larger than the box, which a path may reach out of.
  assert.deepEqual([whole.attributes.width, whole.children![0].attributes.width], [300, 100]);
  assert.equal(serverMarkup({ id: "s", paint: { ...noise, seed: 9 } }, box().bounds, [0, 0, 100, 80], image), undefined);
});

test("a texture is a filter in its place in the list, one for each size of a box", () => {
  const node = box({ effects: [{ type: "blur", radius: 2 }, texture, { type: "backdrop-blur", radius: 9 }] });
  const filter = nodeDeclarations(node).filter;
  assert.equal(filter, 'blur(2px) url("#oc-texture-4-6-100-80")');
  const small = box({ id: "b", bounds: { x: 0, y: 0, width: 10.5, height: 8 }, effects: [texture] });
  const filters = textureFilters([scene(node, small), scene(node)]);
  assert.deepEqual(filters.map((f) => f.attributes.id), ["oc-texture-4-6-100-80", "oc-texture-4-6-10_5-8"]);
  const [turbulence, moved] = filters[0].children!;
  assert.deepEqual([turbulence.attributes.baseFrequency, moved.attributes.scale], [0.125, 12]);
  assert.equal(layerFilter(box()), "none");
});

test("a node with an effect on pixels is its picture, which has its other effects", () => {
  const node = box({ effects: [{ type: "blur", radius: 2 }, dither] });
  const own = scene(node);
  const image = images(found(own, [{ nodeId: "a", uri: "data:a", area: [4, 14, 112, 92] }]));
  assert.equal(nodeDeclarations(node, image).filter, "none");
  assert.deepEqual(pictureDeclarations(node, image.made), {
    display: "block", left: "-6px", top: "-6px", width: "112px", height: "92px", "background-image": 'url("data:a")',
  });
  // Until it is there, what CSS has of it.
  assert.equal(nodeDeclarations(node).filter, "blur(2px)");
  assert.deepEqual(pictureDeclarations(node), { display: "none" });
  assert.deepEqual([...dressedNodes(own).pictured], ["a"]);
});

test("a state brings its own picture, or shows again what the resting one stood for", () => {
  const at: [number, number, number, number] = [10, 20, 100, 80];
  const [rest, dotted] = [scene(box()), scene(box({ effects: [dither], cornerSmoothing: 0.6 }))];
  const [r, h] = [found(rest), found(dotted, [{ nodeId: "a", uri: "data:h", area: at }])];
  const css = stateStyles(rest, { hover: dotted }, images(r, h)).css;
  assert.match(css, /:hover>\.oc-picture\{display:block !important;.*url\("data:h"\) !important\}/);
  assert.match(css, /:hover>:not\(\.oc-picture\)\{opacity:0 !important\}/);
  const back = stateStyles(dotted, { hover: rest }, images(r, h)).css;
  assert.match(back, /:hover>\.oc-picture\{display:none !important\}/);
  assert.match(back, /:hover>:not\(\.oc-picture\)\{opacity:1 !important\}/);
  assert.equal(stateStyles(dotted, { hover: dotted }, images(h)).css, "");
});

test("a pattern has the picture of its own scene, though both write it alike", () => {
  const dots = (): MadePaint => ({ type: "pattern", nodeId: "dots" });
  const own = (uri: string, of: Scene) => {
    const area = [0, 0, 8, 8] as [number, number, number, number];
    return { scene: of, pictures: { paints: [{ paint: dots(), uri, area }], nodes: [], outlines: [] } };
  };
  const filled = () => scene(box({ extraFills: [dots()] }), box({ id: "t", kind: "text", fill: dots() }));
  const [rest, hover, pressed] = [filled(), filled(), filled()];
  const image = findImage([], { images: new Map() } as never,
    madePictures([own("data:rest", rest), own("data:hover", hover), own("data:rest", pressed)]));
  const uri = (of: Scene) => boxDeclarations(of.nodes[0], image)["background-image"];
  assert.deepEqual([rest, hover, pressed].map(uri), ['url("data:rest")', 'url("data:hover")', 'url("data:rest")']);
  const { css, servers } = stateStyles(rest, { hover, pressed }, image);
  assert.equal(servers.get("t")!.length, 2, "a text refers to each");
  assert.match(css, /:hover>\.oc-box\{background-image:url\("data:hover"\) !important\}/);
  assert.ok(!css.includes(":active"), css);
});

test("a preview without its pictures says so and shows the rest", async () => {
  const [plain, noisy, other] = [scene(box()), scene(box({ fill: noise })), scene(box({ fill: mesh }))];
  const jobs = [{ jobId: "a", scene: plain }, { jobId: "b/1", scene: noisy }, { jobId: "c", scene: other }, { jobId: "d" }];
  const asked: string[] = [];
  const { made, diagnostics } = await readPictures(jobs, async (path) => {
    asked.push(path);
    if (path.includes("/b")) throw new Error("Render job exceeded its deadline");
    return found(other).pictures;
  }, async () => assert.fail("nobody has let go of it"));
  assert.deepEqual(asked, ["/api/v1/jobs/b%2F1/pictures", "/api/v1/jobs/c/pictures"]);
  assert.equal(made!.paint(mesh)!.uri, "data:mesh");
  assert.equal(diagnostics.length, 1);
  assert.match(diagnostics[0], /are not shown: Render job exceeded its deadline$/);
  assert.deepEqual(await readPictures([jobs[0]], async () => assert.fail(), async () => assert.fail()), { made: undefined, diagnostics: [] });
});
