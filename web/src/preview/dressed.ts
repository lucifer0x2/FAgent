/** What texts and strokes need beyond CSS, over the resting scene and all states. Pure. */
import type { Scene } from "../../../renderer/types.ts";
import { strokeRings, type Ring } from "./strokeRing.ts";
import { textLooks, type TextLook } from "./textLook.ts";

export interface Dressed {
  texts: Map<string, TextLook>;
  /** The widest outline of each text that has one. */
  lines: Map<string, number>;
  /** Per node and stroke. */
  rings: Map<string, Ring[][]>;
}

export function dressedNodes(base: Scene, states: Scene[] = []): Dressed {
  const lines = new Map<string, number>();
  for (const { id, textStroke } of [base, ...states].flatMap((scene) => scene.nodes))
    if (textStroke) lines.set(id, Math.max(lines.get(id) ?? 0, textStroke.width));
  return { texts: textLooks(base, states), lines, rings: strokeRings(base, states) };
}
