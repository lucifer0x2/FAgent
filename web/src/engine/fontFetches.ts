import { FetchSlots, type SlotTask } from "./fetchSlots.ts";

/** A font the engine needs: its id and content hash. */
export type FontRef = { id: string; hash: string };
type Manifest = FontRef & { url: string };

/** One fetch of a font's bytes, shared by every load that needs it. */
export interface FontFetch {
  promise: Promise<ArrayBuffer>;
  /** The sync that started it. */
  generation: number;
  /** Started for a stored record's font list, which may name fonts the frame no longer needs. */
  speculative: boolean;
  done: boolean;
  failed: boolean;
}

export interface FetchOptions {
  /** A frame waits for it (not the lookahead): it takes the next free slot. */
  urgent?: boolean;
  speculative?: boolean;
}

type Entry = FontFetch & { task: SlotTask<ArrayBuffer> };

export const fontKey = (font: FontRef) => `${font.id}:${font.hash}`;

/**
 * Font fetches queued or in flight, keyed by `id:hash`, so a frame, the lookahead and a newer
 * sync share one fetch per font instead of loading it twice. Fetches run in the worker's
 * shared request slots (`fetchSlots.ts`); a queued fetch starts (with its timeout) when a
 * slot frees, frames' fetches before the lookahead's. An entry leaves when its bytes are
 * loaded into the engine (`consumed`), when the current sync ends (`idle`), or as it settles
 * while no sync runs.
 */
export class FontFetches {
  private entries = new Map<string, Entry>();
  /** The running sync; undefined while the loader is idle. */
  private active?: number;
  private slots: FetchSlots;

  constructor(slots = new FetchSlots()) {
    this.slots = slots;
  }

  /**
   * Whether a failure of `entry` counts as `generation`'s attempt at the font. A failed fetch
   * of an older sync never does (that sync recorded nothing), nor, for a frame's own load,
   * one started for a stored record's font list: the load then fetches once itself.
   */
  attemptOf(entry: FontFetch, generation: number, speculative = false) {
    return entry.generation === generation && (speculative || !entry.speculative);
  }

  /** The fetch of `manifest`, shared unless only a failure that is not this caller's exists. */
  get(
    manifest: Manifest,
    generation: number,
    fetch: (manifest: Manifest) => Promise<ArrayBuffer>,
    options: FetchOptions = {},
  ): FontFetch {
    const key = fontKey(manifest);
    const known = this.entries.get(key);
    if (known && !(known.failed && !this.attemptOf(known, generation, options.speculative))) {
      if (options.urgent) known.task.promote();
      return known;
    }
    const task = this.slots.run(() => fetch(manifest), { urgent: options.urgent });
    const entry: Entry = {
      promise: task.promise,
      task,
      generation,
      speculative: Boolean(options.speculative),
      done: false,
      failed: false,
    };
    // Also handles the rejection: a fetch nobody awaits (lookahead, a superseded sync, the
    // fonts after a frame's failing one) never surfaces as an unhandled rejection.
    entry.promise.then(
      () => this.settled(key, entry, false),
      () => this.settled(key, entry, true),
    );
    this.entries.set(key, entry);
    return entry;
  }

  /** The engine holds the font now: its bytes are not kept. */
  consumed(key: string) {
    this.entries.delete(key);
  }

  /**
   * A sync starts: until it ends, settled fetches stay for it (also older syncs' bytes).
   * Older syncs' queued fetches no longer go before this sync's urgent ones; one this sync
   * asks for again is shared and promoted (`get`), and the rest never start if it ends first.
   */
  begin(generation: number) {
    this.active = generation;
    for (const entry of this.entries.values())
      if (entry.generation !== generation && !entry.done) entry.task.demote();
  }

  /**
   * The current sync ended: no load uses a fetch any more. Settled entries are dropped,
   * queued ones never start, and running ones are dropped as they settle.
   */
  idle() {
    this.active = undefined;
    for (const entry of this.entries.values()) entry.task.cancel(new Error("Font fetch cancelled."));
    for (const [key, entry] of this.entries) if (entry.done) this.entries.delete(key);
  }

  /** Fetches queued or running. */
  inFlight() {
    let count = 0;
    for (const entry of this.entries.values()) if (!entry.done) count++;
    return count;
  }

  /** Fetches kept (queued, running, or settled and not consumed). */
  size() {
    return this.entries.size;
  }

  private settled(key: string, entry: Entry, failed: boolean) {
    entry.done = true;
    entry.failed = failed;
    if (this.active === undefined && this.entries.get(key) === entry) this.entries.delete(key);
  }
}
