/**
 * Smoothed corners (`cornerSmoothing`) in CSS: `corner-shape: superellipse(k)` with a
 * `border-radius` of its own, so that borders, shadows and clips follow by themselves. The
 * superellipse is fitted to the curve that the painters draw (`crates/vector/src/corners.rs`): it
 * touches the same point on the corner's diagonal, and the radius keeps the rest within 0.7 % of
 * the node's radius. The inner edge of a border and a shadow with spread are the browser's own: it
 * keeps the exponent, so there they are further off (`web/tests/preview-corners.mjs`). A browser
 * without the property shows plain round corners. Pure.
 */
import type { Bounds, Quad } from "../../../renderer/types.ts";

/** Less smoothing than this shows nowhere. */
const LEAST = 1e-3;
/** How far a round corner of radius 1 is from both edges on its diagonal. */
const DIAGONAL = 1 - Math.SQRT1_2;
/** The corners at the ends of each edge; the first two edges are the width. */
export const EDGES = [[0, 1], [2, 3], [0, 3], [1, 2]];

const px = (value: number) => `${Math.round(value * 1000) / 1000}px`;

/** Whether the browser can smooth the corners of a box. */
export const hasCornerShape = () =>
  globalThis.CSS?.supports?.("corner-shape", "superellipse(2)") ?? false;

/**
 * What each corner can have of `smoothing`, with `radii` that fit in `bounds`: the edge with the
 * least room decides for its two corners first.
 */
export function smoothingLeft(bounds: Bounds, radii: Quad, smoothing: number): Quad {
  const left: (number | undefined)[] = radii.map((r) => (r > 0 ? undefined : 0));
  for (;;) {
    let least = smoothing, ends: number[] = [];
    EDGES.forEach((edge, index) => {
      let room = index < 2 ? bounds.width : bounds.height, need = 0;
      for (const i of edge) {
        const share = left[i];
        if (share === undefined) need += radii[i];
        else room -= (1 + share) * radii[i];
      }
      const share = Math.max(0, room / need - 1);
      if (need > 0 && share < least) [least, ends] = [share, edge];
    });
    if (!ends.length) break;
    for (const i of ends) left[i] ??= least;
  }
  return left.map((share = smoothing) => (share >= LEAST ? share : 0)) as Quad;
}

/** By how much more than its radius a corner of radius 1 is rounded in CSS. */
const wider = (s: number) => s ** 2 / 3 + (2 * s ** 6) / 3;

/**
 * `border-radius` and `corner-shape` of an outline of a node whose own corners are `radii`, fitted
 * to `bounds`. `outline` has the radii of that outline, per corner and axis, and `fitted` those that
 * the exponent is for: the inner edge of a border has that of the outer one. `null` when there is
 * nothing to smooth, or the browser cannot.
 */
export function smoothCorners(
  bounds: Bounds,
  radii: Quad,
  smoothing: number | undefined,
  outline: [number, number][] = radii.map((r) => [r, r]),
  fitted = outline,
): Record<string, string> | null {
  if (smoothing === undefined || !hasCornerShape()) return null;
  const left = smoothingLeft(bounds, radii, smoothing);
  const css = outline.map(([h, v], i) => {
    if (h <= 0 || v <= 0) return { h: 0, v: 0, shape: "round" };
    if (!left[i]) return { h, v, shape: "round" };
    const more = wider(left[i]) * radii[i];
    const [across, down] = fitted[i];
    const depth = (DIAGONAL * (across / (across + more) + down / (down + more))) / 2;
    const k = Math.log2(-Math.LN2 / Math.log(1 - depth));
    return { h: h + more, v: v + more, shape: `superellipse(${Math.round(k * 1000) / 1000})` };
  });
  const shapes = css.map(({ shape }) => shape);
  return {
    "border-radius": `${css.map(({ h }) => px(h)).join(" ")} / ${css.map(({ v }) => px(v)).join(" ")}`,
    "corner-shape": shapes.every((shape) => shape === shapes[0]) ? shapes[0] : shapes.join(" "),
  };
}
