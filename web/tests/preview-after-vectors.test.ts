// Joined shapes and tapered strokes in the HTML preview, without a browser: `after-vectors-smoke.mjs`
// compares the pictures.
import assert from "node:assert/strict";
import test from "node:test";
import type { Bounds, Scene, SceneNode, SceneVector, VectorPart } from "../../renderer/types.ts";
import { shapeArea, shapeMarkup } from "../src/preview/joined.ts";
import { madePictures, needsPictures, readPictures, type MadePictures } from "../src/preview/made.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { appendVector, shapeAreas } from "../src/preview/vectorContent.ts";
import { vectorDeclarations } from "../src/preview/vectorPaint.ts";

const node = (patch: Partial<SceneNode>) =>
  ({
    id: "n", kind: "vector", parentId: null, bounds: { x: 30, y: 40, width: 100, height: 50 },
    lines: [], fill: "transparent", opacity: 1, radius: 0, ...patch,
  }) as SceneNode;
const icon = (vector: Partial<SceneVector>) =>
  node({ vector: { viewBox: [0, 0, 24, 24], parts: [{ d: "M0 0h9" }], ...vector } });
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;

test("each entry of a shape is drawn into a mask by its operation", () => {
  const vector = icon({
    parts: [
      { d: "A" },
      { d: "B", op: "subtract" },
      { d: "C", op: "intersect", fillRule: "evenodd" },
      { d: "D", op: "exclude" },
      { d: "E", op: "union" },
    ],
  }).vector!;
  const area = { x: -1, y: -2, width: 30, height: 40 };
  const { url, masks } = shapeMarkup(vector, "s", area);
  assert.equal(url, 'url("#s-1")');
  assert.deepEqual(masks.map(({ attributes }) => attributes.id), ["s-0", "s-1"]);
  for (const { attributes, children } of masks)
    for (const one of [attributes, children![0].attributes])
      assert.deepEqual({ x: one.x, y: one.y, width: one.width, height: one.height }, area);
  const looks = (k: number) =>
    masks[k].children!.map(({ tag, attributes: { d, fill, mask, style } }) => [tag, d, fill, mask ?? style]);
  assert.deepEqual(looks(0), [
    ["rect", undefined, "#000", undefined],
    ["path", "A", "#fff", undefined],
    ["path", "B", "#000", undefined],
  ]);
  assert.deepEqual(looks(1), [
    ["rect", undefined, "#000", undefined],
    ["path", "C", "#fff", 'url("#s-0")'],
    ["path", "D", "#fff", "mix-blend-mode:difference"],
    ["path", "E", "#fff", undefined],
  ]);
  assert.equal(masks[1].children![1].attributes["fill-rule"], "evenodd");
});

test("a shape has the vector's fill once, however many entries it has", () => {
  const parts = [{ d: "A" }, { d: "B", op: "exclude" as const }];
  const { svg, parts: painted, over } = vectorDeclarations(icon({ parts, fill: "#f00" }).vector!);
  assert.equal(svg.fill, "#f00");
  assert.equal(painted.length, 1);
  assert.equal(painted[0].fill, "inherit");
  assert.deepEqual(over, [[]]);
});

const line = (stroke: object) => icon({ stroke: { color: "#00f", width: 4, ...stroke } as never });

test("the outline of a taper is filled in place of its stroke", () => {
  const taper = line({ taper: [1, 0] });
  assert.equal(needsPictures(scene(taper)), true);
  assert.equal(needsPictures(scene(line({}))), false);
  const made = madePictures([
    { scene: scene(taper), pictures: { outlines: [{ nodeId: "n", parts: ["ONE"] }] } },
  ]);
  const all = vectorDeclarations(taper.vector!, [], made.tapers(taper));
  assert.equal(all.parts[0].stroke, "none");
  const [own, outline] = all.over[0];
  assert.equal(own.stroke, "none");
  assert.deepEqual(outline, { display: "inline", fill: "#00f", "fill-opacity": "1" });
});

test("a state shows its own outline, or the stroke when that is even", () => {
  const [rest, hover, focus] = [line({ taper: [1, 0] }), line({ taper: [1, 0.5] }), line({})];
  const [atRest, hovered] = [scene(rest), scene(hover)];
  const made = madePictures([
    { scene: atRest, pictures: { outlines: [{ nodeId: "n", parts: ["ONE"] }] } },
    { scene: hovered, pictures: { outlines: [{ nodeId: "n", parts: ["TWO"] }] } },
  ]);
  const { css } = stateStyles(atRest, { hover: hovered, focus: scene(focus) }, made);
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  assert.match(css, /:hover>\.oc-box>\.oc-vector>\.oc-part-0-2\{display:inline !important;fill:#00f/);
  assert.match(css, /:focus[^{]*>\.oc-box>\.oc-vector>\.oc-part-0-0\{[^}]*stroke:#00f !important/);
});

test("while two states hold, only the later one's stroke shows", () => {
  const [rest, hover, down] = [line({}), line({ taper: [1, 0] }), line({ taper: [0, 1] })];
  const [resting, hovered, pressed] = [rest, hover, down].map((one) => scene(one));
  const outline = (d: string) => ({ outlines: [{ nodeId: "n", parts: [d] }] });
  const made = madePictures([
    { scene: hovered, pictures: outline("ONE") },
    { scene: pressed, pictures: outline("TWO") },
  ]);
  const css = (states: object) => stateStyles(resting, states, made).css;
  const both = css({ hover: hovered, pressed });
  assert.match(both, /:active>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  assert.match(both, /:active>\.oc-box>\.oc-vector>\.oc-part-0-2\{display:inline !important/);
  // A solid one hides both outlines.
  const solid = css({ hover: hovered, pressed: scene(line({ color: "#0f0" })) });
  assert.match(solid, /:active>\.oc-box>\.oc-vector>\.oc-part-0-0\{[^}]*stroke:#0f0 !important/);
  assert.match(solid, /:active>\.oc-box>\.oc-vector>\.oc-part-0-1\{display:none !important/);
  // One that changes something else leaves the stroke of the other.
  const faint = css({ hover: hovered, pressed: scene({ ...rest, opacity: 0.5 }) });
  assert.doesNotMatch(faint, /:active>\.oc-box/);
});

test("a taper of which nothing is seen has no stroke, and one that nobody drew an even one", () => {
  const two = icon({
    parts: [{ d: "M12 12h0" }, { d: "M2 20h20" }, { d: "M2 9h9", stroke: { taper: [1, 1] } }],
    stroke: { color: "#00f", width: 4, taper: [0, 1] },
  });
  const strokes = (made?: MadePictures) => {
    const { parts, over } = vectorDeclarations(two.vector!, [], made?.tapers(two));
    return parts.map((part, k) => over[k][0]?.stroke ?? part.stroke);
  };
  const outlines = [{ nodeId: "n", parts: [null, "TWO", null] }];
  const all = { scene: scene(two), pictures: { outlines } };
  assert.deepEqual(strokes(madePictures([all])), ["none", "none", "#00f"]);
  // No part of it is seen: the server leaves out the vector.
  assert.deepEqual(strokes(madePictures([{ ...all, pictures: { outlines: [] } }])), ["none", "none", "#00f"]);
  assert.deepEqual(strokes(), ["#00f", "#00f", "#00f"]);
});

test("pictures that cannot be read leave the rest of the preview", async () => {
  const [rest, hover] = [line({ taper: [1, 0] }), line({ taper: [0, 1] })];
  const jobs = [
    { jobId: "one", scene: scene(rest) },
    { jobId: "a/b", scene: scene(hover) },
    { jobId: "even", scene: scene(line({})) },
  ];
  const asked: string[] = [];
  const read = async (path: string) => {
    asked.push(path);
    if (path.includes("one")) return { outlines: [{ nodeId: "n", parts: ["ONE"] }] };
    throw new Error("Busy");
  };
  const again = async (): Promise<never> => assert.fail("nobody has let go of it");
  const { made, diagnostics } = await readPictures(jobs, read, again);
  assert.deepEqual(asked, ["/api/v1/jobs/one/pictures", "/api/v1/jobs/a%2Fb/pictures"]);
  assert.deepEqual(diagnostics, ["Strokes that taper are shown even: Busy"]);
  assert.deepEqual(made!.tapers(rest), { all: [["ONE"]], own: ["ONE"] });
  // The one without pictures shows its stroke, and not the outline of the other.
  const { over } = vectorDeclarations(hover.vector!, [], made!.tapers(hover));
  assert.deepEqual([over[0][0].stroke, over[0][1].display], ["#00f", "none"]);
  assert.deepEqual(await readPictures(jobs.slice(2), read, again), { made: undefined, diagnostics: [] });
});

test("a job that the server has let go of is asked for again, once", async () => {
  const gone = Object.assign(new Error("Render job is unavailable"), { code: "JOB_NOT_FOUND" });
  const jobs = [line({}), line({ taper: [1, 0] })].map((one, k) => ({ jobId: `old${k}`, scene: scene(one) }));
  const pictures = { outlines: [{ nodeId: "n", parts: ["ONE"] }] };
  const asked: (string | number)[] = [];
  const read = (kept: string) => async (path: string) => {
    asked.push(path.split("/")[4]);
    if (!path.includes(kept)) throw gone;
    return pictures;
  };
  const again = async (index: number) => {
    asked.push(index);
    return { jobId: "new", scene: scene(line({ taper: [1, 0] })) };
  };
  const { made, diagnostics } = await readPictures(jobs, read("new"), again);
  assert.deepEqual([asked, diagnostics], [["old1", 1, "new"], []]);
  assert.deepEqual(made!.tapers(jobs[1].scene.nodes[0])!.own, ["ONE"]);
  const none = await readPictures(jobs, read("none"), again);
  assert.deepEqual(none, { made: undefined, diagnostics: ["Strokes that taper are shown even: Render job is unavailable"] });
});

/** The boxes of paths, as a page would say them. */
const BOXES: Record<string, Bounds> = {
  disc: { x: 2, y: 2, width: 20, height: 20 },
  far: { x: -500, y: 0, width: 40, height: 10 },
  all: { x: -9000, y: -9000, width: 20_000, height: 20_000 },
  half: { x: -9000, y: -9000, width: 9012, height: 20_000 },
  line: { x: 0, y: 900, width: 9, height: 0 },
};
const shape = (...entries: [d: string, op?: VectorPart["op"]][]) =>
  icon({ parts: entries.map(([d, op]) => ({ d, op })) }).vector!;

test("the box that a shape is cut from is around what it can cover, however far out", () => {
  const edges = (...entries: Parameters<typeof shape>) => {
    const { x, y, width, height } = shapeArea(shape(...entries), (d) => BOXES[d]);
    return [x, y, x + width, y + height].map((v) => Math.round(v * 10) / 10);
  };
  // A tenth of the view box is for the pixels along the edge.
  const disc = [-0.4, -0.4, 24.4, 24.4];
  assert.deepEqual(edges(["disc"], ["disc", "union"]), disc);
  assert.deepEqual(edges(["disc"], ["far", "union"]), [-502.4, -2.4, 24.4, 24.4]);
  assert.deepEqual(edges(["disc"], ["far", "exclude"]), [-502.4, -2.4, 24.4, 24.4]);
  // What takes away or cuts off is often far larger.
  assert.deepEqual(edges(["disc"], ["all", "subtract"]), disc);
  assert.deepEqual(edges(["disc"], ["all", "intersect"]), disc);
  assert.deepEqual(edges(["disc"], ["half", "intersect"]), [-0.4, -0.4, 14.4, 24.4]);
  assert.deepEqual(edges(["disc"], ["line", "union"]), disc);
  const nothing = [0, 0, 0, 0];
  assert.deepEqual(edges(["disc"], ["far", "intersect"]), nothing);
  assert.deepEqual(edges(["disc"], ["line", "intersect"], ["all", "intersect"]), nothing);
  assert.deepEqual(edges(["disc"], ["far", "intersect"], ["disc", "union"]), disc);
});

test("a page lays out the paths of all shapes once, and each is cut from its own box", () => {
  const log: string[] = [];
  class Element {
    tag: string;
    children: Element[] = [];
    attributes: Record<string, unknown> = {};
    style = { setProperty: () => {} };
    constructor(tag: string) {
      this.tag = tag;
    }
    setAttribute(name: string, value: unknown) {
      this.attributes[name] = value;
    }
    append(...children: Element[]) {
      this.children.push(...children);
    }
    getBBox() {
      log.push("box");
      return BOXES[this.attributes.d as string];
    }
    remove() {
      log.push("remove");
    }
  }
  const body = { append: ({ children }: Element) => log.push(`${children.length} paths`) };
  const before = globalThis.document;
  globalThis.document = { body, createElementNS: (_: string, tag: string) => new Element(tag) } as never;
  try {
    const nodes = ["a", "b", "c"].map((id, k) => {
      const vector = k ? shape(["disc"], [k > 1 ? "far" : "all", "exclude"]) : icon({}).vector!;
      return { ...node({ vector }), id };
    });
    const areas = shapeAreas(nodes);
    assert.deepEqual(log, ["3 paths", "box", "box", "box", "remove"]);
    assert.deepEqual([...areas.keys()], ["b", "c"]);
    const box = new Element("div");
    appendVector(box as never, nodes[2], [], undefined, areas.get("c"));
    const [mask, rect] = box.children[0].children;
    assert.deepEqual([mask.tag, rect.tag], ["mask", "rect"]);
    for (const { attributes } of [mask, rect])
      assert.deepEqual([attributes.x, attributes.width], ["-502.4", "526.8"]);
    // Without a shape nothing is laid out.
    assert.equal(shapeAreas(nodes.slice(0, 1)).size, 0);
    assert.equal(log.length, 5);
  } finally {
    globalThis.document = before;
  }
});
