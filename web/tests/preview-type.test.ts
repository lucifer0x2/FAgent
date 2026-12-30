// Features, axes and decorations in the HTML preview, without a browser: `test:type` compares the
// pictures. The numbers are those of `crates/paint-vello/src/decoration_tests.rs`.
import assert from "node:assert/strict";
import test from "node:test";
import type { SceneNode, TextLine } from "../../renderer/types.ts";
import { decorationMarkup, settings } from "../src/preview/decoration.ts";

const node = (patch: Partial<SceneNode>) =>
  ({ bounds: { x: 10, y: 20.4, width: 100, height: 24 }, fontSize: 16, ...patch }) as SceneNode;
type Look = Partial<NonNullable<SceneNode["decoration"]>>;

/** Under a line of `width` px at the left of the box, with its baseline on 38.4. */
function drawn(look: Look, width = 110, line: Partial<TextLine> = {}) {
  const decoration = { line: "underline", offset: 4, thickness: 2, ...look };
  const own = { text: "", x: 0, y: 18, width, ...line };
  return decorationMarkup(node({ decoration, lines: [own] }), own);
}
const rects = (markup: ReturnType<typeof drawn>) =>
  markup.map(({ tag, attributes: a }) => {
    assert.equal(tag, "rect");
    return [a.x, +(+a.y).toFixed(3), a.width, a.height];
  });
/** The subpaths of the only path. */
function pieces(markup: ReturnType<typeof drawn>) {
  assert.deepEqual(markup.map(({ tag }) => tag), ["path"]);
  return String(markup[0].attributes.d).split(/(?=M)/);
}

test("features and axes are CSS, and nothing is without them", () => {
  assert.deepEqual(settings(node({})), {});
  assert.deepEqual(settings(node({ fontFeatures: { liga: 0, tnum: 1 }, fontVariations: { wdth: 87.5 } })), {
    "font-feature-settings": '"liga" 0, "tnum" 1',
    "font-variation-settings": '"wdth" 87.5',
  });
  // Any character may be in a tag, but none ends it.
  assert.equal(settings(node({ fontFeatures: { 'a"\\;': 1 } }))["font-feature-settings"], '"a\\"\\\\;" 1');
});

test("a line lies on whole pixels of the frame", () => {
  // 38.4 + 4 rounds to 42, which is 21.6 below the top of the box.
  assert.deepEqual(rects(drawn({})), [[0, 21.6, 110, 2]]);
  assert.deepEqual(rects(drawn({ style: "double" })), [[0, 21.6, 110, 2], [0, 24.6, 110, 2]]);
  assert.deepEqual(rects(drawn({}, 110, { x: 7, gaps: [[0, 7.5], [40, 52]] })), [
    [14.5, 21.6, 32.5, 2], [59, 21.6, 58, 2],
  ]);
  assert.deepEqual(drawn({ color: "#ff0000" })[0].attributes.fill, "#ff0000");
  assert.equal(drawn({})[0].attributes.fill, undefined);
});

test("dashes and dots begin and end the line", () => {
  for (const [look, count] of [
    [{ style: "dashed", thickness: 2 }, 23], [{ style: "dashed", thickness: 3 }, 25],
    [{ style: "dashed", thickness: 4 }, 19],
  ] as [Look, number][])
    assert.equal(pieces(drawn(look, 222.484)).length, count);
  const dashes = pieces(drawn({ style: "dashed" }));
  assert.equal(dashes[0], "M0 21.6h6v2H0z");
  assert.equal(dashes[1], "M10.4 21.6h6v2H10.4z");
  assert.equal(dashes.at(-1), "M104 21.6h6v2H104z");
  assert.equal(pieces(drawn({ style: "dotted" }, 222)).length, 56);
  const dots = pieces(drawn({ style: "dotted", thickness: 4 }, 222));
  assert.equal(dots.length, 28);
  assert.equal(dots[0], "M0 23.6A2 2 0 0 1 4 23.6L4 23.6A2 2 0 0 1 0 23.6z");
  // One that a gap cuts keeps the rest of its circle.
  const cut = pieces(drawn({ style: "dotted", thickness: 4 }, 222, { gaps: [[2, 100]] }));
  assert.equal(cut[0], "M0 23.6A2 2 0 0 1 2 21.6L2 25.6A2 2 0 0 1 0 23.6z");
  assert.deepEqual(rects(drawn({ style: "dashed" }, 12)), [[0, 21.6, 12, 2]]);
});

test("a wave is a band along its curve", () => {
  const [d, ...others] = pieces(drawn({ style: "wavy" }, 220));
  assert.equal(others.length, 0);
  const points = d.slice(1, -1).split("L").map((point) => point.split(" ").map(Number));
  const ys = points.map(([, y]) => y);
  // Its middle is 3.5 px below the top, and it reaches 7.5 / 2√3 + 1 px from there.
  assert.ok(Math.abs(Math.min(...ys) - (21.6 + 3.5 - 3.165)) < 0.02, String(Math.min(...ys)));
  assert.ok(Math.abs(Math.max(...ys) - (21.6 + 3.5 + 3.165)) < 0.02);
  // Down first: after a quarter of the 11 px it is below, after three quarters above.
  const near = (x: number) => points.filter(([px]) => Math.abs(px - x) < 0.6).map(([, y]) => y);
  assert.ok(Math.min(...near(2.6)) > 25.1 && Math.max(...near(8.4)) < 25.1);
  assert.equal(pieces(drawn({ style: "wavy" }, 220, { gaps: [[30, 50]] })).length, 2);
  const through = pieces(drawn({ style: "wavy", line: "line-through" }, 220))[0];
  const top = Math.min(...through.slice(1, -1).split("L").map((point) => +point.split(" ")[1]));
  assert.ok(Math.abs(top - (21.6 + 0.5 - 3.165)) < 0.02);
});

test("an endless line is solid", () => {
  for (const style of ["dotted", "dashed", "wavy"] as const)
    assert.equal(rects(drawn({ style, thickness: 0.5 }, 60000)).length, 1);
  // So are dots that nobody can tell apart in a text of many lines; others are not.
  const many = (look: Look, width = 80, lines = 2000) => {
    const line = { text: "", x: 0, y: 18, width };
    const decoration = { line: "underline", offset: 4, thickness: 1, ...look };
    return decorationMarkup(node({ decoration, lines: Array(lines).fill(line) }), line)[0].tag;
  };
  assert.deepEqual([0.01, 0.5].map((thickness) => many({ thickness, style: "dotted" })), ["rect", "path"]);
  // Nor are those of the longest text there is, but where tracking makes lines of a few letters long.
  for (const style of ["dotted", "dashed", "wavy"] as const)
    for (const thickness of [1, 4])
      assert.deepEqual(
        [many({ style, thickness }, 640, 820), many({ style, thickness }, 8000, 7200)], ["path", "rect"]);
});

test("gaps of a scene that was made elsewhere do not make a line longer", () => {
  assert.deepEqual(rects(drawn({}, 10, { gaps: [[4, 5], [1e7, 1e7]] })), [[0, 21.6, 4, 2], [5, 21.6, 5, 2]]);
});
