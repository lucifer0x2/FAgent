import assert from "node:assert/strict";
import test from "node:test";
import type { EngineApi } from "../src/engine/engineApi.ts";
import { FETCHES_AT_ONCE } from "../src/engine/fetchSlots.ts";
import { FontFetches } from "../src/engine/fontFetches.ts";
import { FrameLoader } from "../src/engine/frameLoader.ts";
import type { WorkerMessage } from "../src/engine/protocol.ts";
import type { StoredRecord } from "../src/engine/recordStore.ts";
import type { SceneCache } from "../src/engine/sceneCache.ts";
import type { Snapshot } from "../src/types.ts";

const HASH = "a".repeat(64);
const snapshot = (revision: number): Snapshot =>
  ({
    projectId: "p",
    slug: "p",
    name: "P",
    revision,
    schemaVersion: 1,
    nodes: [],
    tokens: [],
    styles: [],
    assets: [{ id: "img", contentHash: "b".repeat(64), mediaType: "image/png" }],
    fonts: [{ id: "font", family: "F", weight: 400, style: "normal", contentHash: HASH }],
    retention: { oldestCommitRevision: 0, idempotencyPolicy: "bounded" },
    truncated: false,
  }) as unknown as Snapshot;

/**
 * Records engine calls; frames with the same digest at a later revision are reused.
 * `required` names each frame's fonts (default: `font`), `assets` each summary's images
 * (default: `img`); `requested` lists the frames `required_fonts` was asked for.
 */
function fakeEngine(
  digests: Record<string, string>,
  options: { required?: Record<string, string[]>; assets?: string[] } = {},
) {
  const calls: string[] = [];
  const requested: string[] = [];
  const summary = (frameId: string, revision: number) =>
    JSON.stringify({
      frameId,
      revision,
      assets: (options.assets ?? ["img"]).map((id) => ({ id, hash: "b".repeat(64) })),
      diagnostics: [],
    });
  const fonts = new Set<string>();
  const shown = new Map<string, string>();
  const staged = new Map<string, string>();
  const engine = {
    load_snapshot: (json: string) => calls.push(`snapshot:${JSON.parse(json).revision}`),
    frame_keys: (_revision: number, frames: string) =>
      JSON.stringify(
        JSON.parse(frames).map((f: { frameId: string }) => ({
          frameId: f.frameId,
          digest: digests[f.frameId],
        })),
      ),
    reuse: (id: string, digest: string) => shown.get(id) === digest,
    shows: (id: string, digest: string) => shown.get(id) === digest,
    required_fonts: (_revision: number, id: string) => {
      requested.push(id);
      const fonts = options.required?.[id] ?? ["font"];
      return JSON.stringify(fonts.map((font) => ({ id: font, hash: HASH })));
    },
    has_font: (id: string) => fonts.has(id),
    load_font: (id: string) => {
      fonts.add(id);
      calls.push(`font:${id}`);
    },
    compute: (revision: number, id: string, _w: number, _h: number, digest: string) => {
      calls.push(`compute:${id}@${revision}`);
      staged.set(id, digest);
      return summary(id, revision);
    },
    import_record: (_bytes: Uint8Array, revision: number, id: string, _w: number, _h: number, digest: string) => {
      calls.push(`import:${id}`);
      staged.set(id, digest);
      return summary(id, revision);
    },
    has_image: () => false,
    add_image: (id: string) => calls.push(`image:${id}`),
    commit: (id: string) => {
      shown.set(id, staged.get(id)!);
      calls.push(`commit:${id}`);
      return true;
    },
    discard: (id: string) => calls.push(`discard:${id}`),
    // Like the engine: a layout releases every frame it leaves out.
    set_layout: (json: string) => {
      const placed = new Set(JSON.parse(json).map((p: { id: string }) => p.id));
      for (const map of [shown, staged])
        for (const id of map.keys()) if (!placed.has(id)) map.delete(id);
      calls.push("layout");
    },
  };
  return { engine: engine as unknown as EngineApi, calls, requested };
}

function loader(
  engine: EngineApi,
  options: {
    fetch?: (id: string) => Promise<ArrayBuffer>;
    yieldTask?: () => Promise<void>;
    cache?: SceneCache;
  } = {},
) {
  const posted: WorkerMessage[] = [];
  let renders = 0;
  const frames = new FrameLoader({
    engine: () => engine,
    post: (message) => posted.push(message),
    requestRender: () => renders++,
    yieldTask: options.yieldTask ?? (() => Promise.resolve()),
    fetchBytes: (manifest) =>
      options.fetch ? options.fetch(manifest.id) : Promise.resolve(new ArrayBuffer(4)),
    decodeImage: async () => ({ data: new Uint8Array(4), width: 1, height: 1 }),
    cache: options.cache,
  });
  return { frames, posted, renders: () => renders };
}

const sync = (generation: number, revision: number, withSnapshot = true, bypass = false) => ({
  type: "sync" as const,
  generation,
  projectId: "p",
  revision,
  ...(withSnapshot ? { snapshot: snapshot(revision) } : {}),
  frames: [
    { frameId: "a", width: 100, height: 100 },
    { frameId: "b", width: 100, height: 100 },
  ],
  bypass,
});

test("frames compute in order, fonts load once, unchanged frames are reused next revision", async () => {
  const { engine, calls } = fakeEngine({ a: "da", b: "db" });
  const { frames, posted, renders } = loader(engine);
  await frames.sync(sync(1, 3));
  assert.deepEqual(calls, [
    "snapshot:3",
    "font:font",
    "compute:a@3",
    "image:img",
    "commit:a",
    "compute:b@3",
    "image:img",
    "commit:b",
  ]);
  assert.equal(renders(), 2);
  assert.deepEqual(
    posted.map((m) => m.type),
    ["frame", "frame", "synced"],
  );
  calls.length = 0;
  posted.length = 0;
  await frames.sync(sync(2, 4));
  assert.deepEqual(calls, ["snapshot:4"]);
  assert.ok(posted.slice(0, 2).every((m) => m.type === "frame" && m.reused));
  calls.length = 0;
  await frames.sync(sync(3, 4, false, true));
  assert.deepEqual(calls, ["compute:a@4", "image:img", "commit:a", "compute:b@4", "image:img", "commit:b"]);
});

test("a frame that fetched a font yields before it computes, so a camera sent meanwhile is drawn first", async () => {
  const { engine, calls } = fakeEngine({});
  const { frames } = loader(engine, {
    yieldTask: () => {
      calls.push("yield");
      return Promise.resolve();
    },
  });
  await frames.sync(sync(1, 3));
  assert.deepEqual(calls, [
    "snapshot:3",
    "yield",
    "font:font",
    "yield", // after the font fetch, before compute (the runtime draws pending changes here)
    "compute:a@3",
    "image:img",
    "commit:a",
    "yield",
    "compute:b@3", // the font is loaded: no extra yield
    "image:img",
    "commit:b",
  ]);
});

test("an unavailable font fails its frame; an unavailable image is reported missing", async () => {
  const { engine } = fakeEngine({});
  const { frames, posted } = loader(engine, {
    fetch: (id) => (id === "font" ? Promise.reject(new Error("offline")) : Promise.resolve(new ArrayBuffer(1))),
  });
  await frames.sync(sync(1, 3));
  const first = posted[0] as Extract<WorkerMessage, { type: "frame" }>;
  assert.match(first.error!, /^Missing font: font/);
  const { engine: other } = fakeEngine({});
  const images = loader(other, {
    fetch: (id) => (id === "img" ? Promise.reject(new Error("404")) : Promise.resolve(new ArrayBuffer(1))),
  });
  await images.frames.sync(sync(1, 3));
  const shown = images.posted[0] as Extract<WorkerMessage, { type: "frame" }>;
  assert.deepEqual(shown.missing, ["Missing asset: img"]);
  assert.ok(shown.summary);
});

test("a newer sync supersedes the running one between frames", async () => {
  const { engine, calls } = fakeEngine({});
  let release: () => void = () => {};
  let first = true;
  const { frames, posted } = loader(engine, {
    yieldTask: () =>
      first
        ? new Promise<void>((resolve) => {
            first = false;
            release = resolve;
          })
        : Promise.resolve(),
  });
  const running = frames.sync(sync(1, 3));
  await frames.sync(sync(2, 4));
  release();
  await running;
  assert.ok(!calls.some((call) => call.endsWith("@3")), "revision 3 never computes");
  assert.ok(posted.every((m) => "generation" in m && m.generation === 2));
});

test("a reused frame repeats its summary, so a view that never received it drops the skeleton", async () => {
  const { engine } = fakeEngine({ a: "da", b: "db" });
  const { frames, posted } = loader(engine, {
    fetch: (id) => (id === "img" ? Promise.reject(new Error("404")) : Promise.resolve(new ArrayBuffer(1))),
  });
  await frames.sync(sync(1, 3));
  posted.length = 0;
  // Another scope (or a view replaced before it published) asks for the same frames.
  await frames.sync(sync(2, 4));
  const reused = posted.filter((m) => m.type === "frame") as Extract<WorkerMessage, { type: "frame" }>[];
  assert.deepEqual(
    reused.map((m) => [m.frameId, m.reused, m.revision, m.summary?.revision, m.missing]),
    [
      ["a", true, 4, 4, ["Missing asset: img"]],
      ["b", true, 4, 4, ["Missing asset: img"]],
    ],
  );
});

test("a frame the engine could not commit is reported as failed, never as shown", async () => {
  const { engine } = fakeEngine({});
  (engine as unknown as { commit: () => boolean }).commit = () => false;
  const { frames, posted, renders } = loader(engine);
  await frames.sync(sync(1, 3));
  const first = posted[0] as Extract<WorkerMessage, { type: "frame" }>;
  assert.equal(first.summary, undefined);
  assert.match(first.error!, /released/);
  assert.equal(renders(), 0);
});

test("a layout forgets the frames it releases, and another project starts empty", async () => {
  const { engine } = fakeEngine({ a: "da", b: "db" });
  const { frames } = loader(engine);
  const told = () => [...(frames as unknown as { shown: Map<string, unknown> }).shown.keys()];
  const place = (...ids: string[]) =>
    frames.setLayout(ids.map((id) => ({ id, x: 0, y: 0, width: 100, height: 100 })));
  place("a", "b");
  await frames.sync(sync(1, 3));
  assert.deepEqual(told(), ["a", "b"]);
  // Switching to a page without these frames releases them in the engine and here.
  place("c");
  assert.deepEqual(told(), [], "only placed frames are remembered");
  place("a", "b");
  await frames.sync(sync(2, 3, false));
  assert.deepEqual(told(), ["a", "b"], "released frames compute and are remembered again");
  // Another project's snapshot releases every frame of this one.
  await frames.sync({
    ...sync(3, 1),
    projectId: "q",
    snapshot: { ...snapshot(1), projectId: "q" },
    frames: [],
  });
  assert.deepEqual(told(), [], "a project switch forgets the previous project's frames");
});

interface Deferred<T> {
  promise: Promise<T>;
  resolve(value: T): void;
  reject(cause: unknown): void;
}
function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (cause: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const withResources = (revision: number, fonts: string[], assets: string[]): Snapshot =>
  ({
    ...snapshot(revision),
    fonts: fonts.map((id) => ({ id, family: "F", weight: 400, style: "normal", contentHash: HASH })),
    assets: assets.map((id) => ({ id, contentHash: "b".repeat(64), mediaType: "image/png" })),
  }) as unknown as Snapshot;
const syncFrames = (generation: number, revision: number, ids: string[], resources: Snapshot) => ({
  type: "sync" as const,
  generation,
  projectId: "p",
  revision,
  snapshot: resources,
  frames: ids.map((frameId) => ({ frameId, width: 100, height: 100 })),
  bypass: false,
});
/** Lets every pending promise reaction run. */
const settle = () => new Promise((resolve) => setImmediate(resolve));
const frameMessages = (posted: WorkerMessage[]) =>
  posted.filter((m): m is Extract<WorkerMessage, { type: "frame" }> => m.type === "frame");

test("a frame's fonts are fetched at once and loaded in the order required_fonts lists them", async () => {
  const { engine, calls } = fakeEngine({}, { required: { a: ["f1", "f2", "f3"], b: [] }, assets: [] });
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  const { frames } = loader(engine, {
    fetch: (id) => {
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise;
    },
  });
  const running = frames.sync(syncFrames(1, 3, ["a", "b"], withResources(3, ["f1", "f2", "f3"], [])));
  await settle();
  assert.deepEqual([...pending.keys()], ["f1", "f2", "f3"], "every font is in flight before any arrives");
  pending.get("f3")!.resolve(new ArrayBuffer(1));
  pending.get("f2")!.resolve(new ArrayBuffer(1));
  await settle();
  assert.ok(!calls.some((call) => call.startsWith("font:")), "f1 loads first");
  pending.get("f1")!.resolve(new ArrayBuffer(1));
  await running;
  assert.deepEqual(calls.filter((call) => /^(font|compute)/.test(call)), [
    "font:f1",
    "font:f2",
    "font:f3",
    "compute:a@3",
    "compute:b@3",
  ]);
});

test("a frame's images are fetched at once; missing ones keep the summary's order", async () => {
  const assets = ["i1", "i2", "i3", "i4"];
  const { engine, calls } = fakeEngine({}, { required: { a: [] }, assets });
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  const { frames, posted } = loader(engine, {
    fetch: (id) => {
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise;
    },
  });
  const running = frames.sync(syncFrames(1, 3, ["a"], withResources(3, [], assets)));
  await settle();
  assert.deepEqual([...pending.keys()], assets, "every image is in flight before any arrives");
  pending.get("i4")!.reject(new Error("404"));
  pending.get("i3")!.resolve(new ArrayBuffer(1));
  pending.get("i2")!.reject(new Error("404"));
  pending.get("i1")!.resolve(new ArrayBuffer(1));
  await running;
  assert.deepEqual(calls.filter((call) => /^(image|commit)/.test(call)), ["image:i1", "image:i3", "commit:a"]);
  assert.deepEqual(frameMessages(posted)[0].missing, ["Missing asset: i2", "Missing asset: i4"]);
});

test("the lookahead fetches later frames' fonts once, before the first frame computes", async () => {
  const { engine, calls, requested } = fakeEngine(
    {},
    { required: { a: ["fa"], b: ["fb"], c: ["fc", "fa"] }, assets: [] },
  );
  const fetched: string[] = [];
  const { frames, posted } = loader(engine, {
    fetch: async (id) => {
      fetched.push(id);
      calls.push(`fetch:${id}`);
      return new ArrayBuffer(1);
    },
  });
  await frames.sync(syncFrames(1, 3, ["a", "b", "c"], withResources(3, ["fa", "fb", "fc"], [])));
  assert.deepEqual(calls.filter((call) => /^(fetch|compute)/.test(call)).slice(0, 4), [
    "fetch:fa",
    "fetch:fb",
    "fetch:fc",
    "compute:a@3",
  ]);
  assert.deepEqual(fetched, ["fa", "fb", "fc"], "each font is fetched once");
  assert.deepEqual(requested, ["a", "b", "c"], "required_fonts runs once per frame");
  assert.deepEqual(calls.filter((call) => call.startsWith("font:")), ["font:fa", "font:fb", "font:fc"]);
  assert.ok(frameMessages(posted).every((m) => m.summary && !m.error));
});

test("a font that fails to fetch breaks exactly the frames that need it; the lookahead's try does not count", async () => {
  const { engine } = fakeEngine(
    {},
    { required: { a: ["fa"], b: ["bad"], c: ["bad", "fa"], d: ["fd"] }, assets: [] },
  );
  const fetched: string[] = [];
  const { frames, posted } = loader(engine, {
    fetch: async (id) => {
      fetched.push(id);
      if (id === "bad") throw new Error("offline");
      return new ArrayBuffer(1);
    },
  });
  await frames.sync(syncFrames(1, 3, ["a", "b", "c", "d"], withResources(3, ["fa", "bad", "fd"], [])));
  assert.deepEqual(
    frameMessages(posted).map((m) => [m.frameId, m.error ?? "shown"]),
    [
      ["a", "shown"],
      ["b", "Missing font: bad (offline)"],
      ["c", "Missing font: bad"],
      ["d", "shown"],
    ],
  );
  // Once ahead (speculative), once by b's own load; c reuses b's recorded failure.
  assert.equal(fetched.filter((id) => id === "bad").length, 2);
});

test("a lookahead font fetch that fails once is fetched again by the frame's own load", async () => {
  const { engine, calls } = fakeEngine({}, { required: { a: ["fa"], b: ["fb"] }, assets: [] });
  let attempts = 0;
  const { frames, posted } = loader(engine, {
    fetch: async (id) => {
      if (id === "fb" && ++attempts === 1) throw new Error("timeout");
      return new ArrayBuffer(1);
    },
  });
  await frames.sync(syncFrames(1, 3, ["a", "b"], withResources(3, ["fa", "fb"], [])));
  assert.equal(attempts, 2);
  assert.ok(calls.includes("font:fb"));
  assert.deepEqual(
    frameMessages(posted).map((m) => [m.frameId, m.error ?? "shown"]),
    [
      ["a", "shown"],
      ["b", "shown"],
    ],
  );
  assert.deepEqual([...(frames as unknown as { failedFonts: Set<string> }).failedFonts], []);
});

test("a failed fetch an older sync started is retried by the newer sync, with no unhandled rejection", async () => {
  const unhandled: unknown[] = [];
  const onUnhandled = (cause: unknown) => unhandled.push(cause);
  process.on("unhandledRejection", onUnhandled);
  try {
    const { engine, calls } = fakeEngine({}, { assets: [] });
    const attempts: Deferred<ArrayBuffer>[] = [];
    let gate: () => void = () => {};
    let first = true;
    const { frames, posted } = loader(engine, {
      fetch: () => {
        const fetch = deferred<ArrayBuffer>();
        attempts.push(fetch);
        return fetch.promise;
      },
      // The older sync waits in its first yield (as for the backend) with its lookahead fetch out.
      yieldTask: () =>
        first
          ? new Promise<void>((resolve) => {
              first = false;
              gate = resolve;
            })
          : Promise.resolve(),
    });
    const older = frames.sync(sync(1, 3));
    await settle();
    assert.equal(attempts.length, 1, "the older sync fetches ahead");
    const newer = frames.sync(sync(2, 4));
    await settle();
    assert.equal(attempts.length, 1, "the newer sync shares the running fetch");
    attempts[0].reject(new Error("aborted"));
    await settle();
    assert.equal(attempts.length, 2, "the newer sync fetches again once");
    attempts[1].resolve(new ArrayBuffer(1));
    gate();
    await Promise.all([older, newer]);
    await settle();
    assert.deepEqual(calls.filter((call) => /^(font|compute)/.test(call)), [
      "font:font",
      "compute:a@4",
      "compute:b@4",
    ]);
    assert.ok(posted.every((m) => "generation" in m && m.generation === 2));
    assert.ok(frameMessages(posted).every((m) => !m.error));
    assert.deepEqual(unhandled, []);
  } finally {
    process.off("unhandledRejection", onUnhandled);
  }
});

test("a superseded sync never loads the font it awaited; the newer sync loads the shared fetch once", async () => {
  const { engine, calls } = fakeEngine({}, { assets: [] });
  const attempts: Deferred<ArrayBuffer>[] = [];
  const { frames, posted } = loader(engine, {
    fetch: () => {
      const fetch = deferred<ArrayBuffer>();
      attempts.push(fetch);
      return fetch.promise;
    },
  });
  const older = frames.sync(sync(1, 3));
  await settle(); // the older sync's first frame awaits the font
  const newer = frames.sync(sync(2, 4));
  await settle();
  attempts[0].resolve(new ArrayBuffer(1));
  await Promise.all([older, newer]);
  assert.equal(attempts.length, 1, "one fetch");
  assert.deepEqual(calls.filter((call) => /^(font|compute)/.test(call)), [
    "font:font",
    "compute:a@4",
    "compute:b@4",
  ]);
  assert.ok(posted.every((m) => "generation" in m && m.generation === 2));
});

test("frames the scene cache may restore are not asked for their fonts ahead", async () => {
  const { engine, calls, requested } = fakeEngine({ a: "da", b: "db" }, { assets: [] });
  const stored = {
    frameId: "a",
    digest: "da",
    bytes: new ArrayBuffer(1),
    fonts: [{ id: "font", hash: HASH }],
  } as unknown as StoredRecord;
  const cache = {
    lookup: () =>
      new Map([
        ["a", Promise.resolve(stored)],
        ["b", Promise.resolve(undefined)],
      ]),
    imported: () => undefined,
    rejected: () => undefined,
    computed: () => undefined,
    flush: async () => undefined,
  } as unknown as SceneCache;
  const { frames } = loader(engine, { cache });
  await frames.sync(sync(1, 3));
  assert.deepEqual(requested, ["b"], "only the frame that missed the cache, once");
  assert.deepEqual(calls.filter((call) => /^(font|import|compute)/.test(call)), [
    "font:font",
    "import:a",
    "compute:b@3",
  ]);
});

/**
 * Settles the latest started fetch (rejected when `fails`) until `done` resolves; `started`
 * is read live, so fetches that start meanwhile are settled too.
 */
async function resolveAll(
  started: string[] | (() => string[]),
  pending: Map<string, Deferred<ArrayBuffer>>,
  done: Promise<unknown>,
  fails: (id: string) => boolean = () => false,
) {
  let finished = false;
  void done.then(() => (finished = true));
  const settledIds = new Set<string>();
  for (let step = 0; !finished && step < 100; step++) {
    const ids = typeof started === "function" ? started() : started;
    const id = [...ids].reverse().find((id) => !settledIds.has(id));
    if (id) {
      settledIds.add(id);
      if (fails(id)) pending.get(id)!.reject(new Error("404"));
      else pending.get(id)!.resolve(new ArrayBuffer(1));
    }
    await settle();
  }
  assert.ok(finished, "the sync finishes");
}

const fontFetches = (frames: FrameLoader) =>
  (frames as unknown as { fetches: FontFetches }).fetches;

test("at most FETCHES_AT_ONCE font fetches run; the rest start as slots free, loaded in order", async () => {
  const fonts = Array.from({ length: FETCHES_AT_ONCE + 4 }, (_, i) => `f${i}`);
  const { engine, calls } = fakeEngine({}, { required: { a: fonts, b: [] }, assets: [] });
  const started: string[] = [];
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  let running = 0;
  let most = 0;
  const { frames, posted } = loader(engine, {
    fetch: (id) => {
      started.push(id);
      most = Math.max(most, ++running);
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise.finally(() => running--);
    },
  });
  const done = frames.sync(syncFrames(1, 3, ["a", "b"], withResources(3, fonts, [])));
  await settle();
  assert.deepEqual(started, fonts.slice(0, FETCHES_AT_ONCE), "the others wait for a slot");
  // The latest started font arrives first: each frees a slot for the next queued font.
  await resolveAll(started, pending, done);
  await done;
  assert.equal(most, FETCHES_AT_ONCE);
  assert.deepEqual(started, fonts, "each font is fetched once");
  assert.deepEqual(
    calls.filter((call) => /^(font|compute)/.test(call)),
    [...fonts.map((id) => `font:${id}`), "compute:a@3", "compute:b@3"],
  );
  assert.ok(frameMessages(posted).every((m) => !m.error));
});

test("lookahead keeps one slot free; a frame's font fetch takes it, and the next free slot, first", async () => {
  const fetches = new FontFetches();
  const started: string[] = [];
  const pending: Deferred<ArrayBuffer>[] = [];
  const fetch = (manifest: { id: string }) => {
    started.push(manifest.id);
    const next = deferred<ArrayBuffer>();
    pending.push(next);
    return next.promise;
  };
  const manifest = (id: string) => ({ id, hash: HASH, url: `/${id}` });
  fetches.begin(1);
  for (let i = 0; i < FETCHES_AT_ONCE + 2; i++) fetches.get(manifest(`ahead${i}`), 1, fetch);
  assert.equal(started.length, FETCHES_AT_ONCE - 1, "one slot stays free for urgent work");
  const own = fetches.get(manifest("own"), 1, fetch, { urgent: true });
  assert.equal(started.at(-1), "own", "the free slot runs the frame's fetch at once");
  const second = fetches.get(manifest("second"), 1, fetch, { urgent: true });
  assert.equal(started.length, FETCHES_AT_ONCE, "no slot is free");
  assert.equal(fetches.inFlight(), FETCHES_AT_ONCE + 4);
  pending[0].resolve(new ArrayBuffer(1));
  await settle();
  assert.equal(started.at(-1), "second", "the frame's fetch starts before queued lookahead");
  pending.at(-1)!.resolve(new ArrayBuffer(1));
  pending.at(-2)!.resolve(new ArrayBuffer(1));
  await Promise.all([own.promise, second.promise]);
  await settle();
  assert.deepEqual(started.slice(FETCHES_AT_ONCE + 1), [`ahead${FETCHES_AT_ONCE - 1}`]);
  // Idle: queued fetches never start; settled and running ones are released.
  fetches.idle();
  await settle();
  for (const next of pending) next.resolve(new ArrayBuffer(1));
  await settle();
  assert.deepEqual(started.slice(FETCHES_AT_ONCE + 1), [`ahead${FETCHES_AT_ONCE - 1}`]);
  assert.equal(fetches.size(), 0);
});

test("a promoted lookahead fetch leaves the lookahead's share of the slots", async () => {
  const fetches = new FontFetches();
  const started: string[] = [];
  const pending: Deferred<ArrayBuffer>[] = [];
  const fetch = (manifest: { id: string }) => {
    started.push(manifest.id);
    const next = deferred<ArrayBuffer>();
    pending.push(next);
    return next.promise;
  };
  const manifest = (id: string) => ({ id, hash: HASH, url: `/${id}` });
  fetches.begin(1);
  for (let i = 0; i < FETCHES_AT_ONCE; i++) fetches.get(manifest(`ahead${i}`), 1, fetch);
  assert.equal(started.length, FETCHES_AT_ONCE - 1);
  // A frame now needs a running lookahead font: the free slot may take another lookahead one.
  fetches.get(manifest("ahead0"), 1, fetch, { urgent: true });
  assert.deepEqual(started, Array.from({ length: FETCHES_AT_ONCE }, (_, i) => `ahead${i}`));
  for (const next of pending) next.resolve(new ArrayBuffer(1));
  fetches.idle();
  await settle();
  assert.equal(fetches.size(), 0);
});

test("fonts and images share FETCHES_AT_ONCE request slots", async () => {
  const assets = Array.from({ length: FETCHES_AT_ONCE + 1 }, (_, i) => `i${i}`);
  const fonts = Array.from({ length: FETCHES_AT_ONCE + 1 }, (_, i) => `f${i}`);
  const { engine, calls } = fakeEngine({}, { required: { a: [], b: fonts }, assets });
  const started: string[] = [];
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  let running = 0;
  let most = 0;
  const { frames, posted } = loader(engine, {
    // The fake engine names the same images for frame b: its fetches get their own keys.
    fetch: (fetched) => {
      const id = started.includes(fetched) ? `${fetched}:b` : fetched;
      started.push(id);
      most = Math.max(most, ++running);
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise.finally(() => running--);
    },
  });
  const done = frames.sync(syncFrames(1, 3, ["a", "b"], withResources(3, fonts, assets)));
  await settle();
  // Frame b's fonts are fetched ahead in all slots but one; frame a's first image takes it.
  assert.deepEqual(started, [...fonts.slice(0, FETCHES_AT_ONCE - 1), "i0"]);
  await resolveAll(started, pending, done);
  await done;
  assert.equal(most, FETCHES_AT_ONCE);
  assert.deepEqual(
    started.filter((id) => id.startsWith("f")).sort(),
    [...fonts].sort(),
    "each font is fetched once",
  );
  assert.ok(calls.indexOf("commit:a") < calls.indexOf("compute:b@3"));
  assert.ok(frameMessages(posted).every((m) => !m.error && !m.missing?.length));
});

test("a stored record's failed font fetch is refetched once by the frame's own load", async () => {
  const { engine, calls } = fakeEngine({ a: "da" }, { assets: [] });
  const stored = {
    frameId: "a",
    digest: "da",
    bytes: new ArrayBuffer(1),
    fonts: [{ id: "font", hash: HASH }],
  } as unknown as StoredRecord;
  const cache = {
    lookup: () => new Map([["a", Promise.resolve(stored)]]),
    imported: () => undefined,
    rejected: () => undefined,
    computed: () => undefined,
    flush: async () => undefined,
  } as unknown as SceneCache;
  let attempts = 0;
  const { frames, posted } = loader(engine, {
    cache,
    fetch: async () => {
      if (++attempts === 1) throw new Error("timeout");
      return new ArrayBuffer(1);
    },
  });
  await frames.sync(syncFrames(1, 3, ["a"], withResources(3, ["font"], [])));
  assert.equal(attempts, 2);
  assert.deepEqual(calls.filter((call) => /^(font|import|compute)/.test(call)), [
    "font:font",
    "compute:a@3",
  ]);
  assert.deepEqual(frameMessages(posted).map((m) => m.error ?? "shown"), ["shown"]);
  assert.deepEqual([...(frames as unknown as { failedFonts: Set<string> }).failedFonts], []);
});

test("at most FETCHES_AT_ONCE images are fetched and decoded at once; missing ones keep the summary's order", async () => {
  const assets = Array.from({ length: FETCHES_AT_ONCE + 3 }, (_, i) => `i${i}`);
  const { engine, calls } = fakeEngine({}, { required: { a: [] }, assets });
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  const { frames, posted } = loader(engine, {
    fetch: (id) => {
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise;
    },
  });
  const done = frames.sync(syncFrames(1, 3, ["a"], withResources(3, [], assets)));
  await settle();
  assert.deepEqual([...pending.keys()], assets.slice(0, FETCHES_AT_ONCE));
  // The latest started image settles first; odd ones fail.
  let most = 0;
  const settledImages = new Set<string>();
  await resolveAll(() => [...pending.keys()], pending, done, (id) => {
    most = Math.max(most, pending.size - settledImages.size);
    settledImages.add(id);
    return Number(id.slice(1)) % 2 === 1;
  });
  assert.ok(most <= FETCHES_AT_ONCE);
  await done;
  const odd = assets.filter((_, i) => i % 2);
  assert.deepEqual(
    calls.filter((call) => call.startsWith("image:")),
    assets.filter((_, i) => !(i % 2)).map((id) => `image:${id}`),
  );
  assert.deepEqual(frameMessages(posted)[0].missing, odd.map((id) => `Missing asset: ${id}`));
});

test("font fetches still in flight when the loader goes idle are released as they settle", async () => {
  const { engine } = fakeEngine({}, { required: { a: ["fa"], b: ["fb"] }, assets: [] });
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  let gate: () => void = () => {};
  let first = true;
  const { frames } = loader(engine, {
    fetch: (id) => {
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise;
    },
    yieldTask: () =>
      first
        ? new Promise<void>((resolve) => {
            first = false;
            gate = resolve;
          })
        : Promise.resolve(),
  });
  const older = frames.sync(syncFrames(1, 3, ["a", "b"], withResources(3, ["fa", "fb"], [])));
  await settle();
  assert.deepEqual([...pending.keys()], ["fa", "fb"], "the older sync fetches ahead");
  // A newer sync with no frames ends at once: the older one's fetches are no one's now.
  await frames.sync(syncFrames(2, 3, [], withResources(3, ["fa", "fb"], [])));
  gate();
  await older;
  assert.equal(fontFetches(frames).size(), 2, "still in flight");
  pending.get("fa")!.resolve(new ArrayBuffer(1));
  pending.get("fb")!.reject(new Error("offline"));
  await settle();
  assert.equal(fontFetches(frames).size(), 0);
});

test("each image is added once it and the earlier ones settled; at most FETCHES_AT_ONCE wait", async () => {
  const assets = Array.from({ length: FETCHES_AT_ONCE + 3 }, (_, i) => `i${i}`);
  const { engine, calls } = fakeEngine({}, { required: { a: [] }, assets });
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  const { frames, posted } = loader(engine, {
    fetch: (id) => {
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise;
    },
  });
  const images = () => calls.filter((call) => call.startsWith("image:"));
  const done = frames.sync(syncFrames(1, 3, ["a"], withResources(3, [], assets)));
  await settle();
  // i1 settles before i0: it waits, and no image beyond the window starts.
  pending.get("i1")!.resolve(new ArrayBuffer(1));
  await settle();
  assert.deepEqual(images(), []);
  assert.deepEqual([...pending.keys()], assets.slice(0, FETCHES_AT_ONCE));
  pending.get("i0")!.resolve(new ArrayBuffer(1));
  await settle();
  assert.deepEqual(images(), ["image:i0", "image:i1"], "added before the other images settle");
  assert.deepEqual([...pending.keys()], assets.slice(0, FETCHES_AT_ONCE + 2));
  for (const id of assets) {
    for (let tries = 0; !pending.has(id); tries++) {
      assert.ok(tries < 50, `image ${id} never started`);
      await settle();
    }
    pending.get(id)!.resolve(new ArrayBuffer(1));
  }
  await done;
  assert.deepEqual(images(), assets.map((id) => `image:${id}`));
  assert.deepEqual(frameMessages(posted)[0].missing, []);
});

test("a superseded frame adds no image and fetches none of the images not started", async () => {
  const assets = Array.from({ length: FETCHES_AT_ONCE + 2 }, (_, i) => `i${i}`);
  const { engine, calls } = fakeEngine({}, { required: { a: [] }, assets });
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  const { frames } = loader(engine, {
    fetch: (id) => {
      const fetch = deferred<ArrayBuffer>();
      pending.set(id, fetch);
      return fetch.promise;
    },
  });
  const older = frames.sync(syncFrames(1, 3, ["a"], withResources(3, [], assets)));
  await settle();
  pending.get("i1")!.resolve(new ArrayBuffer(1));
  await frames.sync(syncFrames(2, 3, [], withResources(3, [], assets)));
  pending.get("i0")!.resolve(new ArrayBuffer(1));
  await older;
  await settle();
  assert.deepEqual(calls.filter((call) => call.startsWith("image:")), []);
  assert.ok(!calls.includes("discard:a"), "a newer sync may own the staged frame");
  assert.deepEqual([...pending.keys()], assets.slice(0, FETCHES_AT_ONCE));
});

test("an older sync resuming from an image wait keeps the newer sync's stage of the same frame", async () => {
  const { engine, calls } = fakeEngine({ a: "da" }, { required: { a: [] }, assets: ["i0"] });
  const discarded = new Set<string>();
  const api = engine as unknown as Record<string, (...args: never[]) => unknown>;
  const compute = api.compute;
  api.compute = (...args: never[]) => {
    discarded.delete(args[1] as unknown as string);
    return compute(...args);
  };
  api.discard = ((id: string) => discarded.add(id)) as never;
  api.commit = ((id: string) => {
    calls.push(`commit:${id}`);
    return !discarded.has(id);
  }) as never;
  const fetches: Deferred<ArrayBuffer>[] = [];
  const { frames, posted } = loader(engine, {
    fetch: () => {
      const fetch = deferred<ArrayBuffer>();
      fetches.push(fetch);
      return fetch.promise;
    },
  });
  const older = frames.sync(syncFrames(1, 3, ["a"], withResources(3, [], ["i0"])));
  await settle();
  const newer = frames.sync(syncFrames(2, 3, ["a"], withResources(3, [], ["i0"])));
  for (let tries = 0; fetches.length < 2; tries++) {
    assert.ok(tries < 50, "the newer sync never fetched its image");
    await settle();
  }
  fetches[0].resolve(new ArrayBuffer(1));
  await older;
  fetches[1].resolve(new ArrayBuffer(1));
  await newer;
  assert.ok(!discarded.has("a"));
  assert.ok(calls.includes("commit:a"));
  assert.deepEqual(frameMessages(posted).at(-1)?.missing, []);
});

test("a cache read that misses later fetches its frame's fonts during the backend wait", async () => {
  const { engine, calls } = fakeEngine(
    { a: "da", b: "db", c: "dc" },
    { required: { a: ["fa"], b: ["fb"], c: ["fc"] }, assets: [] },
  );
  const reads: Deferred<StoredRecord | undefined>[] = [];
  const miss = () => {
    const read = deferred<StoredRecord | undefined>();
    reads.push(read);
    return read.promise;
  };
  const cache = {
    lookup: (_project: string, wanted: { frameId: string }[]) =>
      new Map(wanted.map((frame) => [frame.frameId, miss()])),
    imported: () => undefined,
    rejected: () => undefined,
    computed: () => undefined,
    flush: async () => undefined,
  } as unknown as SceneCache;
  const started: string[] = [];
  let attach: () => void = () => {};
  let first = true;
  const { frames, posted } = loader(engine, {
    cache,
    fetch: async (id) => {
      started.push(id);
      return new ArrayBuffer(1);
    },
    // The first yield waits for the backend.
    yieldTask: () =>
      first
        ? new Promise<void>((resolve) => {
            first = false;
            attach = resolve;
          })
        : Promise.resolve(),
  });
  const done = frames.sync(syncFrames(1, 3, ["a", "b", "c"], withResources(3, ["fa", "fb", "fc"], [])));
  await settle();
  assert.deepEqual(started, [], "every frame may still be restored");
  // The reads miss while the backend attaches (the first yield).
  for (const read of reads) read.resolve(undefined);
  await settle();
  assert.deepEqual(started, ["fa", "fb", "fc"], "fetched while the backend attaches");
  assert.ok(!calls.some((call) => call.startsWith("compute:")));
  attach();
  await done;
  assert.deepEqual(started, ["fa", "fb", "fc"], "each font is fetched once");
  assert.deepEqual(frameMessages(posted).map((m) => m.error ?? "shown"), ["shown", "shown", "shown"]);
});

test("retries of an older sync's failed font fetches start at once and still load in order", async () => {
  const { engine, calls } = fakeEngine({}, { required: { a: ["f1", "f2"] }, assets: [] });
  const started: string[] = [];
  const pending: Deferred<ArrayBuffer>[] = [];
  let gate: () => void = () => {};
  let first = true;
  const { frames, posted } = loader(engine, {
    fetch: (id) => {
      started.push(id);
      const fetch = deferred<ArrayBuffer>();
      pending.push(fetch);
      return fetch.promise;
    },
    yieldTask: () =>
      first
        ? new Promise<void>((resolve) => {
            first = false;
            gate = resolve;
          })
        : Promise.resolve(),
  });
  const older = frames.sync(syncFrames(1, 3, ["a"], withResources(3, ["f1", "f2"], [])));
  await settle();
  assert.deepEqual(started, ["f1", "f2"], "the older sync fetches ahead");
  // The newer sync's frame shares the older sync's fetches, which then fail.
  const newer = frames.sync(syncFrames(2, 3, ["a"], withResources(3, ["f1", "f2"], [])));
  await settle();
  assert.deepEqual(started, ["f1", "f2"]);
  pending[0].reject(new Error("offline"));
  pending[1].reject(new Error("offline"));
  await settle();
  assert.deepEqual(started, ["f1", "f2", "f1", "f2"], "both retries run at once");
  pending[3].resolve(new ArrayBuffer(1));
  await settle();
  assert.ok(!calls.includes("font:f2"), "loading keeps the required order");
  pending[2].resolve(new ArrayBuffer(1));
  gate();
  await Promise.all([older, newer]);
  assert.deepEqual(
    calls.filter((call) => /^(font|compute)/.test(call)),
    ["font:f1", "font:f2", "compute:a@3"],
  );
  assert.deepEqual(frameMessages(posted).map((m) => m.error ?? "shown"), ["shown"]);
});

test("a superseded sync's queued font fetches start after the newer sync's urgent ones", async () => {
  const fetches = new FontFetches();
  const started: string[] = [];
  const pending = new Map<string, Deferred<ArrayBuffer>>();
  const fetch = (manifest: { id: string }) => {
    started.push(manifest.id);
    const bytes = deferred<ArrayBuffer>();
    pending.set(manifest.id, bytes);
    return bytes.promise;
  };
  const font = (id: string) => ({ id, hash: HASH, url: `/fonts/${id}` });
  fetches.begin(1);
  const older = Array.from({ length: FETCHES_AT_ONCE + 2 }, (_, i) => `old${i}`);
  for (const id of older) fetches.get(font(id), 1, fetch, { urgent: true }).promise.catch(() => undefined);
  assert.deepEqual(started, older.slice(0, FETCHES_AT_ONCE));
  fetches.begin(2);
  // The newer sync shares one queued fetch of the older sync and needs one font of its own.
  const shared = fetches.get(font(older[FETCHES_AT_ONCE + 1]), 2, fetch, { urgent: true });
  fetches.get(font("new"), 2, fetch, { urgent: true });
  pending.get("old0")!.resolve(new ArrayBuffer(1));
  pending.get("old1")!.resolve(new ArrayBuffer(1));
  await settle();
  assert.deepEqual(started.slice(FETCHES_AT_ONCE), [older[FETCHES_AT_ONCE + 1], "new"]);
  assert.equal(shared.generation, 1, "the queued fetch is shared, not started again");
  // The older sync's unneeded fetch never starts once the newer sync ends.
  fetches.idle();
  for (const id of started) pending.get(id)!.resolve(new ArrayBuffer(1));
  await settle();
  assert.ok(!started.includes(older[FETCHES_AT_ONCE]));
});
