import type { Snapshot } from "../types.ts";
import type { Margin } from "./overscan.ts";

/** Drawing backends in fallback order; Canvas2D is the page's own last resort. */
export type Backend = "webgpu" | "webgl2" | "cpu";

/**
 * Simulated WebGPU failures (debug/test only): presents that leave the canvas blank, a
 * render that throws, a real uncaptured validation error.
 */
export type GpuFault = "blank" | "throw" | "error";

/**
 * How the engine draws glyphs: outlines (default, same glyphs as vello_cpu), the experimental
 * vello_gpu glyph atlas (`?glyphAtlas=1`) or glifo glyph runs without the atlas (debug:
 * `?engineDebug=1&glyphRun=1`, Task 53).
 */
export type TextMode = "outlines" | "atlas" | "glyph-run";

/** Debug text settings (`?engineDebug=1`, measurement only), sent with each attach when set. */
export interface TextDebug {
  /** `greekBelowPx=`: text below this many device px as bars. */
  greekBelowPx?: number;
  /** `textLod=`: text LOD policy JSON for `engine.set_text_lod` (Task 53 phase 1). */
  textLod?: string;
  /** `textRestMs=`: rest delay after the last camera for a `whileMoving` policy, ms. */
  textRestMs?: number;
}

/** The frame summary the engine returns instead of its scene (`crates/engine-wasm`). */
export interface EngineSummary {
  projectId: string;
  frameId: string;
  revision: number;
  width: number;
  height: number;
  nodeCount: number;
  sceneVersion: string;
  rendererVersion: string;
  coordinateSpace: string;
  sourceSceneKey: string;
  diagnostics: unknown[];
  fonts: string[];
  assets: { id: string; hash: string; mediaType: string }[];
  /** Union of node bounds `[x, y, width, height]`, frame-local; clicks outside cannot hit. */
  hitArea: [number, number, number, number] | null;
}

export interface FrameRequest {
  frameId: string;
  width: number;
  height: number;
}

export interface Placement {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Camera {
  /** Device px per scene px (zoom × devicePixelRatio). */
  scale: number;
  tx: number;
  ty: number;
  /** Canvas size in device px. */
  width: number;
  height: number;
}

export interface NodeBounds {
  frameId: string;
  id: string;
  kind: string;
  x: number;
  y: number;
  width: number;
  height: number;
  lines: number;
  /** `visible:false` here or on an ancestor: a zero box that takes no layout space. */
  hidden?: boolean;
}

export type PageMessage =
  /** Draw with `backend` on a fresh worker canvas; images come back as `drawn`. */
  | ({
      type: "attach";
      backend: Backend;
      textMode: TextMode;
      /** Debug: applied to a WebGPU surface before its present probe. */
      fault?: GpuFault;
      /** Camera redraws per second (`drawPacing.ts`); 0 = every frame; default 60. */
      maxDrawHz?: number;
    } & TextDebug)
  | {
      type: "sync";
      generation: number;
      projectId: string;
      revision: number;
      /** Only when the worker does not hold this revision yet. */
      snapshot?: Snapshot;
      frames: FrameRequest[];
      /** Retry: recompute even frames whose content key is unchanged. */
      bypass: boolean;
      /**
       * Strong ETag of the accepted snapshot (the server's response in this session): the
       * worker's scene cache keys frame digests by it, so a reload skips `frame_keys`.
       */
      etag?: string;
    }
  /** `seq` increases per layout; the worker answers `drawn` once a render shows it. */
  | { type: "layout"; placements: Placement[]; seq: number }
  | { type: "camera"; camera: Camera }
  /** Fraction of the viewport drawn beyond each edge (`overscan.ts`); 0 = none (default). */
  | { type: "overscan"; ratio: number }
  /**
   * Collapse threshold, device px (`lodSetting.ts`; 0 = full detail). The worker passes it to
   * `engine.set_lod` (bands, ramp and scale gate are applied there) and redraws once.
   */
  | { type: "lod"; collapseBelowPx: number }
  | { type: "hit"; id: number; x: number; y: number; revision: number }
  | {
      type: "bounds";
      id: number;
      frameId: string;
      revision: number;
      ids: string[];
    }
  | { type: "status"; id: number }
  | { type: "lose-device" }
  | { type: "gpu-fault"; fault: GpuFault };

export type WorkerMessage =
  /** Module loaded; the page may attach a canvas. */
  | { type: "ready"; loadMs: number }
  /** Module or engine bootstrap failed: the page falls back to Canvas2D. */
  | { type: "fatal"; error: string }
  | { type: "backend"; backend: Backend; initMs: number; rebuilt?: boolean }
  /** This backend cannot draw here; the page attaches a fresh canvas for the next one. */
  | { type: "backend-failed"; backend: Backend; error: string }
  | {
      type: "frame";
      generation: number;
      frameId: string;
      revision: number;
      summary?: EngineSummary;
      /**
       * Content unchanged since the shown revision: no recompute happened. `summary` and
       * `missing` then repeat what the engine shows, now at `revision`.
       */
      reused?: boolean;
      /** Imported from the worker's persistent scene cache instead of computed. */
      restored?: boolean;
      missing?: string[];
      error?: string;
    }
  | { type: "synced"; generation: number; error?: string }
  | { type: "rendered"; stats: RenderStats }
  /**
   * One render: `image` shows layout `layout` drawn with `camera` (device px), grown by
   * `margin` device px on each side (overscan). The page displays it and places it for its
   * current camera in the same task.
   */
  | { type: "drawn"; layout: number; camera?: Camera; margin?: Margin; image: ImageBitmap }
  | { type: "reply"; id: number; value: unknown };

export interface RenderStats {
  encodeMs: number;
  submitMs: number;
  /** Device viewport the draw used, px, and its scale (device px per scene unit). */
  width: number;
  height: number;
  scale: number;
  frames: number;
  culledFrames: number;
  /** Nodes tested by the walk: hidden, culled, collapsed and drawn ones (Task 52). */
  visited: number;
  nodes: number;
  glyphs: number;
  /** Clip, opacity, filter and image clip layers pushed. */
  layers: number;
  greeked: number;
  culled: number;
  /** Subtrees drawn as one level-of-detail stand-in rect (Task 52). */
  collapsed: number;
  analyticShadows: boolean;
}
