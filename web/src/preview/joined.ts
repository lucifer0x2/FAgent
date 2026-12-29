/**
 * Entries of a vector that are one shape, and strokes that taper. CSS has neither. A shape is a mask over
 * a box that has the vector's fill: white is what is in it. The outline of a tapered stroke comes from
 * the server (`made.ts`), one path for each that the stroke has in some scene. Pure.
 */
import type { SceneNode, SceneVector, VectorPart } from "../../../renderer/types.ts";
import type { Markup } from "./vectorPaint.ts";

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

/** The box that a shape is cut from: no coordinate of path data is further out. */
export const SHAPE_AREA = { x: -100_000, y: -100_000, width: 200_000, height: 200_000 };

/** The masks that cut a shape out of [`SHAPE_AREA`]; the last one is `id`. */
export function shapeMarkup(vector: SceneVector, id: string, area = SHAPE_AREA) {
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
