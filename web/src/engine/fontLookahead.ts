import type { EngineApi } from "./engineApi.ts";
import { fontKey, type FontFetches, type FontRef } from "./fontFetches.ts";
import type { FrameRequest } from "./protocol.ts";
import type { StoredRecord } from "./recordStore.ts";

/** Frames, from the one about to load, whose fonts are fetched ahead. */
export const PREFETCH_FRAMES = 4;
/** Fetches in flight from which the lookahead starts none for later frames. */
export const PREFETCH_FETCHES = 6;

type Manifest = FontRef & { url: string };

export interface LookaheadOptions {
  engine: EngineApi;
  revision: number;
  generation: number;
  bypass: boolean;
  frames: FrameRequest[];
  digests: Map<string, string>;
  /** The sync's scene cache reads; a frame is planned only once its read missed. */
  records?: Map<string, Promise<StoredRecord | undefined>>;
  /** The snapshot's font manifests; undefined: no lookahead. */
  manifests?: Manifest[];
  failed: Set<string>;
  fetches: FontFetches;
  fetch(manifest: Manifest): Promise<ArrayBuffer>;
}

/**
 * Starts the font fetches of the next frames of a sync while earlier frames load (or the
 * backend attaches), so a frame's fonts are often in flight or fetched when it computes.
 * Frames the engine will reuse and frames that may be restored from the scene cache are
 * skipped: `required_fonts` runs only for frames that will compute, once per frame (the
 * frame's load uses the same list).
 */
export class FontLookahead {
  private required = new Map<string, FontRef[]>();
  /** Frames whose cache read is known to have missed. */
  private missed = new Set<string>();
  private options: LookaheadOptions;

  constructor(options: LookaheadOptions) {
    this.options = options;
    for (const [frameId, record] of options.records ?? [])
      record.then(
        (found) => {
          if (!found) this.missed.add(frameId);
        },
        () => undefined,
      );
  }

  /** `required_fonts` of `frame` (computed once; throws as the engine does). */
  fonts(frame: FrameRequest): FontRef[] {
    const known = this.required.get(frame.frameId);
    if (known) {
      this.required.delete(frame.frameId);
      return known;
    }
    return this.compute(frame);
  }

  /** Fetches ahead for `frames[from, from + PREFETCH_FRAMES)`; never throws. */
  plan(from: number) {
    const { engine, frames, manifests, fetches } = this.options;
    if (!manifests || typeof engine.has_font !== "function") return;
    for (const [ahead, frame] of frames.slice(from, from + PREFETCH_FRAMES).entries()) {
      try {
        if (!this.computes(frame)) continue;
        let required = this.required.get(frame.frameId);
        if (!required) {
          required = this.compute(frame);
          this.required.set(frame.frameId, required);
        }
        for (const font of required) {
          // The frame about to load fetches these fonts anyway: only later frames are capped.
          if (ahead > 0 && fetches.inFlight() >= PREFETCH_FETCHES) return;
          if (this.options.failed.has(fontKey(font)) || engine.has_font(font.id, font.hash))
            continue;
          const manifest = manifests.find(
            (item) => item.id === font.id && item.hash === font.hash,
          );
          if (manifest) fetches.get(manifest, this.options.generation, this.options.fetch);
        }
      } catch {
        // Lookahead is an optimization: the frame's own load reports what fails.
      }
    }
  }

  /** Whether `frame` will compute (not reused, not possibly restored from the cache). */
  private computes(frame: FrameRequest) {
    const { engine, bypass, digests, records } = this.options;
    const digest = digests.get(frame.frameId) ?? "";
    // Reused frames load nothing (test fakes may lack `shows`: then every frame may compute).
    const reused =
      !bypass && digest && typeof engine.shows === "function" && engine.shows(frame.frameId, digest);
    if (reused) return false;
    return !records?.has(frame.frameId) || this.missed.has(frame.frameId);
  }

  private compute(frame: FrameRequest): FontRef[] {
    return JSON.parse(
      this.options.engine.required_fonts(
        this.options.revision,
        frame.frameId,
        frame.width,
        frame.height,
      ),
    );
  }
}
