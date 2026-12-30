/**
 * Where a node is seen: turned and mirrored about the middle of its box (`rotate`, `flip`), and painted several
 * times (`repeat`). In CSS and SVG alike everything in it keeps the numbers of layout. Pure.
 */
import type { Bounds, SceneNode } from "../../../renderer/types.ts";
import type { Declarations } from "./paintStyle.ts";

/** The factors of a `scale` that mirrors. */
export const flipScale = (flip: SceneNode["flip"]): [number, number] => [
  flip === "x" || flip === "xy" ? -1 : 1,
  flip === "y" || flip === "xy" ? -1 : 1,
];

export const isTurned = (node: SceneNode) => !!(node.rotate || node.flip);

const round = (value: number) => Math.round(value * 1000) / 1000;

/** CSS mirrors first and then turns, both about the middle. What a node repeats is a group, as what a turned
 * one has in it is by itself. */
export const turnDeclarations = (node: SceneNode): Declarations => ({
  ...(node.rotate && { rotate: `${node.rotate}deg` }),
  ...(node.flip && { scale: flipScale(node.flip).join(" ") }),
  ...(node.repeat && { isolation: "isolate" }),
});

/** The same as an SVG `transform`, in px from the corner of the box; "" for an upright node. */
export function turnTransform(node: SceneNode): string {
  const [x, y] = [node.bounds.width / 2, node.bounds.height / 2].map(round);
  const rotate = node.rotate ? `rotate(${node.rotate} ${x} ${y})` : "";
  if (!node.flip) return rotate;
  const flip = `translate(${x} ${y}) scale(${flipScale(node.flip).join(" ")}) translate(${-x} ${-y})`;
  return rotate ? `${rotate} ${flip}` : flip;
}

interface Place {
  move: [number, number];
  /** Degrees, about `center` in parts of the box. */
  turn: number;
  center: [number, number];
}

/** Every place that a node is painted at, without its own. */
function copies({ repeat }: SceneNode): Place[] {
  if (!repeat) return [];
  const steps = Array.from({ length: repeat.count - 1 }, (_, k) => k + 1);
  if (repeat.type === "linear") {
    const [x, y] = repeat.offset;
    return steps.map((k) => ({ move: [x * k, y * k], turn: 0, center: [0.5, 0.5] }));
  }
  const step = repeat.angle ?? 360 / repeat.count;
  return steps.map((k) => ({ move: [0, 0], turn: step * k, center: repeat.center ?? [0.5, 0.5] }));
}

/** What the element of each copy has, which is as large as the node and in its place. One that is only moved has no
 * `translate`: that would make it a group of its own, and what blends in it would not meet the copies before it. A
 * browser gives us no choice where it is turned. */
export const copyDeclarations = (node: SceneNode): Declarations[] =>
  copies(node).map(({ move, turn, center }): Declarations =>
    turn
      ? { "transform-origin": center.map((c) => `${round(c * 100)}%`).join(" "), rotate: `${round(turn)}deg` }
      : { inset: `${round(move[1])}px ${round(-move[0])}px ${round(-move[1])}px ${round(move[0])}px` });

/** The same as SVG `transform`s, in px from the corner of the box. */
export const copyTransforms = (node: SceneNode): string[] =>
  copies(node).map(({ move, turn, center }) => {
    const { width, height } = node.bounds;
    return turn
      ? `rotate(${round(turn)} ${round(center[0] * width)} ${round(center[1] * height)})`
      : `translate(${move.map(round).join(" ")})`;
  });

/** `x' = a x + c y + e`, `y' = b x + d y + f`. */
export type Way = [number, number, number, number, number, number];
export const STAY: Way = [1, 0, 0, 1, 0, 0];

/** First `inner`, then `outer`. */
const then = (inner: Way, outer: Way): Way => {
  const [a, b, c, d, e, f] = inner;
  const [A, B, C, D, E, F] = outer;
  return [A * a + C * b, B * a + D * b, A * c + C * d, B * c + D * d, A * e + C * f + E, B * e + D * f + F];
};

function about([x, y]: [number, number], degrees: number, [across, down]: [number, number] = [1, 1]): Way {
  const [cos, sin] = [Math.cos((degrees * Math.PI) / 180), Math.sin((degrees * Math.PI) / 180)];
  const [a, b, c, d] = [cos * across, sin * across, -sin * down, cos * down];
  return [a, b, c, d, x - a * x - c * y, y - b * x - d * y];
}

/** From where layout has `node`, and all that is in it, to every place where it is seen, when `around` is the way
 * of what is around it. */
export function waysOf(node: SceneNode, around: Way = STAY): Way[] {
  const { x, y, width, height } = node.bounds;
  const at = ([a, b]: [number, number]): [number, number] => [x + a * width, y + b * height];
  const own = isTurned(node) ? then(about(at([0.5, 0.5]), node.rotate ?? 0, flipScale(node.flip)), around) : around;
  const others = copies(node).map(({ move, turn, center }): Way =>
    turn ? about(at(center), turn) : [1, 0, 0, 1, ...move]);
  return [own, ...others.map((place) => then(place, own))];
}

/** The box around `area` once `way` brought it there. */
export function seenBox({ x, y, width, height }: Bounds, [a, b, c, d, e, f]: Way) {
  const corners = [[x, y], [x + width, y], [x + width, y + height], [x, y + height]];
  const [xs, ys] = [corners.map(([x, y]) => a * x + c * y + e), corners.map(([x, y]) => b * x + d * y + f)];
  return { left: Math.min(...xs), top: Math.min(...ys), right: Math.max(...xs), bottom: Math.max(...ys) };
}
