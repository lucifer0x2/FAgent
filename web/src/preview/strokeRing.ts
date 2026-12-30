/**
 * Strokes of a box that a CSS border does not have, with a paint or with dashes beyond one pair of
 * lengths: a ring in an SVG over the box. A paint server is placed in the box. Pure.
 */
import type { Bounds, Quad, Scene, SceneNode, SceneStroke } from "../../../renderer/types.ts";
import { clampedCorners, corners } from "../../../renderer/corners.ts";
import { strokeEdges } from "../../../renderer/stroke.ts";
import { spreadRadius } from "./boxLayers.ts";
import { EDGES, hasCornerShape, smoothingLeft } from "./cornerShape.ts";
import { isRing, sceneStrokes, type Declarations } from "./paintStyle.ts";
import { hexColor, serverUrl, strokePaint, type FillServer } from "./vectorPaint.ts";
import type { Markup } from "./vectorServer.ts";

/** One stroke of a node, as some scene has it. */
export type Ring = Pick<SceneNode, "radius" | "bounds" | "cornerSmoothing"> & {
  stroke: SceneStroke;
};

/** The layout writes numbers of 32 bits, a state those that the author wrote. */
const look = (ring: Ring) =>
  JSON.stringify(ring, (_, value) => (typeof value === "number" ? Math.fround(value) : value));
const same = (a: Ring, b: Ring) => look(a) === look(b);

function ringOf(node: SceneNode, k: number): Ring | undefined {
  const stroke = sceneStrokes(node)[k];
  const { radius, bounds, cornerSmoothing } = node;
  return stroke && isRing(stroke) ? { stroke, radius, bounds, cornerSmoothing } : undefined;
}

/** Per node and per stroke of it, every ring at rest or in a state. */
export function strokeRings(base: Scene, states: Scene[] = []): Map<string, Ring[][]> {
  const rings = new Map<string, Ring[][]>();
  const known = new Set(base.nodes.map((node) => node.id));
  for (const node of [base, ...states].flatMap((scene) => scene.nodes)) {
    if (!known.has(node.id)) continue;
    sceneStrokes(node).forEach((_, k) => {
      const ring = ringOf(node, k);
      if (!ring) return;
      const own = rings.get(node.id) ?? [];
      const list = (own[k] ??= []);
      if (!list.some((other) => same(other, ring))) list.push(ring);
      rings.set(node.id, own);
    });
  }
  return rings;
}

/** Which of `rings`, those of stroke `k`, `node` shows. */
export const ringDeclarations = (node: SceneNode, k: number, rings: Ring[]): Declarations[] => {
  const own = ringOf(node, k);
  return rings.map((ring) => ({ display: own && same(own, ring) ? "inline" : "none" }));
};

/** The size of the element for the rings of `node`, which reach out of it. One without an area shows nothing. */
export const ringsBox = ({ bounds: { width, height } }: SceneNode) => ({
  width: Math.max(1, width),
  height: Math.max(1, height),
});

/** Radii, and how much a corner is smoothed (`cornerSmoothing`), which starts `ease` beyond them. */
interface Corner {
  x: number;
  y: number;
  amount: number;
  ease: number;
}
type Point = [number, number];

/**
 * The curve of a corner, from the edge along x to the one along y, as distances from those edges:
 * the points of an arc between two cubics. It is that of `crates/vector/src/corners.rs`, which
 * explains it.
 */
function curve({ x, y, amount, ease }: Corner): Point[] {
  const angle = (Math.PI / 4) * amount;
  const [sin, cos] = [Math.sin(angle), Math.cos(angle)];
  const lead = (r: number) => {
    const [start, end] = [r + ease, r * (1 - sin / (1 + cos))];
    return [start, start + ((end - start) * 2) / 3, end];
  };
  const [[x0, x1, x2], [y0, y1, y2]] = [lead(x), lead(y)];
  const part = (4 / 3) * Math.tan((Math.PI / 2 - 2 * angle) / 4);
  const from: Point = [x * (1 - sin), y * (1 - cos)];
  const to: Point = [x * (1 - cos), y * (1 - sin)];
  return [
    [x0, 0], [x1, 0], [x2, 0], from,
    [from[0] - part * x * cos, from[1] + part * y * sin],
    [to[0] + part * x * sin, to[1] - part * y * cos],
    to, [0, y2], [0, y1], [0, y0],
  ];
}

interface Side {
  x: number;
  y: number;
  w: number;
  h: number;
}

const round = (value: number) => Math.round(value * 1e4) / 1e4;

/** A box with corners [tl, tr, br, bl], clockwise from the end of the first. */
function box({ x, y, w, h }: Side, corners: Corner[]): string {
  // Where each corner is, and which way is into the box.
  const places = [[x, y, 1, 1], [x + w, y, -1, 1], [x + w, y + h, -1, -1], [x, y + h, 1, -1]];
  const points = (i: number) => {
    const [cx, cy, ux, uy] = places[i];
    const at = ([u, v]: Point) => `${round(cx + ux * u)} ${round(cy + uy * v)}`;
    const corner = corners[i];
    const own = corner.x > 0 && corner.y > 0 ? curve(corner).map(at) : [at([0, 0])];
    // The path comes to the first and the third along y.
    return i % 2 ? own : own.reverse();
  };
  const turn = (i: number) => {
    const [first, ...rest] = points(i);
    if (!rest.length) return `L${first}`;
    if (corners[i].amount) return `L${first}C${rest.join(" ")}`;
    return `L${first}A${round(corners[i].x)} ${round(corners[i].y)} 0 0 1 ${rest.at(-1)}`;
  };
  return `M${points(0).at(-1)}${[1, 2, 3, 0].map(turn).join("")}Z`;
}

/** What each corner has of the smoothing, as the box itself: a browser that cannot smooth it shows round
 * corners. */
const amountsOf = ({ bounds, cornerSmoothing = 0 }: Omit<Ring, "stroke">, radii: Quad) =>
  smoothingLeft(bounds, radii, hasCornerShape() ? cornerSmoothing : 0);

/** The path of the box of `node`, in px of that, or `more` around it, as a shadow with that spread. */
export function outline(node: Omit<Ring, "stroke">, more = 0): string {
  const { width, height } = node.bounds;
  const radii = clampedCorners(node.bounds, node.radius);
  const amounts = amountsOf(node, radii);
  const around = radii.map((r, k): Corner => {
    const own = more ? spreadRadius(r, more) : r;
    return { x: own, y: own, amount: amounts[k], ease: amounts[k] * radii[k] };
  });
  const [w, h] = [width + 2 * more, height + 2 * more];
  return w > 0 && h > 0 ? box({ x: -more, y: -more, w, h }, around) : "";
}

/** `corners` that may be too large for a box, as `Corners::reduced` of `corners.rs` has them: one factor for
 * all radii, and what an edge then has no room for is taken off the smoothing at its ends. */
function reduced({ w, h }: Side, corners: Corner[]): Corner[] {
  const edges = EDGES.map((ends, k) => {
    const sum = (key: "x" | "y" | "ease") => corners[ends[0]][key] + corners[ends[1]][key];
    return { ends, long: k < 2 ? w : h, radii: sum(k < 2 ? "x" : "y"), ease: sum("ease") };
  });
  const f = Math.min(1, ...edges.map(({ long, radii }) => (radii > 0 ? long / radii : 1)));
  const left = corners.map(() => 1);
  for (const { ends, long, radii, ease } of edges) {
    const room = Math.max(0, long - f * radii);
    if (f * ease > room) for (const i of ends) left[i] = Math.min(left[i], room / (f * ease));
  }
  return corners.map(({ x, y, amount, ease }, i) => ({
    x: x * f, y: y * f, amount: amount * left[i], ease: ease * f * left[i],
  }));
}

/** The path of `ring`, in px of the box of its node. Dashes are cut from the solid ring, which has the curves
 * of its edges where the line along its middle or the end of a dash has not. `paint` is what it is painted
 * with, which one of `servers` is otherwise. */
export function ringMarkup(
  ring: Ring,
  servers: FillServer[],
  paint = (ring.stroke.paint
    ? serverUrl(strokePaint(ring.stroke) as FillServer["paint"], servers)
    : hexColor(ring.stroke.color[0])) ?? "none",
): Markup {
  const { stroke, radius, bounds } = ring;
  const own: Bounds = { ...bounds, x: 0, y: 0 };
  const { o, oR, i, iR } = strokeEdges(own, corners(radius), stroke.width, stroke.align);
  const radii = clampedCorners(own, radius);
  const amounts = amountsOf(ring, radii);
  // Outlines at a distance have other radii, and start as far beyond them as that of the box.
  const smooth = (all: { x: number; y: number }[]) =>
    all.map((r, k): Corner => {
      const amount = r.x > 0 && r.y > 0 ? amounts[k] : 0;
      return { ...r, amount, ease: amount * radii[k] };
    });
  const hollow = i.w > 0 && i.h > 0;
  const solid = box(o, smooth(oR)) + (hollow ? box(i, reduced(i, smooth(iR))) : "");
  if (!stroke.dash || !hollow)
    return { tag: "path", attributes: { d: solid, fill: paint, "fill-rule": "evenodd" } };
  // Dashes run along the middle, clockwise from the end of the first corner, as Vello has them.
  const w = stroke.width[0];
  const middle = { x: o.x + w / 2, y: o.y + w / 2, w: o.w - w, h: o.h - w };
  const inner = (r: { x: number; y: number }) =>
    r.x < w || r.y < w ? { x: 0, y: 0 } : { x: r.x - w / 2, y: r.y - w / 2 };
  // A corner that is about as wide as the ring stays an arc there, which bends less than a smoothed one.
  const plain = (corner: Corner) =>
    Math.min(corner.x, corner.y) < w ? { ...corner, amount: 0, ease: 0 } : corner;
  return {
    tag: "path",
    attributes: {
      d: box(middle, reduced(middle, smooth(oR.map(inner))).map(plain)),
      fill: "none",
      stroke: paint,
      "stroke-width": w,
      "stroke-dasharray": (stroke.dashes ?? stroke.dash).join(" "),
      "stroke-dashoffset": stroke.dashOffset ?? 0,
      "stroke-linecap": stroke.cap ?? "butt",
      "clip-path": `path(evenodd, "${solid}") view-box`,
    },
  };
}
