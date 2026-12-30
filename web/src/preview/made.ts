/**
 * Paints and effects that are pictures to the renderer. Noise, patterns and meshes come from the
 * server as data URIs (`/jobs/:id/pictures`), and so do nodes with a halftone or a dither, whose
 * effect works on whole pixels, and the outlines of strokes that taper. A texture is an SVG filter with the
 * noise that the renderer uses, and so is a blur that grows, with a few even ones.
 */
import type { Effect, MadePaint, Scene, SceneFill, SceneNode } from "../../../renderer/types.ts";
import { blursOf, isGrowing } from "./backdrop.ts";
import { hasTaper, type Tapers } from "./joined.ts";
import type { Declarations } from "./paintStyle.ts";
import type { Markup } from "./vectorServer.ts";

/** x, y, width and height, px. */
type Area = [number, number, number, number];
interface Picture {
  uri: string;
  /** Of a tile from the corner of the box; of a mesh 1 × 1; of a node in the scene. */
  area: Area;
}

/** What `/jobs/:id/pictures` answers. */
export interface ScenePictures {
  paints: (Picture & { paint: MadePaint })[];
  nodes: (Picture & { nodeId: string })[];
  /** Of strokes that taper, by the parts of a vector: path data in its units. */
  outlines: { nodeId: string; parts: (string | null)[] }[];
}

/** The pictures of all scenes that a preview shows. */
export interface MadePictures {
  paint(paint: MadePaint): Picture | undefined;
  node(node: SceneNode): Picture | undefined;
  tapers(node: SceneNode): Tapers | undefined;
}

export const isMade = (paint: unknown): paint is MadePaint =>
  ["noise", "pattern", "mesh"].includes((paint as MadePaint | undefined)?.type ?? "");

/** How it is put on others, and over what (`overStroke`), is not up to its picture. */
const key = (paint: MadePaint) => JSON.stringify({ ...paint, blendMode: undefined, sides: undefined });

const onPixels = ({ type }: Effect) => type === "halftone" || type === "dither";
export const isPictured = (node: SceneNode) => !!node.effects?.some(onPixels);

/** Everything that `node` is painted with. */
export const paintsOf = (node: SceneNode): (SceneFill | undefined)[] => [
  node.fill,
  ...(node.extraFills ?? []),
  node.vector?.fill,
  node.vector?.stroke?.color,
  ...(node.vector?.extraFills ?? []),
  node.textStroke?.paint,
  ...[node.stroke, ...(node.extraStrokes ?? [])].map((stroke) => stroke?.paint),
];

/** Whether `scene` has anything that is a picture. */
const isDrawn = (scene: Scene) =>
  scene.nodes.some((node) => isPictured(node) || paintsOf(node).some(isMade));

/** Whether `scene` has anything that needs a picture, or the outline of a stroke. */
export const needsPictures = (scene: Scene) => isDrawn(scene) || scene.nodes.some(hasTaper);

/** Two scenes write a pattern alike whose node looks other in them: `tile` says which picture is meant,
 * also to whatever else compares paints. */
type Tiled = MadePaint & { tile?: number };

/** The scenes are those of this preview alone: their patterns get the number of their picture. */
export function madePictures(all: { scene: Scene; pictures: ScenePictures }[]): MadePictures {
  const paints = new Map<string, Picture>();
  const nodes = new Map<SceneNode, Picture>();
  const tiles = new Map<string, number>();
  const drawn = new Map<SceneNode, (string | undefined)[]>();
  const outlines = new Map<string, string[][]>();
  for (const { scene, pictures } of all) {
    const own = new Map(pictures.paints.map((one) => [key(one.paint), one]));
    for (const paint of scene.nodes.flatMap(paintsOf).filter(isMade) as Tiled[]) {
      const one = paint.type === "pattern" && own.get(key({ ...paint, tile: undefined } as Tiled));
      if (!one) continue;
      if (!tiles.has(one.uri)) tiles.set(one.uri, tiles.size);
      paint.tile = tiles.get(one.uri);
      paints.set(key(paint), one);
    }
    for (const [name, one] of own) paints.set(name, one);
    const byId = new Map(scene.nodes.map((node) => [node.id, node]));
    for (const one of pictures.nodes) nodes.set(byId.get(one.nodeId)!, one);
    // One that is not there has no stroke that would be seen.
    for (const node of scene.nodes) if (hasTaper(node)) drawn.set(node, []);
    for (const { nodeId, parts } of pictures.outlines) {
      drawn.set(byId.get(nodeId)!, parts.map((d) => d ?? undefined));
      const known = outlines.get(nodeId) ?? parts.map((): string[] => []);
      parts.forEach((d, k) => d && !known[k].includes(d) && known[k].push(d));
      outlines.set(nodeId, known);
    }
  }
  return {
    paint: (paint) => paints.get(key(paint)),
    node: (node) => nodes.get(node),
    tapers(node) {
      const all = outlines.get(node.id);
      const own = drawn.get(node);
      return (all || own) && { all: all ?? [], own };
    },
  };
}

/** A job of the server with its scene. */
interface SceneJob {
  jobId: string;
  scene?: Scene;
}

/** What is wrong with `scene` without its pictures. */
const withoutPictures = (scene: Scene) => [
  ...(isDrawn(scene) ? ["Noise, patterns, meshes, halftones and dithers are not shown"] : []),
  ...(scene.nodes.some(hasTaper) ? ["Strokes that taper are shown even"] : []),
];

/**
 * The pictures of those of `jobs` that need some. The server keeps a few jobs: for one that it has let go
 * of since, `again` asks for the same scene once more. A scene whose pictures cannot be read is shown
 * without them, and `diagnostics` say so.
 */
export async function readPictures(
  jobs: SceneJob[],
  read: (path: string) => Promise<ScenePictures>,
  again: (index: number) => Promise<SceneJob>,
): Promise<{ made?: MadePictures; diagnostics: string[] }> {
  const diagnostics = new Set<string>();
  const ask = ({ jobId }: SceneJob) => read(`/api/v1/jobs/${encodeURIComponent(jobId)}/pictures`);
  const drawn = jobs.map(async (job, index) => {
    const { scene } = job;
    if (!scene || !needsPictures(scene)) return [];
    try {
      const pictures = await ask(job).catch(async (cause) => {
        if (cause.code !== "JOB_NOT_FOUND") throw cause;
        return ask(await again(index));
      });
      return [{ scene, pictures }];
    } catch (cause) {
      for (const what of withoutPictures(scene))
        diagnostics.add(`${what}: ${(cause as Error).message}`);
      return [];
    }
  });
  const pictures = (await Promise.all(drawn)).flat();
  return {
    made: pictures.length ? madePictures(pictures) : undefined,
    diagnostics: [...diagnostics],
  };
}

const px = (value: number) => `${Math.round(value * 1000) / 1000}px`;
const NONE = { display: "none" };

/** The element that shows node `node` in place of all others in it. */
export function pictureDeclarations(node: SceneNode, made?: MadePictures): Declarations {
  const found = isPictured(node) ? made?.node(node) : undefined;
  if (!found) return NONE;
  const [x, y, width, height] = found.area;
  return {
    display: "block",
    left: px(x - node.bounds.x),
    top: px(y - node.bounds.y),
    width: px(width),
    height: px(height),
    "background-image": `url("${found.uri}")`,
  };
}

/** Bumps are half a wave of the noise (`texture.rs`). */
const OCTAVES = 3;
/** Px around a node that what is in it may reach. */
const AROUND = 2000;

type Texture = Extract<Effect, { type: "texture" }>;
type Growing = Extract<Effect, { angle: number }>;
const needsFilter = (effect: Effect): effect is Texture | Growing =>
  effect.type === "texture" || (effect.type === "blur" && isGrowing(effect));
const filterId = (effect: Texture | Growing, { bounds }: SceneNode) => {
  const own = effect.type === "texture" ? [effect.size, effect.radius] : [...effect.radius, effect.angle];
  const name = [...own, bounds.width, bounds.height].join("-").replaceAll(".", "_");
  return `oc-${effect.type === "texture" ? "texture" : "growing"}-${name}`;
};

/** The CSS `filter` of the effects of `node` on itself, in the order of the list. */
export function layerFilter(node: SceneNode, made?: MadePictures) {
  // Its picture has them all.
  if (isPictured(node) && made?.node(node)) return "none";
  const steps = (node.effects ?? []).flatMap((effect) => {
    if (needsFilter(effect)) return [`url("#${filterId(effect, node)}")`];
    return effect.type === "blur" && effect.radius ? [`blur(${px(effect.radius as number)})`] : [];
  });
  return steps.join(" ") || "none";
}

const noise = (effect: Texture): Markup[] => [
  {
    tag: "feTurbulence",
    attributes: {
      type: "fractalNoise",
      baseFrequency: 0.5 / effect.size,
      numOctaves: OCTAVES,
      result: "noise",
    },
  },
  {
    tag: "feDisplacementMap",
    attributes: {
      in: "SourceGraphic",
      in2: "noise",
      scale: 2 * effect.radius,
      xChannelSelector: "R",
      yChannelSelector: "G",
    },
  },
];

/** The sum of a few even blurs, each through a gradient: all there is where its radius is the one there,
 * nothing where that of the next one is. */
function mixed(effect: Growing, { bounds: { width, height } }: SceneNode): Markup[] {
  const blurs = blursOf(effect);
  const turn = (effect.angle * Math.PI) / 180;
  const [dx, dy] = [Math.sin(turn), -Math.cos(turn)];
  const half = (Math.abs(width * dx) + Math.abs(height * dy)) / 2;
  const end = (way: number) =>
    [width / 2 + way * dx * half, height / 2 + way * dy * half].map((v) => Math.round(v * 1000) / 1000 + 0);
  const [[x1, y1], [x2, y2]] = [end(-1), end(1)];
  const view = [-AROUND, -AROUND, width + 2 * AROUND, height + 2 * AROUND];
  const place = { x: view[0], y: view[1], width: view[2], height: view[3] };
  const share = (k: number) => {
    const stops = blurs.map(({ at }, i) => `<stop offset="${at}" stop-opacity="${i === k ? 1 : 0}"/>`);
    if (effect.radius[0] > effect.radius[1]) stops.reverse();
    return `data:image/svg+xml,${encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${view[2]}" height="${view[3]}" viewBox="${view.join(" ")}">` +
      `<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}">` +
      `${stops.join("")}</linearGradient>` +
      `<rect x="${view[0]}" y="${view[1]}" width="100%" height="100%" fill="url(#g)"/></svg>`,
    )}`;
  };
  return blurs.flatMap(({ radius }, k): Markup[] => {
    const part = { in: `blur${k}`, in2: `share${k}`, operator: "in", result: k ? `part${k}` : "sum0" };
    const steps: Markup[] = [
      { tag: "feGaussianBlur", attributes: { in: "SourceGraphic", stdDeviation: radius, result: `blur${k}` } },
      { tag: "feImage", attributes: { href: share(k), ...place, preserveAspectRatio: "none", result: `share${k}` } },
      { tag: "feComposite", attributes: part },
    ];
    const sum = { in: `part${k}`, in2: `sum${k - 1}`, operator: "arithmetic", k1: 0, k2: 1, k3: 1, k4: 0 };
    if (k) steps.push({ tag: "feComposite", attributes: { ...sum, result: `sum${k}` } });
    return steps;
  });
}

/** The filters that `layerFilter` names, for all `scenes`. */
export function textureFilters(scenes: Scene[]): Markup[] {
  const filters = new Map<string, Markup>();
  for (const node of scenes.flatMap((scene) => scene.nodes))
    for (const effect of node.effects ?? []) {
      if (!needsFilter(effect)) continue;
      const { width, height } = node.bounds;
      const id = filterId(effect, node);
      filters.set(id, {
        tag: "filter",
        attributes: {
          id,
          filterUnits: "userSpaceOnUse",
          x: -AROUND,
          y: -AROUND,
          width: width + 2 * AROUND,
          height: height + 2 * AROUND,
          "color-interpolation-filters": "sRGB",
        },
        children: effect.type === "texture" ? noise(effect) : mixed(effect, node),
      });
    }
  return [...filters.values()];
}
