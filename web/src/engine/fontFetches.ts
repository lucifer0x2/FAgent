/** A font the engine needs: its id and content hash. */
export type FontRef = { id: string; hash: string };
type Manifest = FontRef & { url: string };

/** One fetch of a font's bytes, shared by every load that needs it. */
export interface FontFetch {
  promise: Promise<ArrayBuffer>;
  /** The sync that started it. */
  generation: number;
  done: boolean;
  failed: boolean;
}

export const fontKey = (font: FontRef) => `${font.id}:${font.hash}`;

/**
 * Font fetches in flight, keyed by `id:hash`, so a frame, the lookahead and a newer sync
 * share one fetch per font instead of loading it twice. An entry leaves when its bytes are
 * loaded into the engine (`consumed`) or, settled, when the loader is idle (`prune`).
 */
export class FontFetches {
  private entries = new Map<string, FontFetch>();

  /**
   * The fetch of `manifest`, started now unless one is running or settled. A failed fetch
   * of an older sync is not reused: that sync never recorded the font as unavailable, so
   * this sync fetches it again.
   */
  get(
    manifest: Manifest,
    generation: number,
    fetch: (manifest: Manifest) => Promise<ArrayBuffer>,
  ): FontFetch {
    const key = fontKey(manifest);
    const known = this.entries.get(key);
    if (known && !(known.failed && known.generation < generation)) return known;
    let promise: Promise<ArrayBuffer>;
    try {
      promise = fetch(manifest);
    } catch (cause) {
      promise = Promise.reject(cause);
    }
    const entry: FontFetch = { promise, generation, done: false, failed: false };
    // Also handles the rejection: a fetch nobody awaits (lookahead, a superseded sync, the
    // fonts after a frame's failing one) never surfaces as an unhandled rejection.
    promise.then(
      () => {
        entry.done = true;
      },
      () => {
        entry.done = true;
        entry.failed = true;
      },
    );
    this.entries.set(key, entry);
    return entry;
  }

  /** The engine holds the font now: its bytes are not kept. */
  consumed(key: string) {
    this.entries.delete(key);
  }

  /** Drops settled entries (the loader is idle: no load will use them). */
  prune() {
    for (const [key, entry] of this.entries) if (entry.done) this.entries.delete(key);
  }

  inFlight() {
    let count = 0;
    for (const entry of this.entries.values()) if (!entry.done) count++;
    return count;
  }
}
