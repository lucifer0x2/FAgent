/**
 * Entries of a vector that are one shape, and strokes that taper. CSS has neither. A shape is a mask over
 * a box that has the vector's fills: white is what is in it. The outline of a tapered stroke comes from
 * the server (`made.ts`), one path for each that the stroke has in some scene. Pure.
 */
import type { SceneNode, SceneVector, VectorPart } from "../../../renderer/types.ts";
import type { Markup } from "./vectorServer.ts";

/** Per part of a vector, its outlines in all scenes, and the one it has in this scene. */
export interface Tapers {
  all: string[][];
  own: (string | undefined)[];
}

export const isJoined = (vector: SceneVector) => vector.parts.some((part) => part.op);

/** What a vector paints one over the other: a joined one has a single part, the box behind its mask. */
export const paintedParts = (vector: SceneVector): VectorPart[] =>
  isJoined(vector) ? [{ d: "" }] : vector.parts;

export const hasTaper = ({ vector }: SceneNode) =>
  !!vector &&
  [vector.stroke, ...vector.parts.map((part) => part.stroke)].some(
    (stroke) => typeof stroke === "object" && !!stroke.taper,
  );

/** The box that a shape is cut from, and the masks for that; the last one is `id`. */
export function shapeMarkup(vector: SceneVector, area: Record<string, number>, id: string) {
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
