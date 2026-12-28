/** What people see when Canvas2D shows a scene with vectors, which it leaves out. */
import type { Scene } from "../../../renderer/types.ts";

/** Starts the notice; the server's own note about a PNG has no colon here. */
export const VECTOR_NOT_DRAWN = "VECTOR_NOT_DRAWN:";

// Scenes are immutable and a board reports on every publish, so each is counted once.
const counts = new WeakMap<Scene, number>();

function vectorCount(scene: Scene) {
  let count = counts.get(scene);
  if (count === undefined) {
    // What nobody would see is not missed: hidden, or faded out like its parent. The server counts
    // the same for its PNG. Parents come before their children.
    const shown = new Set<string>();
    count = 0;
    for (const { id, parentId, kind, hidden, opacity } of scene.nodes) {
      if (hidden || opacity === 0 || (parentId && !shown.has(parentId)))
        continue;
      shown.add(id);
      if (kind === "vector") count++;
    }
    counts.set(scene, count);
  }
  return count;
}

/** One notice for all shown scenes together, or none. */
export function undrawnVectors(scenes: (Scene | undefined)[]): string[] {
  const count = scenes.reduce(
    (sum, scene) => sum + (scene ? vectorCount(scene) : 0),
    0,
  );
  if (!count) return [];
  const missing =
    count === 1
      ? "1 icon or shape is"
      : `${count} icons and shapes are`;
  return [`${VECTOR_NOT_DRAWN} ${missing} not drawn by the Canvas2D fallback`];
}
