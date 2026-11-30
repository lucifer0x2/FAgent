/** Fake engine module and worker runtime shared by the engine runtime tests. */
import type { EngineModule } from "../src/engine/engineApi.ts";
import type { WorkerMessage } from "../src/engine/protocol.ts";
import { engineRuntime } from "../src/engine/workerRuntime.ts";

/** Colour the fake WebGPU canvas shows (null: blank), read by the present probe. */
let presented: number | null = null;

/**
 * A fake engine module: `fail` lists backends whose surface creation throws; WebGPU
 * surface creation waits for `gate` when given.
 */
export function fakeModule(
  options: {
    fail?: string[];
    probe?: Record<string, string>;
    gate?: Promise<void>;
    /** The WebGPU canvas shows nothing (present probe). */
    blank?: boolean;
    /** `max_texture_size` of the attached backend (0: unknown). */
    maxTexture?: number;
    /** Runs at each `compute` (a test clock advancing by one frame's computation). */
    onCompute?: () => void;
    /** Whether `reuse` keeps the shown frame (default: nothing is reused). */
    reuse?: (frameId: string) => boolean;
    /** `frame_status` JSON (default `{}`). */
    frameStatus?: string;
    /** `set_text_lod` throws this message for every policy but "off" (an invalid policy). */
    textLodError?: string;
  } = {},
) {
  const calls: string[] = [];
  /** Every `set_camera` call: the camera the surface draws with. */
  const cameras: number[][] = [];
  let lost = false;
  let gpuError: string | undefined;
  let throwNext = false;
  const surface = (kind: string) => {
    if (options.fail?.includes(kind)) throw new Error(`${kind} unavailable`);
    calls.push(`surface:${kind}`);
    return { kind: () => kind, init_ms: 1, free: () => calls.push(`free:${kind}`) };
  };
  let attached = "";
  const engine = {
    attach: (s: { kind(): string }) => {
      attached = s.kind();
      lost = false;
      gpuError = undefined;
      calls.push(`attach:${attached}`);
    },
    detach: () => calls.push("detach"),
    backend: () => attached,
    start_probe: () => undefined,
    probe_status: () => options.probe?.[attached] ?? "ok",
    device_lost: () => lost,
    lose_device: () => (lost = true),
    gpu_error: () => gpuError,
    present_probe: (_size: number, rgb: number) => {
      calls.push(`present-probe:${attached}`);
      if (throwNext) {
        throwNext = false;
        throw new Error("render: simulated WebGPU render failure");
      }
      presented = options.blank ? null : rgb;
    },
    end_present_probe: () => undefined,
    simulate_gpu_fault: (fault: string) => {
      if (fault === "error") gpuError = "Validation Error: simulated";
      if (fault === "throw") throwNext = true;
    },
    set_text_mode: () => undefined,
    set_camera: (...args: number[]) => cameras.push(args),
    set_lod: (px: number) => calls.push(`lod:${px}`),
    set_greek_below_px: () => undefined,
    // Text LOD (Task 53 phase 1): recorded, so tests can follow the debug policy calls; with
    // `textLodError` every policy but "off" is refused, as the engine refuses an invalid one.
    set_text_lod: (json: string) => {
      if (options.textLodError !== undefined && json !== "off")
        throw new Error(options.textLodError);
      calls.push(`text-lod:${json}`);
    },
    set_camera_moving: (moving: boolean) => calls.push(`moving:${moving}`),
    max_texture_size: () => (attached ? (options.maxTexture ?? 8192) : 0),
    render: () => {
      if (lost) throw new Error("WebGPU device lost");
      if (throwNext) {
        throwNext = false;
        throw new Error("render: simulated WebGPU render failure");
      }
      calls.push(`render:${attached}`);
      // A render report as the engine returns it (fixed stats, the camera's scale).
      return JSON.stringify({
        scale: cameras.at(-1)?.[0] ?? 1,
        encodeMs: 3.14159,
        submitMs: 0.5,
        glyphs: 1200,
        greeked: 7,
        collapsed: 3,
        frames: 1,
      });
    },
    gpu_idle: () => true,
    frame_status: () => options.frameStatus ?? "{}",
    // Frame loading (sync): every frame computes and commits; nothing is reused.
    load_snapshot: () => calls.push("snapshot"),
    frame_keys: () => "[]",
    reuse: (frameId: string) => options.reuse?.(frameId) ?? false,
    required_fonts: () => "[]",
    compute: (_revision: number, id: string) => {
      calls.push(`compute:${id}`);
      options.onCompute?.();
      return JSON.stringify({ assets: [], width: 10, height: 10, diagnostics: [] });
    },
    commit: (id: string) => calls.push(`commit:${id}`),
    discard: () => undefined,
    set_layout: () => calls.push("layout"),
  };
  const module = {
    Engine: function Engine() {
      return engine;
    },
    Surface: {
      webgpu: async () => {
        await options.gate;
        return surface("webgpu");
      },
      webgl2: () => surface("webgl2"),
      cpu: () => surface("cpu"),
    },
  } as unknown as EngineModule;
  return { module, calls, engine, cameras };
}

export function runtime(
  module: EngineModule | Error,
  hasWebGpu = true,
  yieldTask = () => Promise.resolve(),
  now = () => 0,
  pollTask = yieldTask,
  delay = (_ms: number) => Promise.resolve(),
) {
  const posted: WorkerMessage[] = [];
  /** Images posted with `drawn`, in the transfer list of their message. */
  const transferred: unknown[] = [];
  const frames: ((time?: number) => void)[] = [];
  /** Animation frames come at 60 Hz after the test clock, so the draw cap never holds one. */
  let flushes = 0;
  let images = 0;
  const handle = engineRuntime({
    samplePixels: () => {
      const px = new Uint8ClampedArray(16 * 16 * 4);
      if (presented !== null)
        for (let i = 0; i < px.length; i += 4)
          px.set([(presented >> 16) & 255, (presented >> 8) & 255, presented & 255, 255], i);
      return px;
    },
    loadModule: async () => {
      if (module instanceof Error) throw module;
      return module;
    },
    post: (message, transfer = []) => {
      posted.push(message);
      transferred.push(...transfer);
    },
    createCanvas: () =>
      ({
        transferToImageBitmap: () => ({ id: ++images }),
      }) as unknown as OffscreenCanvas,
    nextFrame: (callback) => frames.push(callback),
    hasWebGpu: () => hasWebGpu,
    every: () => () => {},
    delay,
    now,
    yieldTask,
    pollTask,
    fetchBytes: async () => new ArrayBuffer(0),
    decodeImage: async () => ({ data: new Uint8Array(4), width: 1, height: 1 }),
  });
  /** Runs the pending animation frame at `at` (by default the next 60 Hz frame). */
  const flush = (at?: number) => {
    const time = at ?? now() + ++flushes * (1000 / 60);
    frames.splice(0).forEach((run) => run(time));
  };
  const attach = (backend: "webgpu" | "webgl2" | "cpu") =>
    handle({ type: "attach", backend, textMode: "outlines" });
  return { handle, posted, transferred, flush, attach };
}

export const kinds = (posted: WorkerMessage[]) =>
  posted.filter((m) => m.type !== "drawn").map((m) =>
    m.type === "backend" || m.type === "backend-failed"
      ? `${m.type}:${m.backend}${"rebuilt" in m && m.rebuilt ? ":rebuilt" : ""}`
      : m.type,
  );

const SNAPSHOT = {
  projectId: "p",
  slug: "p",
  name: "P",
  revision: 1,
  schemaVersion: 1,
  nodes: [],
  tokens: [],
  styles: [],
  assets: [],
  fonts: [],
  retention: { oldestCommitRevision: 0, idempotencyPolicy: "bounded" },
  truncated: false,
} as never;

export const sync = (frames: string[]) =>
  ({
    type: "sync",
    generation: 1,
    projectId: "p",
    revision: 1,
    snapshot: SNAPSHOT,
    frames: frames.map((frameId) => ({ frameId, width: 10, height: 10 })),
    bypass: false,
  }) as const;
