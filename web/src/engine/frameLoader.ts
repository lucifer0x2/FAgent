import type { EngineApi } from "./engineApi.ts";
import { FETCHES_AT_ONCE, FetchSlots } from "./fetchSlots.ts";
import { fontKey, FontFetches, type FontRef } from "./fontFetches.ts";
import { FontLookahead } from "./fontLookahead.ts";
import type {
  EngineSummary,
  FrameRequest,
  PageMessage,
  Placement,
  WorkerMessage,
} from "./protocol.ts";
import type { StoredRecord } from "./recordStore.ts";
import type { SceneCache } from "./sceneCache.ts";
import { snapshotResources } from "../scene/manifests.ts";
import type { Snapshot } from "../types.ts";

type Sync = Extract<PageMessage, { type: "sync" }>;
type Manifest = { id: string; hash: string; url: string; mediaType?: string };
type Manifests = ReturnType<typeof snapshotResources>;
type Decoded = Awaited<ReturnType<FrameLoaderDeps["decodeImage"]>>;
type Shown = {
  frameId: string;
  revision: number;
  summary: EngineSummary;
  missing: string[];
  restored?: boolean;
};

export interface FrameLoaderDeps {
  engine: () => EngineApi;
  /** Validated immutable bytes (SHA-256 against the manifest). */
  fetchBytes(manifest: Manifest): Promise<ArrayBuffer>;
  /** Validated font bytes (a persistent cache in front of `fetchBytes`); default `fetchBytes`. */
  fetchFont?(manifest: Manifest): Promise<ArrayBuffer>;
  /** Straight RGBA8 pixels of an encoded image. */
  decodeImage(
    bytes: ArrayBuffer,
    mediaType: string,
  ): Promise<{ data: Uint8Array; width: number; height: number }>;
  post(message: WorkerMessage): void;
  requestRender(): void;
  /** Lets camera messages and renders run between frames. */
  yieldTask(): Promise<void>;
  /**
   * Persistent scene cache (Task 42). Without it every frame computes, exactly as before;
   * with it, frames whose records are stored are imported instead.
   */
  cache?: SceneCache;
}

const message = (cause: unknown, fallback: string) =>
  typeof (cause as { message?: unknown })?.message === "string"
    ? (cause as { message: string }).message
    : fallback;

/** A newer sync took over while a frame loaded. */
const SUPERSEDED = Symbol("superseded");

/** The asset of an image, by the ID that the engine gives it: one that is adjusted is an image of its own,
 * and the engine does the adjusting (`paint-vello/src/adjust.rs`). */
const assetOf = ({ id }: { id: string }) => id.split("?", 1)[0];

/**
 * The snapshot's font and image manifests, which do not depend on the frame: built once per
 * sync. On error, every frame reports it itself (and the lookahead does not plan).
 */
function syncResources(
  snapshot: Snapshot,
  request: Sync,
): { manifests?: Manifests; error?: unknown } {
  const frame = request.frames[0];
  if (!frame) return {};
  try {
    return {
      manifests: snapshotResources(snapshot, {
        projectId: request.projectId,
        revision: request.revision,
        ...frame,
      }),
    };
  } catch (error) {
    return { error };
  }
}

/**
 * Computes the requested frames one at a time, in the engine, from the accepted snapshot.
 * A newer `sync` supersedes the running one between steps; frames already shown stay on
 * screen (marked by their older revision) until their replacement is committed. The fonts
 * of the next frames are fetched ahead (`fontLookahead.ts`), one shared fetch per font.
 *
 * With a scene cache: a strong snapshot ETag seen before gives the frame digests without
 * `frame_keys`; frames the engine does not show are read from disk in one batch (started
 * before the first frame, so it overlaps the backend attach) and imported instead of
 * computed; computed frames are written after the load has drawn them.
 */
export class FrameLoader {
  private generation = 0;
  /** The loaded snapshot and the ETag that arrived with it (the only one trusted for it). */
  private accepted?: { projectId: string; revision: number; snapshot: Snapshot; etag?: string };
  private failedFonts = new Set<string>();
  /** Request slots shared by font and image fetches (`fetchSlots.ts`). */
  private slots = new FetchSlots();
  /** Font fetches shared by frames, the lookahead and a newer sync (one fetch per font). */
  private fetches = new FontFetches(this.slots);
  private fetchFont = (manifest: Manifest) =>
    (this.deps.fetchFont ?? this.deps.fetchBytes)(manifest);
  /**
   * What the page was told about each committed frame. A reused frame resends it: the page
   * may never have received or kept the first answer (another scope showed the same frame,
   * or a newer sync replaced the view before it published), and without a summary it
   * would keep that frame's skeleton although the engine draws it.
   */
  private shown = new Map<string, { summary: EngineSummary; missing: string[] }>();
  /** Loads in progress, and their end (cache writes wait for it). */
  private loading = 0;
  private idle: Promise<void> = Promise.resolve();
  private settle = () => {};
  /** The running sync's cache reads; a newer sync aborts them. */
  private reads?: AbortController;

  private deps: FrameLoaderDeps;

  constructor(deps: FrameLoaderDeps) {
    this.deps = deps;
  }

  /**
   * Places the board's frames. The engine releases every frame the layout leaves out
   * (`set_layout`), so what the page was told about those frames is dropped too: `shown`
   * holds only placed frames instead of every frame computed since the project opened.
   */
  setLayout(placements: Placement[]) {
    this.deps.engine().set_layout(JSON.stringify(placements));
    const placed = new Set(placements.map((placement) => placement.id));
    for (const frameId of this.shown.keys())
      if (!placed.has(frameId)) this.shown.delete(frameId);
  }

  async sync(request: Sync) {
    this.generation = request.generation;
    this.reads?.abort();
    const reads = (this.reads = new AbortController());
    const { engine, post } = { engine: this.deps.engine(), post: this.deps.post };
    const current = () => this.generation === request.generation;
    const cache = this.deps.cache;
    const end = this.begin();
    this.fetches.begin(request.generation);
    let lookahead: FontLookahead | undefined;
    try {
      if (request.snapshot) {
        if (
          request.snapshot.projectId !== request.projectId ||
          request.snapshot.revision !== request.revision
        )
          throw new Error("Engine snapshot does not match its request.");
        engine.load_snapshot(JSON.stringify(request.snapshot));
        // Another project's frames are released by the engine (`load_snapshot`).
        if (this.accepted && this.accepted.projectId !== request.projectId) this.shown.clear();
        this.accepted = {
          projectId: request.projectId,
          revision: request.revision,
          snapshot: request.snapshot,
          etag: request.etag,
        };
      }
      const accepted = this.accepted;
      if (
        accepted?.projectId !== request.projectId ||
        accepted.revision !== request.revision
      )
        throw new Error("The engine is missing this snapshot revision.");
      if (request.bypass) this.failedFonts.clear();
      // The cache is read only from here on: this sync carries a snapshot the server answered.
      // An ETag that did not arrive with the loaded snapshot names another representation
      // (same revision, new bytes): its digests are neither read nor filed from this one.
      const etag = request.etag && request.etag === accepted.etag ? request.etag : undefined;
      const digests = cache
        ? await this.cachedKeys(cache, engine, request, etag, reads.signal, current)
        : this.keys(engine, request);
      if (!digests || !current()) return;
      const records =
        cache && !request.bypass
          ? this.lookup(cache, engine, request, digests, reads.signal)
          : undefined;
      const resources = syncResources(accepted.snapshot, request);
      lookahead = new FontLookahead({
        engine,
        revision: request.revision,
        generation: request.generation,
        bypass: Boolean(request.bypass),
        frames: request.frames,
        digests,
        records,
        manifests: resources.manifests?.fonts,
        failed: this.failedFonts,
        fetches: this.fetches,
        fetch: this.fetchFont,
        current,
      });
      // Fetching (not computing) overlaps the wait for the backend in the first yield. Only
      // font requirements are read here (`required_fonts`) and fetches started: no frame is
      // computed before the yield below, which also guards the backend attach.
      lookahead.plan(0);
      for (const [index, frame] of request.frames.entries()) {
        await this.deps.yieldTask();
        if (!current()) return;
        lookahead.plan(index);
        const digest = digests.get(frame.frameId) ?? "";
        if (
          !request.bypass &&
          engine.reuse(frame.frameId, digest, request.revision)
        ) {
          const shown = this.shown.get(frame.frameId);
          if (shown) shown.summary = { ...shown.summary, revision: request.revision };
          post({
            type: "frame",
            generation: request.generation,
            frameId: frame.frameId,
            revision: request.revision,
            reused: true,
            ...(shown ? { summary: shown.summary, missing: shown.missing } : {}),
          });
          continue;
        }
        try {
          const { manifests, error } = resources;
          if (!manifests) throw error;
          const stored = records ? await records.get(frame.frameId) : undefined;
          if (!current()) return;
          let result: Shown | typeof SUPERSEDED | undefined = stored
            ? await this.restore(engine, manifests, request, frame, digest, stored, current)
            : undefined;
          if (result === SUPERSEDED) return;
          if (!result) {
            result = await this.load(
              engine,
              manifests,
              request,
              frame,
              digest,
              lookahead.fonts(frame),
              current,
            );
            if (!result) return;
            if (cache && digest)
              cache.computed({
                projectId: request.projectId,
                frameId: frame.frameId,
                digest,
                width: frame.width,
                height: frame.height,
                assets: result.summary.assets,
              });
          }
          post({ type: "frame", generation: request.generation, ...result });
        } catch (cause) {
          engine.discard(frame.frameId);
          if (!current()) return;
          post({
            type: "frame",
            generation: request.generation,
            frameId: frame.frameId,
            revision: request.revision,
            error: message(cause, "Frame unavailable."),
          });
        }
      }
      if (current()) post({ type: "synced", generation: request.generation });
    } catch (cause) {
      if (current())
        post({
          type: "synced",
          generation: request.generation,
          error: message(cause, "Engine scene computation failed."),
        });
    } finally {
      lookahead?.close();
      end();
      // The superseding sync keeps the fetches it may still share until it ends itself.
      if (current()) this.fetches.idle();
      // Off the critical path: after the draw that showed this load's frames.
      if (cache) void this.persist(cache);
    }
  }

  /** Marks a load as running until the returned function is called. */
  private begin() {
    if (this.loading++ === 0) this.idle = new Promise((resolve) => (this.settle = resolve));
    let ended = false;
    return () => {
      if (ended) return;
      ended = true;
      if (--this.loading === 0) this.settle();
    };
  }

  private keys(engine: EngineApi, request: Sync) {
    const digests = new Map<string, string>();
    try {
      const keys: { frameId: string; digest?: string }[] = JSON.parse(
        engine.frame_keys(request.revision, JSON.stringify(request.frames)),
      );
      for (const key of keys)
        if (key.digest) digests.set(key.frameId, key.digest);
    } catch {
      // Frames are then computed without reuse.
    }
    return digests;
  }

  /**
   * Digests stored for `etag` (trusted for the loaded snapshot) and this frame list, else
   * `frame_keys` (then stored). Undefined when a newer sync took over during the reads: a dead
   * request runs no `frame_keys` (~0.4 s on a 229-frame board) and files nothing.
   */
  private async cachedKeys(
    cache: SceneCache,
    engine: EngineApi,
    request: Sync,
    etag: string | undefined,
    signal: AbortSignal,
    current: () => boolean,
  ) {
    const framesKey = etag ? await cache.framesKey(request.frames) : undefined;
    if (!current()) return undefined;
    if (etag && framesKey && !request.bypass) {
      const known = await cache.digests(request.projectId, etag, framesKey, signal);
      if (!current()) return undefined;
      if (known) return known;
    }
    const digests = this.keys(engine, request);
    if (etag && framesKey) cache.rememberDigests(request.projectId, etag, framesKey, digests);
    return digests;
  }

  /** One batched read of the frames the engine does not show with their current digest. */
  private lookup(
    cache: SceneCache,
    engine: EngineApi,
    request: Sync,
    digests: Map<string, string>,
    signal: AbortSignal,
  ) {
    const wanted = request.frames.flatMap((frame) => {
      const digest = digests.get(frame.frameId);
      return digest && !engine.shows(frame.frameId, digest)
        ? [{ frameId: frame.frameId, digest, width: frame.width, height: frame.height }]
        : [];
    });
    return cache.lookup(request.projectId, wanted, signal);
  }

  /**
   * Fetches the fonts in `required` the engine lacks, all at once (sharing fetches already
   * running), and loads them in `required` order; false: none fetched. A failed fetch is
   * remembered (later frames fail without fetching again) unless a newer sync took over
   * meanwhile, or the list is a stored record's (`speculative`: it may name a font the frame
   * no longer needs; computing then reports the fonts it does need). A failed fetch that was
   * not this load's attempt (an older sync's, or a stored record's for a frame's own load) is
   * retried once (`FontFetches.attemptOf`).
   */
  private async fonts(
    engine: EngineApi,
    manifests: Manifests,
    required: FontRef[],
    generation: number,
    current: () => boolean,
    speculative = false,
  ): Promise<boolean | typeof SUPERSEDED> {
    const wanted = new Map<string, { font: FontRef; manifest: Manifest }>();
    for (const font of required) {
      const key = fontKey(font);
      if (wanted.has(key) || engine.has_font(font.id, font.hash)) continue;
      const manifest = manifests.fonts.find(
        (item) => item.id === font.id && item.hash === font.hash,
      );
      if (!manifest || this.failedFonts.has(key))
        throw new Error(`Missing font: ${font.id}`);
      wanted.set(key, { font, manifest });
    }
    const options = { urgent: true, speculative };
    // Set once a font failed: the fonts after it are not retried.
    let failed = false;
    const fetches = [...wanted].map(([key, { font, manifest }]) => {
      const fetch = this.fetches.get(manifest, generation, this.fetchFont, options);
      // Retries start as soon as their failure is known, all at once; loading stays in order.
      const bytes = fetch.promise.catch((cause) => {
        if (failed || !current() || this.fetches.attemptOf(fetch, generation, speculative))
          throw cause;
        return this.fetches.get(manifest, generation, this.fetchFont, options).promise;
      });
      // The fonts after a failing one are awaited by nobody.
      bytes.catch(() => undefined);
      return { key, font, bytes };
    });
    let fetchedFont = false;
    for (const { key, font, bytes: fetched } of fetches) {
      let bytes: ArrayBuffer;
      try {
        bytes = await fetched;
      } catch (cause) {
        failed = true;
        if (!current()) return SUPERSEDED;
        if (!speculative) this.failedFonts.add(key);
        throw new Error(`Missing font: ${font.id} (${message(cause, "unavailable")})`);
      }
      if (!current()) return SUPERSEDED;
      engine.load_font(font.id, font.hash, new Uint8Array(bytes));
      this.fetches.consumed(key);
      fetchedFont = true;
    }
    // Page messages ran while the font was fetched: a camera or layout received then is drawn
    // before this frame computes, as it would be between two frames.
    if (fetchedFont) {
      await this.deps.yieldTask();
      if (!current()) return SUPERSEDED;
    }
    return fetchedFont;
  }

  private async load(
    engine: EngineApi,
    manifests: Manifests,
    request: Sync,
    frame: FrameRequest,
    digest: string,
    required: FontRef[],
    current: () => boolean,
  ) {
    const fonts = await this.fonts(engine, manifests, required, request.generation, current);
    if (fonts === SUPERSEDED) return;
    const summary = JSON.parse(
      engine.compute(
        request.revision,
        frame.frameId,
        frame.width,
        frame.height,
        digest,
      ),
    );
    return this.show(engine, manifests, request, frame, summary, current);
  }

  /**
   * A stored record staged as `compute` would stage it, after its fonts are loaded. A record
   * the engine refuses is removed and the frame computes (undefined).
   */
  private async restore(
    engine: EngineApi,
    manifests: Manifests,
    request: Sync,
    frame: FrameRequest,
    digest: string,
    stored: StoredRecord,
    current: () => boolean,
  ): Promise<Shown | typeof SUPERSEDED | undefined> {
    try {
      const fonts = await this.fonts(
        engine,
        manifests,
        stored.fonts,
        request.generation,
        current,
        true,
      );
      if (fonts === SUPERSEDED) return SUPERSEDED;
    } catch {
      // The stored font list is not the record (a damaged entry, or a font the network
      // cannot deliver): computing asks the engine which fonts the frame needs and reports
      // a font that stays unavailable, as without a cache.
      return current() ? undefined : SUPERSEDED;
    }
    let summary: EngineSummary;
    try {
      summary = JSON.parse(
        engine.import_record(
          new Uint8Array(stored.bytes),
          request.revision,
          frame.frameId,
          frame.width,
          frame.height,
          digest,
        ),
      );
    } catch {
      this.deps.cache?.rejected(stored);
      return undefined;
    }
    this.deps.cache?.imported(stored);
    const shown = await this.show(engine, manifests, request, frame, summary, current);
    return shown ? { ...shown, restored: true } : SUPERSEDED;
  }

  /**
   * Images of a staged frame, then the commit that shows it. Each image is added as soon as it
   * and every earlier one (in `summary.assets` order, the order missing ones are reported in)
   * have settled; at most `FETCHES_AT_ONCE` images are started and not yet added, so decoded
   * pixels waiting for an earlier image stay bounded. Fetches take the shared request slots
   * as urgent work; decoding runs after the fetch, outside the slot.
   */
  private async show(
    engine: EngineApi,
    manifests: Manifests,
    request: Sync,
    frame: FrameRequest,
    summary: EngineSummary,
    current: () => boolean,
  ): Promise<Shown | undefined> {
    const wanted = new Map<string, { id: string; hash: string }>();
    for (const asset of summary.assets) {
      const key = `${asset.id}:${asset.hash}`;
      if (wanted.has(key) || engine.has_image(asset.id, asset.hash)) continue;
      wanted.set(key, asset);
    }
    const queue = [...wanted.values()];
    // Loads started and not yet awaited, by queue index; an awaited one is dropped so its
    // pixels are not kept once the engine holds them.
    const loads = new Map<number, Promise<Decoded>>();
    let started = 0;
    let settled = 0;
    const start = () => {
      // A newer sync took over: the images not started yet are not fetched.
      while (started < queue.length && started < settled + FETCHES_AT_ONCE && current()) {
        const load = this.image(manifests, queue[started], current);
        load.catch(() => undefined); // awaited in order; not at all after a supersede
        loads.set(started++, load);
      }
    };
    start();
    const added = new Map<string, boolean>();
    const missing: string[] = [];
    for (const asset of summary.assets) {
      const key = `${asset.id}:${asset.hash}`;
      if (!wanted.has(key)) continue; // shown already
      let ok = added.get(key);
      if (ok === undefined) {
        // The first entry of each wanted image comes in `queue` order.
        let image: Decoded | undefined;
        try {
          image = await loads.get(settled);
        } catch {
          image = undefined;
        }
        loads.delete(settled++);
        // A newer sync took over. Its stage may hold the same frame id, so this one does not
        // discard it: the engine keys staged scenes by frame id alone.
        if (!current()) return;
        start();
        try {
          if (!image) throw new Error("unavailable");
          engine.add_image(asset.id, asset.hash, image.data, image.width, image.height);
          ok = true;
        } catch {
          ok = false;
        }
        added.set(key, ok);
      }
      if (!ok) missing.push(`Missing asset: ${assetOf(asset)}`);
    }
    if (!current()) return; // as above: a newer sync may own the staged frame
    // The staged scene is gone only if a layout released the frame meanwhile; never report
    // a frame as shown that the engine does not draw.
    if (!engine.commit(frame.frameId))
      throw new Error("Frame was released before it could be shown.");
    this.shown.set(frame.frameId, { summary, missing });
    this.deps.requestRender();
    return {
      frameId: frame.frameId,
      revision: request.revision,
      summary,
      missing,
    };
  }

  /**
   * Fetched and decoded pixels of one image of the snapshot. The fetch waits for a request
   * slot and is not made if a newer sync took over meanwhile.
   */
  private async image(
    manifests: Manifests,
    asset: { id: string; hash: string },
    current: () => boolean,
  ) {
    const manifest = manifests.assets.find(
      (item) => item.id === assetOf(asset) && item.hash === asset.hash,
    );
    if (!manifest) throw new Error("not in snapshot");
    const fetch = () =>
      current() ? this.deps.fetchBytes(manifest) : Promise.reject(new Error("superseded"));
    const bytes = await this.slots.run(fetch, { urgent: true }).promise;
    // Superseded while fetching: its pixels would be dropped, so they are not decoded.
    if (!current()) throw new Error("superseded");
    return this.deps.decodeImage(bytes, manifest.mediaType);
  }

  /** Writes the records of computed frames, one export per yield, never during a load. */
  private persist(cache: SceneCache) {
    return cache.flush(
      (frame) => {
        try {
          const engine = this.deps.engine();
          const bytes = engine.export_record(frame.frameId, frame.digest);
          return { bytes, fonts: JSON.parse(engine.record_fonts(frame.frameId)) };
        } catch {
          // Released or replaced since: its record is no longer the shown content.
          return undefined;
        }
      },
      async () => {
        await this.deps.yieldTask();
        while (this.loading) await this.idle;
      },
    );
  }
}
