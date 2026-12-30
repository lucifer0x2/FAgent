export const SCENE_VERSION = "scene-3";
export const RENDERER_VERSION = "web-4";
export const MAX_PIXELS = 16_000_000;
export interface FontManifest {
  id: string;
  family: string;
  hash: string;
  url: string;
  weight: number;
  style: string;
}
export interface AssetManifest {
  id: string;
  hash: string;
  url: string;
  mediaType: string;
}
export interface TextLine {
  text: string;
  x: number;
  y: number;
  width: number;
  /** Ink rectangle relative to this line's origin/baseline, not its containing box. */
  inkBounds?: Bounds;
  /** From and to, px from the line's origin, in order: where an underline makes room for ink. */
  gaps?: [number, number][];
}
export interface Measurement {
  width: number;
  height: number;
  lines: TextLine[];
  ascent?: number;
  missing?: number[];
  coverageUnavailable?: boolean;
}
export interface MeasureRequest {
  key: string;
  text: string;
  fontId: string;
  fontHash: string;
  family: string;
  weight: number;
  style: string;
  fontSize: number;
  lineHeight: number;
  width: number | null;
  letterSpacing?: number;
  textTransform?: string;
  /** Set by layout for `maxLines`; measureBatch ignores it (layout clips the extra lines). */
  maxLines?: number;
  /** Only "ellipsis"; measureBatch ignores it (layout reports TEXT_ELLIPSIS_UNAVAILABLE). */
  textOverflow?: string;
  /** measureBatch ignores these three (layout reports TEXT_FEATURES_UNAVAILABLE). */
  fontFeatures?: Record<string, number>;
  fontVariations?: Record<string, number>;
  inkBand?: { top: number; bottom: number; reach: number };
}
export interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface SceneNode {
  id: string;
  effectiveTheme?: string;
  parentId: string | null;
  kind: string;
  bounds: Bounds;
  lines: TextLine[];
  fontId: string | null;
  fontSize: number;
  lineHeight: number;
  letterSpacing?: number;
  /** OpenType features and axes by tag. Drawn by the Vello engine, SVG export and the HTML preview;
   * Canvas2D draws without them and reports `CANVAS_NOT_DRAWN`, as for `style` and `color` of a
   * decoration and the `gaps` of its lines. */
  fontFeatures?: Record<string, number>;
  fontVariations?: Record<string, number>;
  /** `offset` is from the baseline to the top of the line. Solid without `style`, in the color or
   * paint of the text without `color`. */
  decoration?: {
    line: string; offset: number; thickness: number;
    style?: "double" | "dotted" | "dashed" | "wavy"; color?: string;
  };
  fill: Paint;
  /** Fills painted over `fill`, in order. Drawn by the Vello engine, the HTML preview and SVG
   * export; Canvas2D and Chromium export draw `fill` alone and report `CANVAS_NOT_DRAWN`. A box
   * whose fill Canvas2D cannot draw has it here, over a transparent `fill`. */
  extraFills?: SceneFill[];
  assetId: string | null;
  fit: string;
  /** Of an image node; absent when nothing. Drawn by the Vello engine, the HTML preview and SVG export;
   * Canvas2D and Chromium export report `CANVAS_NOT_DRAWN`. */
  adjust?: Adjust;
  opacity: number;
  clip: boolean;
  /** Present when the author set `clip: true` (not a frame default); diagnostics only. */
  clipAuthored?: boolean;
  radius: number | Quad;
  /** 0..1, only when above 0: the corners ease into the edges. Drawn by the Vello engine, SVG export
   * and the HTML preview; Canvas2D and Chromium export draw round corners and report
   * `CANVAS_NOT_DRAWN`. */
  cornerSmoothing?: number;
  shadow?: SceneShadow[];
  /** Effects on the node and on what is behind it, at most one of each type. Drawn by the Vello
   * engine and the HTML preview (SVG: `texture` and an even `blur`); Canvas2D and Chromium export report
   * `CANVAS_NOT_DRAWN`. */
  effects?: Effect[];
  /** How the node, as one picture, is put on what its group painted before it; absent when normal and
   * on the root. Drawn by the Vello engine, the HTML preview and SVG export; Canvas2D and Chromium
   * export report `CANVAS_NOT_DRAWN`. */
  blendMode?: BlendMode;
  /** The node with everything in it is seen through the alpha of this paint, in its box. This and
   * `isMask`: the Vello engine, the HTML preview and SVG export; Canvas2D and Chromium export draw all
   * of it and report `CANVAS_NOT_DRAWN`. */
  mask?: ScenePaint;
  /** Not drawn: the siblings after it, up to the next mask, are one group seen through it. */
  isMask?: "alpha" | "luminance";
  /** Degrees clockwise about the middle of the box, after `flip` has mirrored it there. `bounds`, here and in all
   * that is in it, are those of the upright node. This, `flip` and `repeat`: the Vello engine, the HTML preview and
   * SVG export; Canvas2D and Chromium export draw it upright and once and report `CANVAS_NOT_DRAWN`. */
  rotate?: number;
  flip?: "x" | "y" | "xy";
  /** The node with everything in it is painted `count` times: each `offset` px further than the one before, or
   * turned by `angle` degrees more, 360 / `count` without it, about `center` in parts of the box. */
  repeat?:
    | { type: "linear"; count: number; offset: [number, number] }
    | { type: "radial"; count: number; center?: [number, number]; angle?: number };
  crop: { x: number; y: number; width: number; height: number } | null;
  stroke?: SceneStroke;
  /** Strokes painted over `stroke`, in order; only with `stroke`. Drawn by the Vello engine and
   * the HTML preview; Canvas2D, Chromium export and `?scene=server` draw `stroke` alone. */
  extraStrokes?: SceneStroke[];
  /**
   * The outline of a text's glyphs, and their shadows, first on top (`spread` 0, `inset` false).
   * Drawn by the Vello engine and the HTML preview; SVG export leaves out the shadows, Canvas2D
   * both. `stroke` and `shadow` are those of a box and never on a text.
   */
  textStroke?: TextStroke;
  textShadow?: SceneShadow[];
  /** `visible:false` here or on an ancestor: a zero box at the parent origin, never painted or hit. */
  hidden?: boolean;
  /**
   * Present on nodes of kind `vector`, whose own `fill` is "transparent" and which have no
   * stroke, shadow or radius of a box. Drawn by the Vello engine, SVG export and the HTML preview;
   * Canvas2D draws nothing.
   */
  vector?: SceneVector;
  /** The one line of a text runs along it (Vello, SVG export and the HTML preview). Canvas2D and
   * Chromium export draw it straight and report `CANVAS_NOT_DRAWN`. */
  textPath?: SceneTextPath;
}
/** A glyph is turned about the middle of its baseline, and not drawn when that is not on the path. */
export interface SceneTextPath {
  /** SVG path data. */
  path: string;
  /** Shown whole and centered in the bounds, as that of a vector; without it the path is in px of these. */
  viewBox?: Quad;
  /** Px along the path to where the line begins; may be below 0. */
  offset: number;
  /** Around the path, px of the node's bounds. */
  bounds: Bounds;
}
export type Quad = [number, number, number, number];
export type Paint = string | { type: "linear"; angle: number; stops: [number, string][] }
  | { type: "radial"; center: [number, number]; radius: number | [number, number] | null; stops: [number, string][] };
type Stops = [number, string][];
/** Every kind of paint; `from`, `to` and `center` are parts of the box, `angle`s degrees. */
export type ScenePaint = Paint
  | { type: "linear"; angle?: number; from: [number, number]; to: [number, number]; stops: Stops }
  | RingPaint
  | { type: "conic"; angle: number; center: [number, number]; stops: Stops }
  | ImagePaint
  | MadePaint;
/** Pictures to the renderer: grain, the node `nodeId` repeated, and colors that melt into one another. */
export type MadePaint =
  | { type: "noise"; size: number; density: number; colors: string[]; seed: number }
  | {
    type: "pattern"; nodeId: string; scale?: number; gap?: number; offset?: "row" | "column";
    /** Of the other two it is in the colors. */
    opacity?: number;
  }
  | { type: "mesh"; points: [x: number, y: number, color: string][] };
/** `radius` null reaches the farthest corner; `angle` turns the rings about the center. */
interface Rings<Type> {
  type: Type; center: [number, number]; radius: number | [number, number] | null;
  angle?: number; stops: Stops;
}
export type RingPaint = Rings<"radial"> | Rings<"diamond">;
/** `mix-blend-mode`. */
export type BlendMode = "normal" | "multiply" | "screen" | "overlay" | "darken" | "lighten"
  | "color-dodge" | "color-burn" | "hard-light" | "soft-light" | "difference" | "exclusion"
  | "hue" | "saturation" | "color" | "luminosity" | "plus-lighter";
/** A paint of a list. With a mode, a color is an object as well. */
export type SceneFill = ScenePaint
  | { type: "solid"; color: string; blendMode: BlendMode }
  | (Exclude<ScenePaint, string> & { blendMode: BlendMode });
/** What is done to the pixels of an image, each -1..1 and absent at 0: `web/src/preview/adjust.ts`. */
export interface Adjust {
  exposure?: number; contrast?: number; saturation?: number; temperature?: number; tint?: number;
  highlights?: number; shadows?: number;
}
/** `scale` is px per image pixel, for tiles; `crop` a part of the image, for the others. */
export interface ImagePaint {
  type: "image"; assetId: string; fit: "cover" | "contain" | "fit" | "tile";
  crop?: { x: number; y: number; width: number; height: number }; scale?: number;
  /** Of the other paints it is in the colors. */
  opacity?: number;
  adjust?: Adjust;
}
/** `showBehind`: it goes on under a box that lets it through, where CSS cuts it. That and `blendMode`
 * only in the Vello engine and the HTML preview. */
export interface SceneShadow {
  x: number; y: number; blur: number; spread: number; color: string; inset: boolean;
  blendMode?: BlendMode; showBehind?: boolean;
}
/** Those on the layer are applied in the order of the list. The `radius` of a blur is the standard
 * deviation, as in CSS `blur()`, that of a texture how far a point is moved. */
export type Effect =
  | { type: "blur" | "backdrop-blur"; radius: number }
  /** From one side of the box to the other, along `angle` as that of a gradient. */
  | { type: "blur" | "backdrop-blur"; radius: [number, number]; angle: number }
  | {
      type: "glass"; radius: number; refraction: number; depth: number; dispersion: number;
      splay: number; lightIntensity: number; lightAngle: number;
    }
  | { type: "texture"; size: number; radius: number }
  | { type: "halftone" | "dither"; size: number; colors?: string[] };
/** Resolved stroke, sides in CSS order [top, right, bottom, left]. */
export interface SceneStroke {
  color: [string, string, string, string];
  width: [number, number, number, number];
  align: "inside" | "center" | "outside";
  /** [on, off] px, uniform width and color only; drawn by the Vello engine, Canvas2D draws solid. */
  dash?: [number, number];
  /** The whole pattern, 4, 6 or 8 lengths, where `dash` is only the beginning of it. This and the next
   * two are only there with a `dash`, and drawn where that is. */
  dashes?: number[];
  /** How far into the pattern the stroke begins, at the end of the top left corner. */
  dashOffset?: number;
  /** How a dash ends, within the ring; "butt" when absent. */
  cap?: "round" | "square";
  /** What every side is painted with, over the node's bounds, by the Vello engine and the HTML
   * preview. `color` then is its mean, which Canvas2D draws. */
  paint?: Exclude<ScenePaint, string>;
}
/** `paint` runs over the node's bounds. `outside` is under the glyphs, the others are over them. */
export interface TextStroke {
  paint: ScenePaint;
  width: number;
  align: "inside" | "center" | "outside";
}
/** Outlines in the units of `viewBox`, drawn whole and centered in the node's bounds. */
export interface SceneVector {
  viewBox: Quad;
  /** Of every part without its own, placed in the bounds; "none" paints nothing. */
  fill?: ScenePaint;
  /** Painted over `fill` in the same parts, in order. */
  extraFills?: SceneFill[];
  stroke?: VectorStroke;
  /** Of all it paints, as one shape and in px, first on top (`spread` 0, `inset` false). */
  shadow?: SceneShadow[];
  /** Bottom first. Without any fill or stroke a part is filled like text (`#182230`). */
  parts: VectorPart[];
}
export interface VectorPart {
  /** SVG path data. */
  d: string;
  fillRule?: "nonzero" | "evenodd";
  /** A solid color, or "none". */
  fill?: string;
  /** Merged key by key over the vector's stroke, or "none". Its color is solid. */
  stroke?: "none" | (Partial<VectorStroke> & { color?: string });
  /** Multiplies the alpha of this part's paints; not a group. */
  opacity?: number;
  /** One part that has it makes all of them one shape, painted by the vector's fills alone: each is put
   * together with what those before it cover ("union" when absent). */
  op?: "union" | "subtract" | "intersect" | "exclude";
}
/** Centered on the path. Lengths count in view box units. */
export interface VectorStroke {
  /** Placed in the bounds of the node, as the fill is. */
  color: ScenePaint;
  width: number;
  cap: "butt" | "round" | "square";
  join: "miter" | "round" | "bevel";
  /** 4 when absent. */
  miterLimit?: number;
  /** 2, 4, 6 or 8 lengths of dashes and gaps in turn. */
  dash?: number[];
  /** How far into them each subpath begins. */
  dashOffset?: number;
  /** The shares of the width, 0 to 1, where a subpath begins and where it ends. Not with a dash. */
  taper?: [number, number];
}
export interface Provenance {
  projectId: string;
  revision: number;
  frameId: string;
  viewport: { width: number; height: number };
  theme: string;
  state: string;
  sceneVersion: string;
  rendererVersion: string;
  sourceSceneKey: string;
  fontManifestHash: string;
  assetManifestHash: string;
}
export interface Scene {
  schemaVersion: number;
  coordinateSpace: string;
  provenance: Provenance;
  nodes: SceneNode[];
  fonts: FontManifest[];
  assets: AssetManifest[];
  diagnostics: Array<string | { code: string; [key: string]: unknown }>;
}
export interface ResourceStatus {
  id: string;
  kind: "font" | "asset";
  status: "ready" | "failed";
  code?: string;
}
export interface Resources {
  glyphCoverage?: Map<string, import("./glyph-coverage").GlyphCoverage>;
  fonts: Map<string, FontManifest>;
  images: Map<string, HTMLImageElement>;
  assetHashes: Map<string, string>;
  readiness: ResourceStatus[];
  diagnostics: string[];
}
export interface LayoutInput {
  schemaVersion: number;
  projectId: string;
  revision: number;
  frameId: string;
  viewport: { width: number; height: number };
  theme?: string;
  state?: string;
  nodes: {
    id: string;
    parentId: string | null;
    kind: string;
    props: Record<string, unknown>;
  }[];
  fonts: FontManifest[];
  assets: AssetManifest[];
}
