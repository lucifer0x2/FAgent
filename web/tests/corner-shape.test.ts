// Smoothed corners in the CSS of the HTML preview, without a browser: `preview-corners.mjs` draws
// them.
import assert from "node:assert/strict";
import test from "node:test";
import type { Quad, Scene, SceneNode, SceneStroke } from "../../renderer/types.ts";
import { smoothCorners, smoothingLeft } from "../src/preview/cornerShape.ts";
import {
  boxDeclarations,
  insetDeclarations,
  strokeDeclarations,
} from "../src/preview/paintStyle.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { outline, ringMarkup } from "../src/preview/strokeRing.ts";

/** Runs `check` as in a browser with or without `corner-shape`. */
function browser(knows: boolean, check: () => void) {
  const before = Object.getOwnPropertyDescriptor(globalThis, "CSS");
  const supports = (key: string) => knows && key === "corner-shape";
  Object.defineProperty(globalThis, "CSS", { value: { supports }, configurable: true });
  try {
    check();
  } finally {
    if (before) Object.defineProperty(globalThis, "CSS", before);
    else Reflect.deleteProperty(globalThis, "CSS");
  }
}

const node = (patch: Partial<SceneNode> = {}) =>
  ({
    id: "card",
    parentId: null,
    kind: "rectangle",
    bounds: { x: 0, y: 0, width: 200, height: 100 },
    fill: "#ffffff",
    opacity: 1,
    radius: 24,
    ...patch,
  }) as SceneNode;
const stroke = (width: number, align: SceneStroke["align"]): SceneStroke => ({
  color: ["#000", "#000", "#000", "#000"],
  width: [width, width, width, width],
  align,
});
/** No fill here is an image. */
const noImage = () => undefined;
const near = (found: number[], expected: number[], by = 1e-9) =>
  found.forEach((value, i) => assert.ok(Math.abs(value - expected[i]) <= by, `${found} ${expected}`));

// The same table as in `crates/vector/src/corners_tests.rs`.
test("the smoothing gives way where an edge is short, as in the painters", () => {
  const cases: [[number, number], Quad, number, Quad][] = [
    [[200, 100], [20, 20, 20, 20], 0.6, [0.6, 0.6, 0.6, 0.6]],
    [[200, 100], [40, 40, 40, 40], 0.6, [0.25, 0.25, 0.25, 0.25]],
    [[200, 40], [20, 20, 20, 20], 1, [0, 0, 0, 0]],
    [[48, 48], [24, 24, 24, 24], 0.6, [0, 0, 0, 0]],
    [[200, 100], [40, 40, 0, 0], 1, [1, 1, 0, 0]],
    [[200, 100], [40, 10, 10, 40], 1, [0.25, 1, 1, 0.25]],
    [[100, 80], [40, 40, 0, 40], 1, [0, 0.5, 0, 0]],
    [[100, 82.5], [50, 30, 25, 10], 1, [0.25, 0.25, 0.8, 1]],
  ];
  for (const [[width, height], radii, smoothing, expected] of cases)
    near(smoothingLeft({ x: 0, y: 0, width, height }, radii, smoothing), expected);
});

/** Half of the painters' corner of radius 1, from its edge to the diagonal (`corners.rs`). */
function curve(s: number) {
  const a = (Math.PI / 4) * s, end = 1 - Math.tan(a / 2), step = (1 + s - end) / 3;
  const x = [1 + s, end + step, end, 1 - Math.sin(a)], points: [number, number][] = [];
  for (let i = 0; i <= 200; i++) {
    const t = i / 200, u = 1 - t;
    const across = u ** 3 * x[0] + 3 * u * u * t * x[1] + 3 * u * t * t * x[2] + t ** 3 * x[3];
    points.push([across, t ** 3 * (1 - Math.cos(a))]);
  }
  for (let i = 1; i <= 100; i++) {
    const at = a + ((Math.PI / 4 - a) * i) / 100;
    points.push([1 - Math.sin(at), 1 - Math.cos(at)]);
  }
  return points;
}

/** The same of `superellipse(k)` with radius `r`: |x|^n + |y|^n = 1 with n = 2^k. */
function superellipse(r: number, k: number) {
  const n = 2 ** k, points: [number, number][] = [];
  for (let i = 0; i <= 300; i++) {
    const at = (Math.PI / 4) * (i / 300) ** 1.5, [c, s] = [Math.cos(at), Math.sin(at)];
    const size = (c ** n + s ** n) ** (-1 / n);
    points.push([r * (1 - size * s), r * (1 - size * c)]);
  }
  return points;
}

test("the superellipse stays within 0.15 px of the painters' corner at a radius of 24", () => {
  const away = ([x, y]: [number, number], line: [number, number][]) => {
    let least = Infinity;
    for (let i = 1; i < line.length; i++) {
      const [[ax, ay], [bx, by]] = [line[i - 1], line[i]], [dx, dy] = [bx - ax, by - ay];
      const t = Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
      least = Math.min(least, Math.hypot(x - ax - t * dx, y - ay - t * dy));
    }
    return least;
  };
  const edge = (half: [number, number][]): [number, number][] => [[3, 0], ...half, ...half.map(([x, y]) => [y, x] as [number, number]).reverse()];
  browser(true, () => {
    for (const s of [0, 0.2, 0.4, 0.6, 0.8, 1]) {
      const css = smoothCorners({ x: 0, y: 0, width: 200, height: 200 }, [24, 24, 24, 24], s)!;
      const r = parseFloat(css["border-radius"]) / 24;
      const k = Number(css["corner-shape"].match(/superellipse\((.*)\)/)?.[1] ?? 1);
      const [drawn, exact] = [superellipse(r, k), curve(s)];
      const off = Math.max(
        ...exact.map((p) => away(p, edge(drawn))),
        ...drawn.map((p) => away(p, edge(exact))),
      );
      assert.ok(24 * off < 0.15, `${s}: ${24 * off} px`);
    }
  });
});

test("boxes, strokes and inset shadows have radii and shapes of one outline", () => {
  browser(true, () => {
    const smooth = node({ cornerSmoothing: 0.6, stroke: stroke(4, "outside") });
    const box = boxDeclarations(smooth, noImage);
    assert.equal(box["border-radius"], "27.626px 27.626px 27.626px 27.626px / 27.626px 27.626px 27.626px 27.626px");
    assert.equal(box["corner-shape"], "superellipse(1.239)");
    // The outer edge is 4 px further out: 4 px more, and flatter for it.
    const { bounds, radius } = smooth;
    const ring = strokeDeclarations(smooth.stroke, radius, bounds, 0.6);
    assert.match(ring["border-radius"], /^31\.626px /);
    assert.equal(ring["corner-shape"], "superellipse(1.207)");
    // Inside of an inside stroke the corner is 4 px smaller, with the shape that the browser gives
    // the inner edge of that border.
    const inner = insetDeclarations(node({ cornerSmoothing: 0.6, stroke: stroke(4, "inside") }));
    assert.match(inner["border-radius"], /^23\.626px /);
    assert.equal(inner["corner-shape"], "superellipse(1.239)");
    assert.equal(insetDeclarations(node({ cornerSmoothing: 0.6 }))["corner-shape"], "superellipse(1.239)");
    // As wide as the radius: nothing is left to round.
    const wide = node({ cornerSmoothing: 0.6, stroke: stroke(24, "inside") });
    assert.match(insetDeclarations(wide)["border-radius"], /^0px 0px 0px 0px \//);
    // Each corner for itself; a square one and a pill are as they were.
    const mixed = boxDeclarations(node({ cornerSmoothing: 1, radius: [40, 10, 0, 40] }), noImage);
    assert.equal(mixed["corner-shape"].split(" ").length, 4);
    assert.match(mixed["corner-shape"], /^superellipse\(\S+\) superellipse\(2\.13\) round superellipse\(\S+\)$/);
    const pill = boxDeclarations(node({ cornerSmoothing: 1, radius: 50 }), noImage);
    assert.equal(pill["corner-shape"], "round");
    assert.match(pill["border-radius"], /^50px 50px 50px 50px \//);
  });
});

test("without the property, or in a browser without it, corners are plain round ones", () => {
  const look = { stroke: stroke(4, "outside") };
  const all = (n: SceneNode) => [
    boxDeclarations(n, noImage),
    insetDeclarations(n),
    strokeDeclarations(n.stroke, n.radius, n.bounds, n.cornerSmoothing),
  ];
  let plain: object[] = [];
  browser(false, () => {
    plain = all(node(look));
    assert.deepEqual(all(node({ ...look, cornerSmoothing: 0.6 })), plain);
  });
  browser(true, () => assert.deepEqual(all(node(look)), plain));
  assert.ok(!JSON.stringify(plain).includes("corner-shape"));
  assert.match(JSON.stringify(plain), /"border-radius":"24px 24px 24px 24px"/);
});

const dashed = (width: number): SceneStroke => ({ ...stroke(width, "inside"), dash: [12, 6], cap: "round" });
/** The line that the dashes of a box run along, and the path that they are cut from. */
const line = (radius: SceneNode["radius"], cornerSmoothing: number, width = 6) => {
  const { attributes } = ringMarkup({ ...node({ radius, cornerSmoothing }), stroke: dashed(width) }, []);
  return [attributes.d, attributes["clip-path"]] as string[];
};

test("dashes run along a plain arc where the corner of that is not as wide as the stroke", () => {
  browser(true, () => {
    // The radius of the line is 3 less.
    for (const radius of [6, 8, 8.9]) {
      const [smooth, plain] = [line(radius, 0.6), line(radius, 0)];
      assert.equal(smooth[0], plain[0]);
      assert.notEqual(smooth[1], plain[1], "the edges are smoothed");
    }
    assert.match(line(8, 0.6)[0], /A5 5 0 0 1 /);
    assert.doesNotMatch(line(9.1, 0.6)[0], /A/);
    // Each corner for itself: smoothed, an arc, smoothed and square.
    const each = line([30, 8, 30, 4], 0.6)[0].match(/[AC][^L]*/g)!;
    assert.deepEqual(each.map((corner) => corner[0]), ["A", "C", "C"]);
  });
});

test("a corner has no more of the line of the dashes than there is", () => {
  browser(true, () => {
    // Its neighbors are square there, and the line is 94 long where the box is 100.
    assert.match(line([99, 0, 0, 0], 0)[0], /^M97 3L.*L3 97A94 94 0 0 1 97 3Z$/);
    assert.match(line([80, 2, 2, 2], 1)[0], /^M97 3L.*L3 97C.* 97 3Z$/);
    // So it is with the inner edge of the ring, 88 long.
    assert.match(line([99, 0, 0, 0], 0)[1], /M94 6L.*L6 94A88 88 0 0 1 94 6Z/);
  });
});

test("without the property dashes run along round corners, as the box is", () => {
  browser(false, () => assert.deepEqual(line(40, 1, 2), line(40, 0, 2)));
  browser(true, () => assert.notDeepEqual(line(40, 1, 2), line(40, 0, 2)));
  // So are the boxes of a mask, which are paths.
  const [smooth, round] = [1, 0].map((cornerSmoothing) => node({ radius: 40, cornerSmoothing }));
  browser(false, () => assert.equal(outline(smooth), outline(round)));
  browser(true, () => assert.notEqual(outline(smooth), outline(round)));
});

test("a state changes the smoothing, and takes it back", () => {
  const scene = (patch: Partial<SceneNode>) =>
    ({ nodes: [node({ stroke: stroke(2, "outside"), ...patch })] }) as unknown as Scene;
  browser(true, () => {
    const rules = (from: Partial<SceneNode>, to: Partial<SceneNode>) =>
      stateStyles(scene(from), { hover: scene(to) }, noImage).css.split("\n");
    const [box, inset, ring, ...none] = rules({}, { cornerSmoothing: 0.6 });
    assert.match(box, /:hover>\.oc-box\{.*border-radius:27\.626px /);
    assert.match(box, /corner-shape:superellipse\(1\.239\) !important/);
    assert.match(ring, />\.oc-stroke-0\{.*corner-shape:superellipse\(1\.222\) !important/);
    assert.deepEqual(none, []);
    const [back, , round] = rules({ cornerSmoothing: 0.6 }, {});
    assert.match(back, /border-radius:24px /);
    assert.match(back, /corner-shape:round !important/);
    assert.match(round, /corner-shape:round !important/);
    assert.deepEqual(rules({ cornerSmoothing: 0.6 }, { cornerSmoothing: 0.6 }), [""]);
    // Pressed without it, though hover brought it, once something else of the box is another.
    const all = { hover: scene({ cornerSmoothing: 0.6 }), pressed: scene({ radius: 8 }) };
    const pressed = stateStyles(scene({}), all, noImage).css.split("\n").filter((rule) => rule.includes(":active>.oc-box{"));
    assert.match(pressed.join(), /corner-shape:round !important/);
  });
});

test("corners of a state are its own, whatever another one makes of them", () => {
  const scene = (patch: Partial<SceneNode>) => ({ nodes: [node(patch)] }) as unknown as Scene;
  browser(true, () => {
    const down = (rest: Partial<SceneNode>, hover: Partial<SceneNode>, pressed: Partial<SceneNode>) => {
      const { css } = stateStyles(scene(rest), { hover: scene(hover), pressed: scene(pressed) }, () => undefined);
      return css.split("\n").find((rule) => /:active>\.oc-box\{/.test(rule));
    };
    const [rest, hover] = [{ radius: 10 }, { radius: 10, cornerSmoothing: 1 }];
    assert.match(down(rest, hover, { radius: 40 })!, /border-radius:40px .*corner-shape:round !important/);
    // Smoothed at rest, and as round as that in the state: the shape comes with the radius.
    const smooth = { radius: 24, cornerSmoothing: 0.6 };
    const own = down(smooth, { radius: 24 }, { ...smooth, radius: 25 })!;
    assert.match(own, /border-radius:.*corner-shape:superellipse/);
    // One that says nothing of corners leaves them.
    assert.equal(down(rest, hover, { ...rest, opacity: 0.5 }), undefined);
  });
});
