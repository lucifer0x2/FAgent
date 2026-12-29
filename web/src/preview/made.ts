/**
 * Paints and effects that are pictures to the renderer. Noise, patterns and meshes come from the
 * server as data URIs (`/jobs/:id/pictures`), and so do nodes with a halftone or a dither, whose
 * effect works on whole pixels, and the outlines of strokes that taper. A texture is an SVG filter with the noise that the renderer uses.
 */
import type { Effect, MadePaint, Scene, SceneFill, SceneNode } from "../../../renderer/types.ts";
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

/** How it is put on others is not up to its picture. */
const key = (paint: MadePaint) => JSON.stringify({ ...paint, blendMode: undefined });

const onPixels = ({ type }: Effect) => type === "halftone" || type === "dither";
export const isPictured = (node: SceneNode) => !!node.effects?.some(onPixels);

/** Whether `scene` has anything that needs a picture. */
export function needsPictures(scene: Scene) {
  const paints = (node: SceneNode): (SceneFill | undefined)[] => [
    node.fill,
    ...(node.extraFills ?? []),
    node.vector?.fill,
    node.vector?.stroke?.color,
    ...(node.vector?.extraFills ?? []),
    node.textStroke?.paint,
    ...[node.stroke, ...(node.extraStrokes ?? [])].map((stroke) => stroke?.paint),
  ];
  return scene.nodes.some(
    (node) => isPictured(node) || hasTaper(node) || paints(node).some(isMade),
  );
}

export function madePictures(all: { scene: Scene; pictures: ScenePictures }[]): MadePictures {
  const paints = new Map<string, Picture>();
  const nodes = new Map<SceneNode, Picture>();
  const own = new Map<SceneNode, (string | undefined)[]>();
  const outlines = new Map<string, string[][]>();
  for (const { scene, pictures } of all) {
    for (const one of pictures.paints) paints.set(key(one.paint), one);
    const byId = new Map(scene.nodes.map((node) => [node.id, node]));
    for (const one of pictures.nodes) nodes.set(byId.get(one.nodeId)!, one);
    for (const { nodeId, parts } of pictures.outlines) {
      own.set(byId.get(nodeId)!, parts.map((d) => d ?? undefined));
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
      return all && { all, own: own.get(node) ?? [] };
    },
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
const textureId = ({ size, radius }: Texture, { bounds }: SceneNode) =>
  `oc-texture-${[size, radius, bounds.width, bounds.height].join("-").replaceAll(".", "_")}`;

/** The CSS `filter` of the effects of `node` on itself, in the order of the list. */
export function layerFilter(node: SceneNode, made?: MadePictures) {
  // Its picture has them all.
  if (isPictured(node) && made?.node(node)) return "none";
  const steps = (node.effects ?? []).flatMap((effect) => {
    if (effect.type === "blur") return effect.radius ? [`blur(${px(effect.radius)})`] : [];
    return effect.type === "texture" ? [`url("#${textureId(effect, node)}")`] : [];
  });
  return steps.join(" ") || "none";
}

/** The filters that `layerFilter` names, for all `scenes`. */
export function textureFilters(scenes: Scene[]): Markup[] {
  const filters = new Map<string, Markup>();
  for (const node of scenes.flatMap((scene) => scene.nodes))
    for (const effect of node.effects ?? []) {
      if (effect.type !== "texture") continue;
      const { width, height } = node.bounds;
      const id = textureId(effect, node);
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
        children: [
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
        ],
      });
    }
  return [...filters.values()];
}
