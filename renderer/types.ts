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
  /** `offset` is from the baseline to the top of the line. Solid without `style`, in the color of
   * the text without `color`. */
  decoration?: {
    line: string; offset: number; thickness: number;
    style?: "double" | "dotted" | "dashed" | "wavy"; color?: string;
  };
  fill: Paint;
  assetId: string | null;
  fit: string;
  opacity: number;
  clip: boolean;
  /** Present when the author set `clip: true` (not a frame default); diagnostics only. */
  clipAuthored?: boolean;
  radius: number | Quad;
  shadow?: SceneShadow[];
  crop: { x: number; y: number; width: number; height: number } | null;
  stroke?: SceneStroke;
  /** Strokes painted over `stroke`, in order; only with `stroke`. Drawn by the Vello engine and
   * the HTML preview; Canvas2D, Chromium export and `?scene=server` draw `stroke` alone. */
  extraStrokes?: SceneStroke[];
  /** `visible:false` here or on an ancestor: a zero box at the parent origin, never painted or hit. */
  hidden?: boolean;
  /**
   * Present on nodes of kind `vector`, whose own `fill` is "transparent" and which have no
   * stroke, shadow or radius. Drawn by the Vello engine, SVG export and the HTML preview;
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
export interface SceneShadow { x: number; y: number; blur: number; spread: number; color: string; inset: boolean }
/** Resolved stroke, sides in CSS order [top, right, bottom, left]. */
export interface SceneStroke {
  color: [string, string, string, string];
  width: [number, number, number, number];
  align: "inside" | "center" | "outside";
  /** [on, off] px, uniform width and color only; drawn by the Vello engine, Canvas2D draws solid. */
  dash?: [number, number];
}
/** Outlines in the units of `viewBox`, drawn whole and centered in the node's bounds. */
export interface SceneVector {
  viewBox: Quad;
  /** Of every part without its own; "none" paints nothing, a gradient spans the bounds. */
  fill?: Paint;
  stroke?: VectorStroke;
  /** Bottom first. Without any fill or stroke a part is filled like text (`#182230`). */
  parts: VectorPart[];
}
export interface VectorPart {
  /** SVG path data. */
  d: string;
  fillRule?: "nonzero" | "evenodd";
  /** A solid color, or "none". */
  fill?: string;
  /** Merged key by key over the vector's stroke, or "none". */
  stroke?: "none" | Partial<VectorStroke>;
  /** Multiplies the alpha of this part's paints; not a group. */
  opacity?: number;
}
/** Centered on the path; the miter limit is 4. `width` and `dash` count in view box units. */
export interface VectorStroke {
  color: string;
  width: number;
  cap: "butt" | "round" | "square";
  join: "miter" | "round" | "bevel";
  /** [on, off] */
  dash?: [number, number];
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
