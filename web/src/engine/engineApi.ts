/** The wasm-bindgen surface of `crates/engine-wasm` the worker uses (generated glue). */
export interface SurfaceApi {
  kind(): string;
  readonly init_ms: number;
  free(): void;
}

export interface EngineApi {
  attach(surface: SurfaceApi): void;
  detach(): void;
  backend(): string;
  start_probe(): void;
  probe_status(): string;
  device_lost(): boolean;
  /** Largest canvas side of the attached backend, device px; 0 when unknown. */
  max_texture_size(): number;
  lose_device(): void;
  /** First uncaptured WebGPU error of the attached surface. */
  gpu_error(): string | undefined;
  present_probe(size: number, rgb: number): void;
  end_present_probe(): void;
  simulate_gpu_fault(fault: string): void;
  /** "outlines", "atlas" or "glyph-run" (`TextMode`). */
  set_text_mode(mode: string): void;
  load_snapshot(json: string): void;
  frame_keys(revision: number, frames: string): string;
  required_fonts(
    revision: number,
    frameId: string,
    width: number,
    height: number,
  ): string;
  has_font(id: string, hash: string): boolean;
  load_font(id: string, hash: string, bytes: Uint8Array): void;
  compute(
    revision: number,
    frameId: string,
    width: number,
    height: number,
    digest: string,
  ): string;
  /** Whether the shown frame has content `digest` (so `reuse` would succeed). */
  shows(frameId: string, digest: string): boolean;
  /** Persistent record of the shown frame while it has `digest` (throws otherwise). */
  export_record(frameId: string, digest: string): Uint8Array;
  /** `[{id, hash}]` of the fonts the shown frame draws with (JSON). */
  record_fonts(frameId: string): string;
  /**
   * Stages a record as `compute` would; returns the summary JSON. Throws `{code, message}`
   * when the record does not answer the request or one of its fonts is not loaded.
   */
  import_record(
    bytes: Uint8Array,
    revision: number,
    frameId: string,
    width: number,
    height: number,
    digest: string,
  ): string;
  has_image(id: string, hash: string): boolean;
  add_image(
    id: string,
    hash: string,
    rgba: Uint8Array,
    width: number,
    height: number,
  ): void;
  commit(frameId: string): boolean;
  discard(frameId: string): void;
  reuse(frameId: string, digest: string, revision: number): boolean;
  set_layout(json: string): void;
  set_camera(
    scale: number,
    tx: number,
    ty: number,
    width: number,
    height: number,
  ): void;
  /**
   * Collapse threshold, device px (f32; 0 = off): subtrees smaller on screen are drawn as one
   * stand-in rect; bands, ramp and scale gate are the engine's (Task 52).
   */
  set_lod(collapse_below_px: number): void;
  /**
   * Debug/measurement only (`?engineDebug=1&greekBelowPx=`): text below this many device px
   * as bars (f32; Infinity = every line, 0 = never, NaN = engine default).
   */
  set_greek_below_px(px: number): void;
  /**
   * Debug/measurement only (`?engineDebug=1&textLod=`, Task 53 phase 1): text LOD policy JSON
   * (`small`, `large`, `belowPx`, `band`, `whileMoving`, `atlasPpemStep`); "" or "off" = default.
   */
  set_text_lod(json: string): void;
  /** Whether a camera gesture is in progress (a `whileMoving` text LOD policy applies only then). */
  set_camera_moving(moving: boolean): void;
  /** Draws the board; returns the render report JSON (`DrawStats`, encodeMs, submitMs, scale). */
  render(): string;
  gpu_idle(): boolean;
  hit_test(x: number, y: number, revision: number): string;
  bounds(frameId: string, revision: number, ids: string): string;
  frame_status(): string;
}

export interface EngineModule {
  Engine: new () => EngineApi;
  /** Layout version of `export_record`/`import_record` records (persistent cache key). */
  record_format?: () => number;
  Surface: {
    webgpu(canvas: OffscreenCanvas): Promise<SurfaceApi>;
    webgl2(canvas: OffscreenCanvas): SurfaceApi;
    cpu(canvas: OffscreenCanvas): SurfaceApi;
  };
}
