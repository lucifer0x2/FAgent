/** What texts, vectors, strokes and boxes need beyond CSS, over the resting scene and all states. Pure. */
import type { Scene } from "../../../renderer/types.ts";
import { adjustFilters } from "./adjust.ts";
import { layerCounts, type BoxLayers } from "./boxLayers.ts";
import { isPictured, textureFilters } from "./made.ts";
import { addShadows, type ShadowLayers } from "./shadowFilter.ts";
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
  /** The shadows of each vector that has any. */
  casts: Map<string, ShadowLayers>;
  /** Nodes that a picture stands for (`made.ts`). */
  pictured: Set<string>;
  /** SVG filters that their `filter` names, and those of the images that are adjusted. */
  filters: Markup[];
}

export function dressedNodes(base: Scene, states: Scene[] = []): Dressed {
  const lines = new Map<string, number>();
  const casts = new Map<string, ShadowLayers>();
  const index = new Map(base.nodes.map((node, i) => [node.id, i]));
  const scenes = [base, ...states];
  for (const { id, textStroke, vector } of scenes.flatMap((scene) => scene.nodes)) {
    if (textStroke) lines.set(id, Math.max(lines.get(id) ?? 0, textStroke.width));
    const key = index.get(id);
    if (!vector?.shadow?.length || key === undefined) continue;
    const layers = casts.get(id) ?? { filters: [], layers: 0 };
    addShadows(layers, key, vector.shadow);
    casts.set(id, layers);
  }
  return {
    texts: textLooks(base, states),
    lines,
    rings: strokeRings(base, states),
    layers: layerCounts(scenes),
    extraFills: extraFillCounts(scenes),
    casts,
    pictured: new Set(
      scenes.flatMap((scene) => scene.nodes.filter(isPictured).map((node) => node.id)),
    ),
    filters: [...textureFilters(scenes), ...adjustFilters(scenes)],
  };
}
