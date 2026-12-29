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
  decoration?: { line: string; offset: number; thickness: number };
  fill: Paint;
  assetId: string | null;
  fit: string;
  opacity: number;
  clip: boolean;
  /** Present when the author set `clip: true` (not a frame default); diagnostics only. */
  clipAuthored?: boolean;
  radius: number | Quad;
  /** 0..1, only when above 0: the corners ease into the edges. Drawn by the Vello engine, SVG export
   * and the HTML preview; Canvas2D and Chromium export draw round corners and say `CANVAS_NOT_DRAWN`. */
  cornerSmoothing?: number;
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
  /** The whole pattern, 4, 6 or 8 lengths, where `dash` is only the beginning of it. This and the next
   * two are only there with a `dash`, and drawn where that is. */
  dashes?: number[];
  /** How far into the pattern the stroke begins, at the end of the top left corner. */
  dashOffset?: number;
  /** How a dash ends, within the ring; "butt" when absent. */
  cap?: "round" | "square";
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
  /** One part that has it makes all of them one shape, painted by the vector's fill alone: each is put
   * together with what those before it cover ("union" when absent). */
  op?: "union" | "subtract" | "intersect" | "exclude";
}
/** Centered on the path. Lengths count in view box units. */
export interface VectorStroke {
  color: string;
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
