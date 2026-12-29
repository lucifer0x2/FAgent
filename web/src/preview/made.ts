/** What the server makes for the preview (`/jobs/:id/pictures`): the outlines of strokes that taper. */
import type { Scene, SceneNode } from "../../../renderer/types.ts";
import { hasTaper, type Tapers } from "./joined.ts";

/** What `/jobs/:id/pictures` answers. */
export interface ScenePictures {
  /** Of strokes that taper, by the parts of a vector: path data in its units. */
  outlines: { nodeId: string; parts: (string | null)[] }[];
}

/** The pictures of all scenes that a preview shows. */
export interface MadePictures {
  tapers(node: SceneNode): Tapers | undefined;
}

/** Whether `scene` has anything that needs a picture. */
export const needsPictures = (scene: Scene) => scene.nodes.some(hasTaper);

export function madePictures(all: { scene: Scene; pictures: ScenePictures }[]): MadePictures {
  const own = new Map<SceneNode, (string | undefined)[]>();
  const outlines = new Map<string, string[][]>();
  for (const { scene, pictures } of all) {
    const byId = new Map(scene.nodes.map((node) => [node.id, node]));
    for (const { nodeId, parts } of pictures.outlines) {
      own.set(byId.get(nodeId)!, parts.map((d) => d ?? undefined));
      const known = outlines.get(nodeId) ?? parts.map((): string[] => []);
      parts.forEach((d, k) => d && !known[k].includes(d) && known[k].push(d));
      outlines.set(nodeId, known);
    }
  }
  return {
    tapers(node) {
      const all = outlines.get(node.id);
      return all && { all, own: own.get(node) ?? [] };
    },
  };
}
