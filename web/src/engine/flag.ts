import type { Backend, GpuFault, TextDebug, TextMode } from "./protocol.ts";

export const RENDERER_STORAGE_KEY = "fagent.renderer";
const SCENE_STORAGE_KEY = "fagent.scene";

export interface RendererChoice extends TextDebug {
  renderer: "canvas2d" | "vello";
  /** First backend to try; later ones follow `nextBackend`. */
  backend: Backend;
  /**
   * Experimental vello_gpu glyph atlas instead of outlines (`?glyphAtlas=1`); debug glifo glyph
   * runs without the atlas (`?engineDebug=1&glyphRun=1`; the atlas wins when both are set).
   */
  textMode: TextMode;
  /** Debug (`?engineDebug=1&gpuFault=blank|throw|error`): simulated WebGPU failure at attach. */
  gpuFault?: GpuFault;
  // Debug text settings (`TextDebug`, measurement only; unset keeps the engine default):
  // `greekBelowPx=<n|inf>` draws text below n device px as bars (`inf`: every line);
  // `textLod=<url-encoded JSON object>` sets the text LOD policy (`engine.set_text_lod`);
  // `textRestMs=<n>` is the rest delay of a `whileMoving` policy (default 100 ms; the worker
  // clamps it to 34 ms, `MIN_TEXT_REST_MS`, so the gesture's draw comes first, up to 2000 ms,
  // `MAX_TEXT_REST_MS`).
}

const FAULTS: GpuFault[] = ["blank", "throw", "error"];

/** `inf`/`infinity` or a finite number ≥ 0; anything else is ignored. */
function greekBelowPx(value: string | null): number | undefined {
  if (value === null || value.trim() === "") return undefined;
  if (["inf", "infinity"].includes(value.trim().toLowerCase())) return Infinity;
  const px = Number(value);
  return Number.isFinite(px) && px >= 0 ? px : undefined;
}

/**
 * A JSON object, normalized (`JSON.stringify`); anything else is ignored with a warning: a
 * typo in a measurement URL must not pass silently as the default policy.
 */
function textLod(value: string | null): string | undefined {
  if (value === null || value.trim() === "") return undefined;
  try {
    const policy: unknown = JSON.parse(value);
    if (policy && typeof policy === "object" && !Array.isArray(policy))
      return JSON.stringify(policy);
  } catch {
    // Reported below.
  }
  console.warn(`[fagent engine] ignoring textLod=${value}: not a JSON object`);
  return undefined;
}

/** A finite number of ms ≥ 0; anything else is ignored. */
function restMs(value: string | null): number | undefined {
  if (value === null || value.trim() === "") return undefined;
  const ms = Number(value);
  return Number.isFinite(ms) && ms >= 0 ? ms : undefined;
}

const BACKENDS: Record<string, Backend> = {
  vello: "webgpu",
  webgpu: "webgpu",
  webgl2: "webgl2",
  cpu: "cpu",
};

/**
 * The Vello engine (WebGPU first) is the default. `?renderer=canvas2d` (or `fagent.renderer`
 * in local storage) keeps the Canvas2D painter; so does choosing server scenes
 * (`?scene=server` or `fagent.scene`), which only the Canvas2D path consumes.
 * `webgl2`/`cpu` start further down the fallback chain (testing). The query beats storage;
 * an explicit renderer beats the scene choice at the same level; unknown values are ignored.
 */
export function rendererChoice(
  search = globalThis.location?.search ?? "",
  storage?: Pick<Storage, "getItem">,
): RendererChoice {
  const params = new URLSearchParams(search);
  const selected =
    params.get("renderer") ??
    (params.get("scene") === "server" ? "canvas2d" : null) ??
    saved(storage);
  const debug = params.get("engineDebug") === "1";
  const fault = debug ? FAULTS.find((f) => f === params.get("gpuFault")) : undefined;
  const greek = debug ? greekBelowPx(params.get("greekBelowPx")) : undefined;
  const lod = debug ? textLod(params.get("textLod")) : undefined;
  const rest = debug ? restMs(params.get("textRestMs")) : undefined;
  const yes = (name: string) => ["1", "true"].includes(params.get(name) ?? "");
  const atlas = yes("glyphAtlas");
  const glyphRun = debug && yes("glyphRun");
  const canvas = selected === "canvas2d";
  return {
    renderer: canvas ? "canvas2d" : "vello",
    backend: (selected && BACKENDS[selected]) || "webgpu",
    textMode: atlas ? "atlas" : glyphRun ? "glyph-run" : "outlines",
    ...(fault ? { gpuFault: fault } : {}),
    ...(greek !== undefined ? { greekBelowPx: greek } : {}),
    ...(lod !== undefined ? { textLod: lod } : {}),
    ...(rest !== undefined ? { textRestMs: rest } : {}),
  };
}

function saved(storage?: Pick<Storage, "getItem">): string | null {
  try {
    const store = storage ?? globalThis.localStorage;
    return (
      store?.getItem(RENDERER_STORAGE_KEY) ??
      (store?.getItem(SCENE_STORAGE_KEY) === "server" ? "canvas2d" : null)
    );
  } catch {
    return null;
  }
}

/**
 * WebGPU → WebGL2 → vello_cpu; after the CPU backend only Canvas2D remains (`null`).
 * A lost WebGPU device is rebuilt once in the worker before this is consulted.
 */
export function nextBackend(failed: Backend): Backend | null {
  return failed === "webgpu" ? "webgl2" : failed === "webgl2" ? "cpu" : null;
}
