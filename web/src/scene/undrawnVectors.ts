/**
 * What people see when Canvas2D shows a scene with vectors, or with boxes that have corners or dashes it
 * does not know: it leaves that out.
 */
import { clampedCorners } from "../../../renderer/corners.ts";
import type { Scene, SceneNode } from "../../../renderer/types.ts";
import { smoothingLeft } from "../preview/cornerShape.ts";

/** Starts the notice; the server's own note about a PNG has no colon here. */
export const VECTOR_NOT_DRAWN = "VECTOR_NOT_DRAWN:";

/** A pill or a disc has no room for any. */
const hasSmoothCorners = ({ bounds, radius, cornerSmoothing }: SceneNode) =>
  !!cornerSmoothing &&
  smoothingLeft(bounds, clampedCorners(bounds, radius), cornerSmoothing).some((share) => share > 0);

/** What a node has that Canvas2D does not draw, by property: the rows of
 * `crates/scene-input/src/scene_diagnostics/undrawn.rs`. */
const PROPERTIES: [string, (node: SceneNode) => unknown][] = [
  ["cornerSmoothing", hasSmoothCorners],
  ["stroke", ({ stroke }) => stroke?.dashes || stroke?.dashOffset || stroke?.cap],
];

type Counts = { vectors: number; properties: number[] };

// Scenes are immutable and a board reports on every publish, so each is counted once.
const counts = new WeakMap<Scene, Counts>();

function count(scene: Scene): Counts {
  let found = counts.get(scene);
  if (!found) {
    // What nobody would see is not missed: hidden, or faded out like its parent. The server counts
    // the same for its PNG. Parents come before their children.
    const shown = new Set<string>();
    found = { vectors: 0, properties: PROPERTIES.map(() => 0) };
    for (const node of scene.nodes) {
      const { id, parentId, kind, hidden, opacity } = node;
      if (hidden || opacity === 0 || (parentId && !shown.has(parentId)))
        continue;
      shown.add(id);
      if (kind === "vector") found.vectors++;
      for (const [i, [, has]] of PROPERTIES.entries())
        if (has(node)) found.properties[i]++;
    }
    counts.set(scene, found);
  }
  return found;
}

const total = (scenes: (Scene | undefined)[], of: (counts: Counts) => number) =>
  scenes.reduce((sum, scene) => sum + (scene ? of(count(scene)) : 0), 0);

/** One notice for all shown scenes together, or none. */
export function undrawnVectors(scenes: (Scene | undefined)[]): string[] {
  const count = total(scenes, (counts) => counts.vectors);
  if (!count) return [];
  const missing =
    count === 1
      ? "1 icon or shape is"
      : `${count} icons and shapes are`;
  return [`${VECTOR_NOT_DRAWN} ${missing} not drawn by the Canvas2D fallback`];
}

/** Likewise for what boxes lack, with the number of them for each property. */
export function undrawnProperties(scenes: (Scene | undefined)[]): string[] {
  const missing = PROPERTIES.flatMap(([property], i) => {
    const count = total(scenes, (counts) => counts.properties[i]);
    return count ? [`${property} (${count})`] : [];
  });
  if (!missing.length) return [];
  return [`CANVAS_NOT_DRAWN: boxes are without ${missing.join(", ")} in the Canvas2D fallback`];
}
