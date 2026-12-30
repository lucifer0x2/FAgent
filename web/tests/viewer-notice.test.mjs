import assert from "node:assert/strict";
import test from "node:test";
import { sceneModule } from "./scene-module.mjs";

const { undrawnProperties, undrawnVectors } = await sceneModule("undrawnVectors");
const { viewerNotice } = await sceneModule("../app/viewerNotice");

const scene = (...kinds) => ({
  nodes: kinds.map((kind, i) => ({
    id: `n${i}`,
    kind: kind.replace("hidden ", ""),
    ...(kind.startsWith("hidden") ? { hidden: true } : {}),
  })),
});
const VECTORS =
  "VECTOR_NOT_DRAWN: 12 icons and shapes are not drawn by the Canvas2D fallback";
const TEXTS =
  "CANVAS_NOT_DRAWN: nodes are without fontVariations (1) in the Canvas2D fallback";
const ENGINE = "Vello renderer unavailable; using Canvas2D: no GPU";
const SERVER = "Browser scene unavailable; using server scene: no module";

test("one notice counts the shown vectors of every scene; none without vectors", () => {
  assert.deepEqual(undrawnVectors([]), []);
  assert.deepEqual(undrawnVectors([undefined, scene("frame", "text")]), []);
  assert.deepEqual(undrawnVectors([scene("frame", "hidden vector")]), []);
  assert.deepEqual(undrawnVectors([scene("vector", "hidden vector")]), [
    "VECTOR_NOT_DRAWN: 1 icon or shape is not drawn by the Canvas2D fallback",
  ]);
  const twelve = [
    scene("frame", ...Array(7).fill("vector")),
    undefined,
    scene(...Array(5).fill("vector"), "image"),
  ];
  assert.deepEqual(undrawnVectors(twelve), [VECTORS]);
});

test("what is faded out is not missed, as in the server's note about its PNG", () => {
  // The scene of `vector_diagnostics.rs`.
  const node = (id, parentId, kind, more = {}) => ({ id, parentId, kind, opacity: 1, ...more });
  const nodes = [
    node("frame", null, "frame"),
    node("hidden", "frame", "vector", { hidden: true }),
    node("faded", "frame", "group", { opacity: 0 }),
    node("under", "faded", "vector"),
    node("bar", "frame", "frame"),
    node("search", "bar", "vector"),
    node("bell", "bar", "vector"),
    node("ghost", "bar", "vector", { opacity: 0 }),
    node("late", "frame", "vector"),
  ];
  assert.deepEqual(undrawnVectors([{ nodes }]), [
    "VECTOR_NOT_DRAWN: 3 icons and shapes are not drawn by the Canvas2D fallback",
  ]);
});

test("what texts lack is counted by property over all scenes", () => {
  const text = (id, more) => ({ id, parentId: null, kind: "text", opacity: 1, lines: [], ...more });
  assert.deepEqual(undrawnProperties([undefined, scene("vector"), { nodes: [text("a", {})] }]), []);
  const plain = { line: "underline", offset: 1, thickness: 1 };
  const one = {
    nodes: [
      text("a", { fontFeatures: { tnum: 1 }, decoration: plain }),
      text("b", { fontFeatures: { tnum: 1 }, decoration: { ...plain, style: "wavy" } }),
      text("c", { decoration: plain, lines: [{ gaps: [[1, 2]] }] }),
      text("d", { textPath: { path: "M0 0h9" }, hidden: true }),
      text("e", { textPath: { path: "M0 0h9" }, opacity: 0 }),
    ],
  };
  const other = { nodes: [text("f", { textPath: { path: "M0 0h9" }, decoration: { ...plain, color: "#f00" } })] };
  assert.deepEqual(undrawnProperties([one, other]), [
    "CANVAS_NOT_DRAWN: nodes are without fontFeatures (2), textDecoration (3), textPath (1) in the Canvas2D fallback",
  ]);
  assert.deepEqual(undrawnVectors([one, other]), []);
});

test("what nodes lack is counted by property over all scenes", () => {
  const bounds = { x: 0, y: 0, width: 120, height: 48 };
  const box = (id, more) => ({ id, parentId: null, kind: "rectangle", opacity: 1, radius: 8, bounds, ...more });
  const plain = { width: [1, 1, 1, 1], align: "inside", dash: [4, 2] };
  const linear = { type: "linear", angle: 0, stops: [] };
  const none = [undefined, scene("vector"), { nodes: [
    box("a", { fill: linear, shadow: [{ y: 1 }] }), box("b", { stroke: plain }),
    // A vector is missing as a whole.
    box("c", { kind: "vector", effects: [{ type: "blur" }], rotate: 4 }),
  ] }];
  assert.deepEqual(undrawnProperties(none), []);
  const one = {
    nodes: [
      box("a", { cornerSmoothing: 0.6, stroke: plain }),
      box("b", { cornerSmoothing: 1, stroke: { ...plain, cap: "round" } }),
      box("c", { stroke: { ...plain, dashes: [4, 2, 1, 2] } }),
      box("d", { cornerSmoothing: 1, hidden: true }),
      box("e", { cornerSmoothing: 1, opacity: 0 }),
      // As round as with it.
      box("pill", { cornerSmoothing: 1, radius: 999 }),
    ],
  };
  const other = { nodes: [box("f", { stroke: { ...plain, dashOffset: 3 } })] };
  assert.deepEqual(undrawnProperties([one, other]), [
    "CANVAS_NOT_DRAWN: nodes are without cornerSmoothing (2), stroke (3) in the Canvas2D fallback",
  ]);
  assert.deepEqual(undrawnVectors([one, other]), []);
  const text = (id, more) => box(id, { kind: "text", ...more });
  const all = {
    nodes: [
      box("a", { extraFills: ["#0003"], rotate: 30, effects: [{ type: "blur", radius: 2 }] }),
      box("b", { stroke: { ...plain, paint: linear }, shadow: [{ y: 1 }, { blendMode: "multiply" }] }),
      box("c", { repeat: { type: "radial", count: 3 }, flip: "x", mask: "#000", adjust: {}, blendMode: "hue" }),
      box("d", { kind: "vector", isMask: "alpha", mask: "#000" }),
      text("e", { fill: linear, textStroke: {}, textShadow: [{}] }),
      text("f", { fontFeatures: { tnum: 1 }, fontVariations: { wdth: 85 }, textPath: {}, decoration: { line: "underline" } }),
      text("g", { decoration: { line: "underline", style: "wavy" } }),
      text("h", { lines: [{ text: "a" }, { text: "g", gaps: [[0, 4]] }] }),
    ],
  };
  assert.deepEqual(undrawnProperties([all]), [
    "CANVAS_NOT_DRAWN: nodes are without fill (2), effects (1), stroke (2), shadow (2), fontFeatures (1), " +
      "fontVariations (1), textDecoration (2), textPath (1), blendMode (1), adjust (1), mask (1), isMask (1), " +
      "rotate (1), flip (1), repeat (1) in the Canvas2D fallback",
  ]);
});

test("a scene is counted once, however often a board publishes", () => {
  let reads = 0;
  const counted = {
    get nodes() {
      reads++;
      return [{ id: "a", kind: "vector" }];
    },
  };
  undrawnVectors([counted]);
  undrawnVectors([counted, scene("vector")]);
  undrawnProperties([counted]);
  assert.equal(reads, 1);
});

test("vectors and what texts lack show with the bar off and beside a fallback; other notices stay opt-in", () => {
  const notice = (diagnostics, optIn, missing = [], project = {}) =>
    viewerNotice({ diagnostics, missing }, project, optIn);
  const font = "Missing font: brand";
  // Off: only what makes the canvas differ from the design.
  assert.equal(notice(["TEXT_CLIPPED"], false, [font]), "");
  assert.equal(notice(["TEXT_CLIPPED", VECTORS], false, [font]), VECTORS);
  assert.equal(notice([ENGINE, "TEXT_CLIPPED"], false), ENGINE);
  assert.equal(
    notice([ENGINE, SERVER, VECTORS], false),
    `${ENGINE} · ${VECTORS}`,
  );
  assert.equal(notice([SERVER, VECTORS], false), `${SERVER} · ${VECTORS}`);
  // On: vectors never hide a missing resource or another diagnostic.
  assert.equal(notice(["TEXT_CLIPPED", VECTORS], true, [font]), `${VECTORS} · ${font}`);
  assert.equal(notice(["TEXT_CLIPPED", VECTORS], true), `${VECTORS} · TEXT_CLIPPED`);
  assert.equal(notice([ENGINE, VECTORS], true, [font]), `${ENGINE} · ${VECTORS}`);
  // What texts lack is like a missing vector, beside one or alone.
  assert.equal(notice([ENGINE, VECTORS, TEXTS], true), `${ENGINE} · ${VECTORS} · ${TEXTS}`);
  assert.equal(notice([ENGINE, TEXTS], false), `${ENGINE} · ${TEXTS}`);
  assert.equal(notice(["TEXT_CLIPPED", TEXTS], false), TEXTS);
  assert.equal(notice(["TEXT_CLIPPED", TEXTS], true, [font]), `${TEXTS} · ${font}`);
  assert.equal(notice(["TEXT_CLIPPED", TEXTS], true), `${TEXTS} · TEXT_CLIPPED`);
  // Without either the order is the old one.
  assert.equal(notice(["TEXT_CLIPPED"], true, [font]), font);
  assert.equal(notice(["TEXT_CLIPPED"], true), "TEXT_CLIPPED");
  assert.equal(notice([], true, [], { notice: "Page removed" }), "Page removed");
  assert.equal(notice([], false, [], { error: "Offline", notice: "x" }), "");
  assert.equal(notice([ENGINE], true, [font], { error: "Offline" }), "Offline");
  assert.equal(
    notice([VECTORS], false, [], { error: "Offline" }),
    `Offline · ${VECTORS}`,
  );
});
