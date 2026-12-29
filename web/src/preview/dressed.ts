/** What texts, strokes and boxes need beyond CSS, over the resting scene and all states. Pure. */
import type { Scene } from "../../../renderer/types.ts";
import { layerCounts, type BoxLayers } from "./boxLayers.ts";
import { isPictured, textureFilters } from "./made.ts";
import { strokeRings, type Ring } from "./strokeRing.ts";
import { textLooks, type TextLook } from "./textLook.ts";
import { extraFillCounts } from "./vectorPaint.ts";
import type { Markup } from "./vectorServer.ts";

export interface Dressed {
  texts: Map<string, TextLook>;
  /** The widest outline of each text that has one. */
  lines: Map<string, number>;
  /** Per node and stroke. */
  rings: Map<string, Ring[][]>;
  /** How many elements the fills and shadows of a box need beside it. */
  layers: Map<string, BoxLayers<null>>;
  /** The most fills over the first that a vector has. */
  extraFills: Map<string, number>;
  /** Nodes that a picture stands for (`made.ts`). */
  pictured: Set<string>;
  /** SVG filters that their `filter` names. */
  filters: Markup[];
}

export function dressedNodes(base: Scene, states: Scene[] = []): Dressed {
  const lines = new Map<string, number>();
  for (const { id, textStroke } of [base, ...states].flatMap((scene) => scene.nodes))
    if (textStroke) lines.set(id, Math.max(lines.get(id) ?? 0, textStroke.width));
  const scenes = [base, ...states];
  return {
    texts: textLooks(base, states),
    lines,
    rings: strokeRings(base, states),
    layers: layerCounts(scenes),
    extraFills: extraFillCounts(scenes),
    pictured: new Set(
      scenes.flatMap((scene) => scene.nodes.filter(isPictured).map((node) => node.id)),
    ),
    filters: textureFilters(scenes),
  };
}
