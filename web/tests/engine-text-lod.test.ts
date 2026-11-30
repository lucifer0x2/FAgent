// Debug text LOD policy (Task 53 phase 1): the `?engineDebug=1&textLod=` flags, their way to
// the worker's attach, the `whileMoving` rest timer and the `moving` field of each render, and
// a refused policy (reported, drawn without, no backend fallback).
import assert from "node:assert/strict";
import test from "node:test";
import { EngineClient } from "../src/engine/client.ts";
import { rendererChoice } from "../src/engine/flag.ts";
import type { WorkerMessage } from "../src/engine/protocol.ts";
import { MAX_TEXT_REST_MS, MIN_TEXT_REST_MS } from "../src/engine/workerRuntime.ts";
import { fakeModule, kinds, runtime } from "./engine-runtime-support.ts";

const storage = { getItem: () => null };
const choice = (search: string) => rendererChoice(search, storage);

/** Runs `body` with console.warn recorded instead of printed. */
function warnings(body: () => void) {
  const seen: string[] = [];
  const warn = console.warn;
  console.warn = (message: string) => seen.push(message);
  try {
    body();
  } finally {
    console.warn = warn;
  }
  return seen;
}

test("flag: textLod is a JSON object behind engineDebug=1; textRestMs and glyphRun too", () => {
  const policy = encodeURIComponent('{ "small": "words", "belowPx": 8, "band": true }');
  assert.equal(
    choice(`?engineDebug=1&textLod=${policy}`).textLod,
    '{"small":"words","belowPx":8,"band":true}',
    "normalized",
  );
  assert.equal("textLod" in choice(`?textLod=${policy}`), false, "debug only");
  assert.equal("textLod" in choice("?engineDebug=1"), false);
  for (const bad of ["[1]", "null", "8", '"words"', "{oops", "off"]) {
    const seen = warnings(() =>
      assert.equal(
        "textLod" in choice(`?engineDebug=1&textLod=${encodeURIComponent(bad)}`),
        false,
        bad,
      ),
    );
    assert.equal(seen.length, 1, `${bad} is reported`);
  }
  assert.deepEqual(
    warnings(() => choice("?engineDebug=1&textLod=")),
    [],
    "empty means unset",
  );
  assert.equal(choice("?engineDebug=1&textRestMs=250").textRestMs, 250);
  assert.equal(choice("?engineDebug=1&textRestMs=0").textRestMs, 0);
  assert.equal(choice("?textRestMs=250").textRestMs, undefined);
  for (const bad of ["-1", "abc", "Infinity"])
    assert.equal(choice(`?engineDebug=1&textRestMs=${bad}`).textRestMs, undefined, bad);
  assert.equal(choice("?engineDebug=1&glyphRun=1").textMode, "glyph-run");
  assert.equal(choice("?glyphRun=1").textMode, "outlines", "glyph runs are debug only");
  assert.equal(choice("?engineDebug=1&glyphRun=1&glyphAtlas=1").textMode, "atlas");
  // Nothing changes without the flags.
  assert.deepEqual(choice(""), { renderer: "vello", backend: "webgpu", textMode: "outlines" });
});

test("client: the debug text settings that are set go with each attach", () => {
  const posted: unknown[] = [];
  const worker = { postMessage: (message: unknown) => posted.push(message), terminate() {} };
  const client = new EngineClient(() => worker as unknown as Worker);
  client.start("webgpu", "glyph-run", undefined, 60, {
    greekBelowPx: undefined,
    textLod: '{"whileMoving":true}',
    textRestMs: 50,
  });
  client.attach({
    getContext: () => ({ transferFromImageBitmap() {} }),
  } as unknown as HTMLCanvasElement);
  assert.deepEqual(posted.at(-1), {
    type: "attach",
    backend: "webgpu",
    textMode: "glyph-run",
    textLod: '{"whileMoving":true}',
    textRestMs: 50,
  });
});

/**
 * A test clock whose `delay` timers fire only when `advance` passes them; an aborted one is
 * dropped (cleared). `pending(ms)` counts the pending timers of that duration.
 */
function testClock() {
  let now = 0;
  let timers: { at: number; ms: number; resolve: () => void }[] = [];
  return {
    now: () => now,
    delay: (ms: number, signal?: AbortSignal) =>
      new Promise<void>((resolve) => {
        const timer = { at: now + ms, ms, resolve };
        timers.push(timer);
        signal?.addEventListener("abort", () => (timers = timers.filter((t) => t !== timer)));
      }),
    pending: (ms?: number) => timers.filter((t) => ms === undefined || t.ms === ms).length,
    async advance(ms: number) {
      now += ms;
      const due = timers.filter((t) => t.at <= now);
      timers = timers.filter((t) => t.at > now);
      for (const timer of due) timer.resolve();
      await new Promise((resolve) => setImmediate(resolve));
    },
  };
}

type Status = {
  renders: number[][];
  textLod: unknown;
  textCache: unknown;
  textRest: { restMs: number; moving: boolean } | null;
};

async function status(run: ReturnType<typeof runtime>) {
  await run.handle({ type: "status", id: 7 });
  const reply = run.posted.at(-1) as Extract<WorkerMessage, { type: "reply" }>;
  return reply.value as Status;
}

const camera = (tx: number) =>
  ({ type: "camera", camera: { scale: 0.4, tx, ty: 0, width: 100, height: 80 } }) as const;

test("worker: whileMoving marks the gesture, then one redraw at rest after restMs", async () => {
  const { module, calls } = fakeModule();
  const clock = testClock();
  const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
  const policy = '{"whileMoving":true,"belowPx":1000000000}';
  await run.handle({
    type: "attach",
    backend: "webgpu",
    textMode: "outlines",
    textLod: policy,
    textRestMs: 100,
  });
  assert.ok(calls.includes(`text-lod:${policy}`));
  run.flush();
  const moving = () => calls.filter((c) => c.startsWith("moving:"));
  const renders = () => calls.filter((c) => c.startsWith("render")).length;
  assert.deepEqual(moving(), [], "at rest until a camera arrives");

  await run.handle(camera(1));
  run.flush();
  await clock.advance(50);
  await run.handle(camera(2));
  run.flush();
  assert.deepEqual(moving(), ["moving:true"], "once per gesture");
  assert.equal((await status(run)).textRest?.moving, true);
  // 110 ms after the first camera, 60 ms after the last: still moving.
  await clock.advance(60);
  assert.deepEqual(moving(), ["moving:true"]);
  const before = renders();
  run.flush();
  assert.equal(renders(), before, "nothing to draw while moving");
  // 100 ms after the last camera: at rest, and the resting camera is drawn once.
  await clock.advance(40);
  assert.deepEqual(moving(), ["moving:true", "moving:false"]);
  run.flush();
  run.flush();
  assert.equal(renders(), before + 1, "one redraw at rest");

  const value = await status(run);
  assert.deepEqual(
    value.renders.map((r) => r[8]),
    [0, 1, 1, 0],
    "index 8: the first image and the rest redraw at rest, the gesture's draws moving",
  );
  assert.deepEqual(value.textRest, { restMs: 100, moving: false });
  // A new gesture starts moving again.
  await run.handle(camera(3));
  assert.deepEqual(moving(), ["moving:true", "moving:false", "moving:true"]);
});

test("worker: the rest delay defaults to 100 ms", async () => {
  const { module, calls } = fakeModule();
  const clock = testClock();
  const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
  await run.handle({
    type: "attach",
    backend: "webgpu",
    textMode: "outlines",
    textLod: '{"whileMoving":true}',
  });
  run.flush();
  await run.handle(camera(1));
  run.flush();
  await clock.advance(99);
  assert.equal(calls.includes("moving:false"), false);
  await clock.advance(1);
  assert.equal(calls.includes("moving:false"), true);
});

test("worker: without whileMoving (or without a policy) cameras never touch the gesture state", async () => {
  for (const textLod of ['{"belowPx":8,"band":true}', undefined]) {
    const { module, calls } = fakeModule();
    const clock = testClock();
    const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
    await run.handle({
      type: "attach",
      backend: "webgpu",
      textMode: "outlines",
      ...(textLod ? { textLod } : {}),
    });
    assert.equal(calls.some((c) => c.startsWith("text-lod:")), textLod !== undefined);
    run.flush();
    for (let i = 1; i <= 3; i++) {
      await run.handle(camera(i));
      run.flush();
      await clock.advance(200);
    }
    assert.deepEqual(calls.filter((c) => c.startsWith("moving:")), [], String(textLod));
    assert.equal(clock.pending(), 0, "no rest timer");
    const value = await status(run);
    assert.ok(value.renders.length >= 4);
    assert.ok(value.renders.every((r) => r.length === 9 && r[8] === 0));
    assert.equal(value.textRest, null);
  }
});

test("worker: status echoes the engine's textLod and textCache (null when absent)", async () => {
  const textLod = { small: "words", belowPx: 8, band: true };
  const textCache = { entries: 3, bytes: 4096, hits: 10, misses: 3, evictions: 0 };
  const echo = runtime(fakeModule({ frameStatus: JSON.stringify({ textLod, textCache }) }).module);
  await echo.attach("webgpu");
  const value = await status(echo);
  assert.deepEqual([value.textLod, value.textCache], [textLod, textCache]);
  const plain = runtime(fakeModule().module);
  await plain.attach("webgpu");
  const defaults = await status(plain);
  assert.deepEqual([defaults.textLod, defaults.textCache], [null, null]);
});

test("worker: a render keeps its scale at full precision (no band edge crossed by rounding)", async () => {
  const { module, cameras } = fakeModule();
  const run = runtime(module);
  // Just above the √2 band edge 0.35355339…: rounded to 1e-6 it would be 0.353553, below it.
  const scale = Math.SQRT1_2 / 2 + 1e-9;
  assert.ok(Math.round(scale * 1e6) / 1e6 < Math.SQRT1_2 / 2);
  await run.handle({ type: "camera", camera: { scale, tx: 0, ty: 0, width: 10, height: 10 } });
  await run.attach("webgpu");
  run.flush();
  assert.equal(cameras.at(-1)?.[0], scale);
  const value = await status(run);
  assert.equal(value.renders.at(-1)?.[2], scale);
});

test("worker: a policy the engine refuses is reported and drawn without, on the same backend", async () => {
  const error = "textLod: unknown field `restMs`";
  const { module, calls } = fakeModule({ textLodError: error });
  const run = runtime(module);
  let value: Status & { textLodError: string | null; backend?: string } = {} as never;
  const seen = await warningsAsync(async () => {
    await run.handle({
      type: "attach",
      backend: "webgpu",
      textMode: "outlines",
      textLod: '{"whileMoving":true,"restMs":5}',
    });
    run.flush();
    await run.handle(camera(1));
    value = (await status(run)) as typeof value;
  });
  const backends = kinds(run.posted).filter((k) => k.startsWith("backend"));
  assert.deepEqual(backends, ["backend:webgpu"], "no backend-failed cascade");
  assert.ok(calls.includes("text-lod:off"), "the engine draws without a policy");
  assert.deepEqual(calls.filter((c) => c.startsWith("moving:")), [], "no gesture state");
  assert.equal(seen.length, 1);
  assert.match(seen[0], /restMs/);
  assert.equal(value.textLodError, error);
  assert.equal(value.textRest, null);
  // A valid policy reports no error.
  const ok = runtime(fakeModule().module);
  await ok.handle({ type: "attach", backend: "webgpu", textMode: "outlines", textLod: "{}" });
  const fine = (await status(ok)) as typeof value;
  assert.equal(fine.textLodError, null);
});

test("worker: a rest delay under two frames (0 included) is raised to MIN_TEXT_REST_MS", async () => {
  for (const textRestMs of [0, 5, MIN_TEXT_REST_MS - 1]) {
    const { module, calls } = fakeModule();
    const clock = testClock();
    const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
    await run.handle({
      type: "attach",
      backend: "webgpu",
      textMode: "outlines",
      textLod: '{"whileMoving":true}',
      textRestMs,
    });
    run.flush();
    await run.handle(camera(1));
    assert.equal((await status(run)).textRest?.restMs, MIN_TEXT_REST_MS);
    // The gesture's draw happens while moving.
    run.flush();
    await clock.advance(MIN_TEXT_REST_MS - 1);
    assert.equal(calls.includes("moving:false"), false, String(textRestMs));
    const moving = (await status(run)).renders.filter((r) => r[8] === 1);
    assert.equal(moving.length, 1, String(textRestMs));
    await clock.advance(1);
    assert.equal(calls.includes("moving:false"), true, String(textRestMs));
  }
  // Larger delays are kept.
  const run = runtime(fakeModule().module);
  await run.handle({
    type: "attach",
    backend: "webgpu",
    textMode: "outlines",
    textLod: '{"whileMoving":true}',
    textRestMs: 250,
  });
  await run.handle(camera(1));
  assert.equal((await status(run)).textRest?.restMs, 250);
});

test("worker: under a low draw cap the gesture's held draw is drawn moving before the rest", async () => {
  // 5 draws/s: the last camera can wait ~200 ms for its draw, longer than MIN_TEXT_REST_MS.
  const { module, calls } = fakeModule();
  const clock = testClock();
  const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
  await run.handle({
    type: "attach",
    backend: "webgpu",
    textMode: "outlines",
    maxDrawHz: 5,
    textLod: '{"whileMoving":true}',
    textRestMs: 0,
  });
  run.flush(clock.now());
  const frame = async (ms: number) => {
    await clock.advance(ms);
    run.flush(clock.now());
  };
  await frame(300);
  await run.handle(camera(1));
  run.flush(clock.now());
  const moving = async () => (await status(run)).renders.filter((r) => r[8] === 1).length;
  assert.equal(await moving(), 1, "the first camera is drawn at once, moving");
  // The next camera waits for the cap's budget; the rest timer fires meanwhile.
  await run.handle(camera(2));
  await frame(17);
  assert.equal(await moving(), 1, "held by the cap");
  await frame(MIN_TEXT_REST_MS);
  assert.equal(calls.includes("moving:false"), false, "still moving: its draw is pending");
  for (let i = 0; i < 20 && (await moving()) < 2; i++) await frame(17);
  assert.equal(await moving(), 2, "the held camera is drawn moving");
  assert.equal(calls.includes("moving:false"), false);
  // Then the rest delay after that draw ends the gesture, and the rest redraw follows.
  await clock.advance(MIN_TEXT_REST_MS);
  assert.deepEqual(calls.filter((c) => c.startsWith("moving:")), ["moving:true", "moving:false"]);
  const drawn = (await status(run)).renders.length;
  for (let i = 0; i < 20 && (await status(run)).renders.length === drawn; i++) await frame(17);
  const renders = (await status(run)).renders;
  assert.equal(renders.length, drawn + 1);
  assert.equal(renders.at(-1)?.[8], 0, "the rest redraw is at rest");
});

test("worker: each camera cancels the pending rest timer; the delay is at most MAX_TEXT_REST_MS", async () => {
  const { module, calls } = fakeModule();
  const clock = testClock();
  const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
  await run.handle({
    type: "attach",
    backend: "webgpu",
    textMode: "outlines",
    textLod: '{"whileMoving":true}',
    textRestMs: 1e9,
  });
  run.flush();
  for (let i = 1; i <= 5; i++) {
    if (i > 1) await clock.advance(10);
    await run.handle(camera(i));
    run.flush();
  }
  assert.equal((await status(run)).textRest?.restMs, MAX_TEXT_REST_MS, "clamped");
  assert.equal(clock.pending(MAX_TEXT_REST_MS), 1, "one rest timer, the latest");
  await clock.advance(MAX_TEXT_REST_MS - 1);
  assert.equal(calls.includes("moving:false"), false);
  await clock.advance(1);
  assert.deepEqual(calls.filter((c) => c.startsWith("moving:")), ["moving:true", "moving:false"]);
  assert.equal(clock.pending(MAX_TEXT_REST_MS), 0);
});

/** An attach of a policy (and rest delay) on `run`. */
const attachPolicy = (run: ReturnType<typeof runtime>, textLod: string, textRestMs = 100) =>
  run.handle({ type: "attach", backend: "webgpu", textMode: "outlines", textLod, textRestMs });

test("worker: a replacement attach with another policy ends the gesture at rest", async () => {
  for (const next of ['{"belowPx":8,"band":true}', '{"whileMoving":true,"small":"words"}']) {
    const { module, calls } = fakeModule();
    const clock = testClock();
    const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
    const moving = () => calls.filter((c) => c.startsWith("moving:"));
    await attachPolicy(run, '{"whileMoving":true}');
    run.flush();
    await run.handle(camera(1));
    assert.deepEqual(moving(), ["moving:true"]);
    assert.equal(clock.pending(100), 1);
    // The same policy and delay (a fallback re-attach) keep the gesture.
    await attachPolicy(run, '{"whileMoving":true}');
    assert.deepEqual(moving(), ["moving:true"], "kept");
    assert.equal(clock.pending(100), 1);
    // Another policy: the engine is set at rest and the timer cancelled.
    await attachPolicy(run, next);
    assert.deepEqual(moving(), ["moving:true", "moving:false"], next);
    assert.equal(clock.pending(100), 0, next);
    const value = await status(run);
    if (next.includes("whileMoving")) {
      // A new gesture state at rest: the next camera starts moving again.
      assert.deepEqual(value.textRest, { restMs: 100, moving: false });
      await run.handle(camera(2));
      assert.deepEqual(moving(), ["moving:true", "moving:false", "moving:true"]);
    } else {
      assert.equal(value.textRest, null);
      await run.handle(camera(2));
      run.flush();
      await clock.advance(200);
      assert.deepEqual(moving(), ["moving:true", "moving:false"], "cameras leave it alone");
    }
  }
});

test("worker: a refused policy mid-gesture ends the gesture at rest", async () => {
  const options: { textLodError?: string } = {};
  const { module, calls } = fakeModule(options);
  const clock = testClock();
  const run = runtime(module, true, undefined, clock.now, undefined, clock.delay);
  await attachPolicy(run, '{"whileMoving":true}');
  run.flush();
  await run.handle(camera(1));
  options.textLodError = "textLod: unknown field `restMs`";
  await warningsAsync(() => attachPolicy(run, '{"whileMoving":true,"restMs":5}'));
  assert.deepEqual(calls.filter((c) => c.startsWith("moving:")), ["moving:true", "moving:false"]);
  assert.equal(clock.pending(100), 0);
  assert.equal((await status(run)).textRest, null);
});

/** `warnings` for an async body. */
async function warningsAsync(body: () => Promise<void>) {
  const seen: string[] = [];
  const warn = console.warn;
  console.warn = (message: string) => seen.push(message);
  try {
    await body();
  } finally {
    console.warn = warn;
  }
  return seen;
}
