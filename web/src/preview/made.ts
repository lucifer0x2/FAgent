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
    // One that is not there has no stroke that would be seen.
    for (const node of scene.nodes) if (hasTaper(node)) own.set(node, []);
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
      const drawn = own.get(node);
      return (all || drawn) && { all: all ?? [], own: drawn };
    },
  };
}

/**
 * The pictures of those of `jobs` that need some. A scene whose pictures cannot be read shows plain
 * strokes, and `diagnostics` say so.
 */
export async function readPictures(
  jobs: { jobId: string; scene?: Scene }[],
  read: (path: string) => Promise<ScenePictures>,
): Promise<{ made?: MadePictures; diagnostics: string[] }> {
  const diagnostics = new Set<string>();
  const drawn = jobs.map(async ({ jobId, scene }) => {
    if (!scene || !needsPictures(scene)) return [];
    try {
      return [{ scene, pictures: await read(`/api/v1/jobs/${encodeURIComponent(jobId)}/pictures`) }];
    } catch (cause) {
      diagnostics.add(`Strokes that taper are shown even: ${(cause as Error).message}`);
      return [];
    }
  });
  const pictures = (await Promise.all(drawn)).flat();
  return {
    made: pictures.length ? madePictures(pictures) : undefined,
    diagnostics: [...diagnostics],
  };
}
