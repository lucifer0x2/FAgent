/**
 * Entries of a vector that are one shape, and strokes that taper. CSS has neither. A shape is a mask over
 * a box that has the vector's fills: white is what is in it. The outline of a tapered stroke comes from
 * the server (`made.ts`), one path for each that the stroke has in some scene. Pure.
 */
import type { Bounds, SceneNode, SceneVector, VectorPart } from "../../../renderer/types.ts";
import type { Markup } from "./vectorServer.ts";

/**
 * Per part of a vector, its outlines in all scenes, and the one it has in this scene. Without `own` nobody
 * made those of this scene.
 */
export interface Tapers {
  all: string[][];
  own?: (string | undefined)[];
}

export const isJoined = (vector: SceneVector) => vector.parts.some((part) => part.op);

/** What a vector paints one over the other: a joined one has a single part, the box behind its mask. */
export const paintedParts = (vector: SceneVector): VectorPart[] =>
  isJoined(vector) ? [{ d: "" }] : vector.parts;

/** Whether the width of a stroke changes. A scene has its shares as 32-bit numbers. */
export const isTapered = (stroke?: { taper?: number[] }) =>
  !!stroke?.taper?.some((share) => Math.fround(share) !== 1);

export const hasTaper = ({ vector }: SceneNode) =>
  !!vector &&
  [vector.stroke, ...vector.parts.map((part) => part.stroke)].some(
    (stroke) => typeof stroke === "object" && isTapered(stroke),
  );

type Edges = [left: number, top: number, right: number, bottom: number];
const hasArea = ([left, top, right, bottom]: Edges) => right > left && bottom > top;

/**
 * The box that the shape of `vector` is cut from, by the boxes of its paths: around what it can cover, as
 * `around_inks` in `crates/vector/src/join.rs` has it, with room for the pixels along its edge. Not
 * more, for a browser draws the masks of all of it whenever the node changes.
 */
export function shapeArea({ parts, viewBox }: SceneVector, boxOf: (d: string) => Bounds): Bounds {
  let around: Edges | undefined;
  const reach = (own: Edges, near: typeof Math.min, far: typeof Math.min): Edges | undefined =>
    around && [
      near(around[0], own[0]), near(around[1], own[1]), far(around[2], own[2]), far(around[3], own[3]),
    ];
  for (const { d, op } of parts) {
    if (op === "subtract") continue;
    const { x, y, width, height } = boxOf(d);
    const own: Edges = [x, y, x + width, y + height];
    if (op === "intersect") around = reach(own, Math.max, Math.min);
    else if (hasArea(own)) around = reach(own, Math.min, Math.max) ?? own;
    if (around && !hasArea(around)) around = undefined;
  }
  if (!around) return { x: 0, y: 0, width: 0, height: 0 };
  const [left, top, right, bottom] = around;
  const more = Math.max(viewBox[2], viewBox[3]) / 10;
  return {
    x: left - more, y: top - more, width: right - left + 2 * more, height: bottom - top + 2 * more,
  };
}

/** The masks that cut a shape out of `area` ([`shapeArea`]); the last one is `id`. */
export function shapeMarkup(vector: SceneVector, id: string, area: Bounds) {
  const masks: Markup[] = [];
  const mask = (content: Markup[]) => {
    const name = `${id}-${masks.length}`;
    const ground: Markup = { tag: "rect", attributes: { ...area, fill: "#000" } };
    masks.push({
      tag: "mask",
      attributes: { id: name, maskUnits: "userSpaceOnUse", ...area },
      children: [ground, ...content],
    });
    return `url("#${name}")`;
  };
  let content: Markup[] = [];
  vector.parts.forEach(({ d, fillRule, op = "union" }) => {
    const rule: Record<string, string> = fillRule ? { "fill-rule": fillRule } : {};
    const path = (look: Record<string, string>): Markup => ({
      tag: "path",
      attributes: { d, ...rule, ...look },
    });
    if (op === "intersect") content = [path({ fill: "#fff", mask: mask(content) })];
    else if (op === "subtract") content.push(path({ fill: "#000" }));
    // White on white leaves black.
    else if (op === "exclude")
      content.push(path({ fill: "#fff", style: "mix-blend-mode:difference" }));
    else content.push(path({ fill: "#fff" }));
  });
  return { url: mask(content), masks };
}
