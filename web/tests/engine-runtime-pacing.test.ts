import assert from "node:assert/strict";
import test from "node:test";
import { fakeModule, runtime, sync } from "./engine-runtime-support.ts";

test("worker: on a 120 Hz display camera redraws are capped at 60/s; layouts are not", async () => {
  const run = async (maxDrawHz?: number) => {
    const { module, calls } = fakeModule();
    const { handle, flush } = runtime(module);
    await handle({
      type: "attach",
      backend: "webgpu",
      textMode: "outlines",
      ...(maxDrawHz === undefined ? {} : { maxDrawHz }),
    });
    flush(0); // the new surface's first image
    const renders = () => calls.filter((call) => call.startsWith("render")).length;
    const before = renders();
    // A pan: one camera per 120 Hz animation frame for 11 frames.
    for (let k = 1; k <= 11; k++) {
      await handle({ type: "camera", camera: { scale: 1, tx: k, ty: 0, width: 10, height: 10 } });
      flush((k * 1000) / 120);
    }
    const capped = renders() - before;
    // The last camera came on a frame the cap held back: the next frame draws it.
    flush((12 * 1000) / 120);
    const trailing = renders() - before - capped;
    // A layout right after a draw is drawn at once (a page switch), whatever the cap says.
    const beforeLayout = renders();
    await handle({ type: "layout", placements: [], seq: 2 });
    return { capped, trailing, layout: renders() - beforeLayout };
  };
  assert.deepEqual(await run(), { capped: 5, trailing: 1, layout: 1 }, "60/s by default");
  assert.deepEqual(await run(0), { capped: 11, trailing: 0, layout: 1 }, "display: every frame");
});

/**
 * A worker on a 120 Hz display whose last camera was drawn at `CAMERA_DRAWN` (two frames into
 * a pan): until 1/60 s after it, the cap holds another camera back.
 */
const CAMERA_DRAWN = 1000 / 60;
async function drewCamera120(options: Parameters<typeof fakeModule>[0] = {}, backend = "webgpu") {
  let clock = 0;
  const fake = fakeModule({ ...options, onCompute: () => (clock += 1) });
  const rt = runtime(fake.module, true, () => Promise.resolve(), () => clock);
  const at = (time: number) => {
    clock = time;
    rt.flush(time);
  };
  await rt.attach(backend as "webgpu");
  at(0); // the new surface's first image
  for (const k of [1, 2]) {
    await rt.handle({ type: "camera", camera: { scale: 1, tx: k, ty: 0, width: 10, height: 10 } });
    at((k * 1000) / 120); // held at 1/120 s, drawn at 1/60 s
  }
  const renders = () => fake.calls.filter((call) => call.startsWith("render")).length;
  assert.equal(renders(), 2, "the first image and the pan's second camera");
  fake.calls.length = 0;
  clock = CAMERA_DRAWN + 3; // within 8 ms of the camera draw
  return { ...fake, ...rt, at, renders };
}

test("worker: at 120 Hz, urgent draws right after a camera draw are not capped", async () => {
  // Control: a camera here is held back until 1/60 s after the last draw.
  {
    const { handle, at, renders } = await drewCamera120();
    await handle({ type: "camera", camera: { scale: 1, tx: 9, ty: 0, width: 10, height: 10 } });
    at(CAMERA_DRAWN + 1000 / 120);
    assert.equal(renders(), 0, "a camera 1/120 s after the last draw waits");
  }
  // Sync completion (`render(true)` before `synced`).
  {
    const { handle, calls, posted } = await drewCamera120();
    await handle(sync(["a"]));
    assert.deepEqual(calls.filter((call) => /^(compute|render)/.test(call)), [
      "compute:a",
      "render:webgpu",
    ]);
    assert.equal(posted.at(-1)?.type, "synced");
    assert.equal(posted.at(-2)?.type, "drawn", "synced follows the image of its frames");
  }
  // Paced load progress: the first computed frame is drawn before the next one computes.
  {
    const { handle, calls } = await drewCamera120();
    await handle(sync(["a", "b"]));
    assert.deepEqual(calls.filter((call) => /^(compute|render)/.test(call)), [
      "compute:a",
      "render:webgpu", // progress: the pacer says the first frame is due
      "compute:b",
      "render:webgpu", // completion
    ]);
  }
  // A new surface (`drawAttached`) draws a camera that arrived while it attached.
  {
    let open = () => {};
    const gate = new Promise<void>((resolve) => (open = resolve));
    const { handle, calls, posted } = await drewCamera120({ gate }, "webgl2");
    const attached = handle({ type: "attach", backend: "webgpu", textMode: "outlines" });
    await new Promise((resolve) => setTimeout(resolve, 0));
    await handle({ type: "camera", camera: { scale: 1, tx: 9, ty: 0, width: 10, height: 10 } });
    open();
    await attached; // no animation frame runs below
    assert.deepEqual(calls.filter((call) => call.startsWith("render")), ["render:webgpu"]);
    assert.equal((posted.at(-1) as { camera?: { tx: number } }).camera?.tx, 9);
  }
});

test("worker: a camera the cap holds back during a load is drawn before the next frame computes", async () => {
  // Frames compute in 5 ms; the first is drawn at once, and a pan sent right after that draw
  // is within 1/60 s of it. No animation frame runs while the worker computes, so without the
  // wait the pan would be drawn only after frame c (seconds later for a real frame).
  let clock = 0;
  const waits: number[] = [];
  let step = async () => {};
  const { module, calls } = fakeModule({ onCompute: () => (clock += 5) });
  const { handle, attach, flush, posted } = runtime(
    module,
    true,
    async () => {
      await Promise.resolve();
      await step();
    },
    () => clock,
    () => Promise.resolve(),
    async (ms) => {
      waits.push(ms);
      clock += ms;
    },
  );
  await attach("webgpu");
  flush(0);
  // A short pan on a 120 Hz display measures its frame interval.
  for (const k of [1, 2]) {
    await handle({ type: "camera", camera: { scale: 1, tx: 0, ty: k, width: 10, height: 10 } });
    clock = (k * 1000) / 120;
    flush(clock);
  }
  calls.length = 0;
  clock = 100;
  let sent = false;
  step = async () => {
    if (sent || !calls.includes("render:webgpu")) return;
    sent = true;
    await handle({ type: "camera", camera: { scale: 1, tx: 1, ty: 0, width: 10, height: 10 } });
  };
  await handle(sync(["a", "b", "c"]));
  assert.deepEqual(calls.filter((call) => /^(compute|render)/.test(call)), [
    "compute:a",
    "render:webgpu", // the first frame, at t=105
    "compute:b",
    "render:webgpu", // the pan, after waiting out the cap, before frame c computes
    "compute:c",
    "render:webgpu", // completion
  ]);
  // Held at t=110: 1/60 s less the tolerance (a quarter of a 120 Hz frame), less 5 ms since the
  // progress draw (an urgent draw: the budget restarts from it).
  assert.equal(waits.length, 1);
  assert.ok(Math.abs(waits[0] - (1000 / 60 - 1000 / 480 - 5)) < 1e-9, `waited ${waits[0]}`);
  const drawn = posted.filter((m) => m.type === "drawn");
  assert.equal(drawn.at(-2)?.camera?.tx, 1);
});

test("worker: a camera an animation frame drew during the cap wait is not drawn again within its budget", async () => {
  // As above, but an animation frame runs at the end of the wait and draws the held pan; a
  // camera that arrives right after it waits for the cap again instead of being drawn at once.
  let clock = 0;
  const waits: number[] = [];
  let step = async () => {};
  const { module, calls } = fakeModule({ onCompute: () => (clock += 5) });
  const camera = (tx: number) => ({ scale: 1, tx, ty: 0, width: 10, height: 10 });
  const rt = runtime(
    module,
    true,
    async () => {
      await Promise.resolve();
      await step();
    },
    () => clock,
    () => Promise.resolve(),
    async (ms) => {
      waits.push(ms);
      clock += ms;
      if (waits.length > 1) return;
      rt.flush(clock); // draws the held pan
      await rt.handle({ type: "camera", camera: camera(2) });
    },
  );
  const { handle, attach, flush, posted } = rt;
  await attach("webgpu");
  flush(0);
  for (const k of [1, 2]) {
    await handle({ type: "camera", camera: { scale: 1, tx: 0, ty: k, width: 10, height: 10 } });
    clock = (k * 1000) / 120;
    flush(clock);
  }
  calls.length = 0;
  clock = 100;
  let sent = false;
  step = async () => {
    if (sent || !calls.includes("render:webgpu")) return;
    sent = true;
    await handle({ type: "camera", camera: camera(1) });
  };
  await handle(sync(["a", "b", "c", "d"]));
  assert.deepEqual(calls.filter((call) => /^(compute|render)/.test(call)), [
    "compute:a",
    "render:webgpu", // the first frame, at t=105
    "compute:b",
    "render:webgpu", // the pan, by the animation frame at the end of the wait
    "render:webgpu", // the next camera, after a second wait, before frame c computes
    "compute:c",
    "compute:d",
    "render:webgpu", // completion
  ]);
  assert.equal(waits.length, 2);
  // The second wait is one budget: that draw passed a tolerance early and took a budget out.
  assert.ok(Math.abs(waits[1] - 1000 / 60) < 1e-6, `waited ${waits[1]}`);
  const drawn = posted.filter((m) => m.type === "drawn").map((m) => m.camera?.tx);
  assert.deepEqual(drawn.slice(-3), [1, 2, 2]);
});

test("worker: a camera still held after the cap wait waits again before the next frame computes", async () => {
  // While the worker waits, animation frames measure a shorter interval (6 ms), which shrinks
  // the cap's tolerance: at the end of the wait part of the budget is still due. The camera
  // must wait out that rest, not the whole next frame computation.
  let clock = 0;
  const waits: number[] = [];
  let step = async () => {};
  const { module, calls } = fakeModule({ onCompute: () => (clock += 5) });
  const rt = runtime(
    module,
    true,
    async () => {
      await Promise.resolve();
      await step();
    },
    () => clock,
    () => Promise.resolve(),
    async (ms) => {
      if (waits.push(ms) === 1) {
        rt.flush(clock + 0.5); // not measured: the last frame was long ago
        rt.flush(clock + 6.5); // measures 6 ms; the cap still holds the camera
      }
      clock += ms;
    },
  );
  const { handle, attach, flush, posted } = rt;
  await attach("webgpu");
  flush(0);
  calls.length = 0;
  clock = 100;
  let sent = false;
  step = async () => {
    if (sent || !calls.includes("render:webgpu")) return;
    sent = true;
    await handle({ type: "camera", camera: { scale: 1, tx: 1, ty: 0, width: 10, height: 10 } });
  };
  await handle(sync(["a", "b", "c"]));
  assert.deepEqual(calls.filter((call) => /^(compute|render)/.test(call)), [
    "compute:a",
    "render:webgpu", // the first frame, at t=105
    "compute:b",
    "render:webgpu", // the pan, after two waits, before frame c computes
    "compute:c",
    "render:webgpu", // completion
  ]);
  // Held at t=110: 1/60 s less a quarter of the default 60 Hz frame, less 5 ms since the
  // progress draw; then the rest the 6 ms interval's smaller tolerance leaves due.
  assert.equal(waits.length, 2);
  assert.ok(Math.abs(waits[0] - (1000 / 60 - 1000 / 240 - 5)) < 1e-9, `waited ${waits[0]}`);
  assert.ok(Math.abs(waits[1] - (1000 / 240 - 1.5)) < 1e-6, `waited ${waits[1]}`);
  const drawn = posted.filter((m) => m.type === "drawn");
  assert.equal(drawn.at(-2)?.camera?.tx, 1);
});

test("worker: a camera stream that animation frames keep drawing does not stall the load", async () => {
  // During a pan, each cap wait ends with an animation frame that draws the held camera, the
  // next camera arriving right after it, and the timer 1 ms late: the camera is held again
  // each time. The wait must give up after its deadline (one budget and one frame) and let the
  // next frame compute; the animation frames keep drawing the pan meanwhile.
  let clock = 0;
  const waits: number[] = [];
  let step = async () => {};
  let computedC: number | undefined;
  const { module, calls } = fakeModule({
    onCompute: () => {
      clock += 5;
      if (calls.at(-1) === "compute:c") computedC ??= clock - 5;
    },
  });
  const camera = (tx: number) => ({ scale: 1, tx, ty: 0, width: 10, height: 10 });
  const rt = runtime(
    module,
    true,
    async () => {
      await Promise.resolve();
      await step();
    },
    () => clock,
    () => Promise.resolve(),
    async (ms) => {
      clock += ms;
      // A bound on the probe itself: without the deadline the loop would run for the whole
      // stream (here 200 waits).
      if (waits.push(ms) > 200) return;
      rt.flush(clock); // draws the held camera
      await rt.handle({ type: "camera", camera: camera(waits.length + 1) });
      clock += 1;
    },
  );
  const { handle, attach, flush } = rt;
  await attach("webgpu");
  flush(0);
  for (const k of [1, 2]) {
    await handle({ type: "camera", camera: { scale: 1, tx: 0, ty: k, width: 10, height: 10 } });
    clock = (k * 1000) / 120;
    flush(clock);
  }
  calls.length = 0;
  clock = 100;
  let sentAt: number | undefined;
  step = async () => {
    if (sentAt !== undefined || !calls.includes("render:webgpu")) return;
    sentAt = clock;
    await handle({ type: "camera", camera: camera(1) });
  };
  await handle(sync(["a", "b", "c"]));
  assert.ok(sentAt !== undefined && computedC !== undefined);
  // The deadline (one budget and one 120 Hz frame) plus the one wait started before it.
  const bound = 2 * (1000 / 60) + 1000 / 120;
  assert.ok(computedC - sentAt <= bound, `frame c started ${computedC - sentAt} ms later`);
  assert.equal(waits.length, 2);
  assert.ok(calls.filter((call) => call === "render:webgpu").length >= 3, "the pan was drawn");
});

test("worker: effects left out for want of time are drawn by the next frames, and then none is", async () => {
  const { module, calls } = fakeModule({ unfinished: 2 });
  const { attach, posted, flush } = runtime(module);
  await attach("webgl2");
  const renders = () => calls.filter((call) => call.startsWith("render")).length;
  flush();
  assert.equal(renders(), 1);
  for (let frame = 0; frame < 6; frame++) flush();
  assert.equal(renders(), 3, "one more for each draw that was not finished, then the board rests");
  assert.equal(posted.filter((message) => message.type === "drawn").length, 3);
});

test("worker: a collapse threshold from the page reaches the engine once and redraws once", async () => {
  const { module, calls } = fakeModule();
  const { handle, attach, posted, flush } = runtime(module);
  await handle({ type: "lod", collapseBelowPx: 32 }); // before any backend or camera
  await attach("webgpu");
  await handle({ type: "camera", camera: { scale: 1, tx: 0, ty: 0, width: 10, height: 10 } });
  flush();
  calls.length = 0;
  await handle({ type: "lod", collapseBelowPx: 32 });
  flush();
  assert.deepEqual(calls, [], "an unchanged threshold neither reaches the engine nor redraws");
  await handle({ type: "lod", collapseBelowPx: 45 });
  flush();
  flush();
  assert.deepEqual(calls, ["lod:45", "render:webgpu"]);
  calls.length = 0;
  await handle({ type: "lod", collapseBelowPx: Number.NaN });
  flush();
  assert.deepEqual(calls, ["lod:0", "render:webgpu"], "junk reads as off");
  await handle({ type: "status", id: 1 });
  assert.deepEqual((posted.at(-1) as { value: { lod: unknown } }).value.lod, {
    collapseBelowPx: 0,
  });
});

test("worker: a collapse threshold the engine rejected is applied when sent again", async () => {
  const { module, calls, engine } = fakeModule();
  const { handle, attach } = runtime(module);
  await attach("webgpu");
  const setLod = engine.set_lod;
  engine.set_lod = () => {
    throw new Error("set_lod: simulated failure");
  };
  await assert.rejects(handle({ type: "lod", collapseBelowPx: 32 }), /simulated failure/);
  engine.set_lod = setLod;
  calls.length = 0;
  await handle({ type: "lod", collapseBelowPx: 32 });
  assert.deepEqual(calls, ["lod:32"], "the same value is not skipped as already set");
});
