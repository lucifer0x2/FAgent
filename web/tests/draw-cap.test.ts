// Camera/layout draw cap (`DrawCap` and `maxDrawHz` in web/src/engine/drawPacing.ts, Task 52):
// simulated animation frames at 60, 90, 120 and 144 Hz. No real 120 Hz display was available,
// so these simulations are the only check of the high-refresh behaviour.
import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_MAX_DRAW_HZ, DrawCap, maxDrawHz } from "../src/engine/drawPacing.ts";

/** Deterministic timestamp jitter in [-0.1, 0.1] ms (frame timestamps are vsync-aligned). */
function jitter(seed = 1) {
  let state = seed;
  return () => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return (state / 2147483648 - 0.5) * 0.2;
  };
}

interface Run {
  /** Frame times that drew, ms. */
  draws: number[];
  /** Camera sequence each draw showed. */
  shown: number[];
  /** Last camera sequence sent. */
  sent: number;
}

/**
 * Animation frames at `hz` from `start` for `count` frames; a new camera arrives at each
 * frame whose time is in [`from`, `to`). As in the worker, a pending camera draws when the
 * cap allows it, and frames keep coming while one is pending.
 */
function simulate(
  cap: DrawCap,
  hz: number,
  { start = 0, count, from = -Infinity, to = Infinity, noise = () => 0 }: {
    start?: number;
    count: number;
    from?: number;
    to?: number;
    noise?: () => number;
  },
  run: Run = { draws: [], shown: [], sent: 0 },
) {
  let pending = false;
  for (let k = 0; k < count; k++) {
    const time = start + (k * 1000) / hz + noise();
    if (time >= from && time < to) {
      run.sent++;
      pending = true;
    }
    cap.frame(time);
    if (pending && cap.allows(time)) {
      cap.started(time);
      run.draws.push(time);
      run.shown.push(run.sent);
      pending = false;
    }
  }
  return run;
}

test("draw cap: 60 draws/s at 60 and 120 Hz, 45 at 90, 50 at 100, 72 at 144, 55 at 165 Hz", () => {
  // The 90 Hz tie (1.5 frames = 1/60 s) goes against drawing: 45/s, never 90.
  for (const [hz, expected] of [
    [60, 60],
    [90, 45],
    [100, 50],
    [120, 60],
    [144, 72],
    [165, 55],
  ]) {
    for (const noise of [() => 0, jitter(hz)]) {
      const run = simulate(new DrawCap(DEFAULT_MAX_DRAW_HZ), hz, { count: hz, noise });
      assert.equal(run.draws.length, expected, `${hz} Hz`);
    }
  }
});

test("draw cap 120 and display: the nearest whole number of frames; every frame without a cap", () => {
  assert.equal(simulate(new DrawCap(120), 120, { count: 120 }).draws.length, 120);
  assert.equal(simulate(new DrawCap(120), 60, { count: 60 }).draws.length, 60);
  // 1/120 s is 1.2 frames at 144 Hz: rounded to one frame, as 1/60 s (2.4 frames) is to two.
  assert.equal(simulate(new DrawCap(120), 144, { count: 144 }).draws.length, 144);
  assert.equal(simulate(new DrawCap(0), 144, { count: 144 }).draws.length, 144);
});

test("draw cap: the first draw after idle is immediate", () => {
  const cap = new DrawCap(60);
  // A gesture, then 2 s without frames (the worker requests none while nothing is dirty).
  const run = simulate(cap, 120, { count: 60 });
  const next = simulate(cap, 120, { start: 2_500, count: 1 }, { draws: [], shown: [], sent: 0 });
  assert.equal(run.draws[0], 0, "the very first camera draws on its frame");
  assert.deepEqual(next.draws, [2_500], "after idle the first camera draws on its frame");
  // A draw that just missed the cap a moment ago does not delay the next one either: the
  // budget counts from the last draw start, not from the last frame.
  const late = new DrawCap(60);
  late.started(0);
  assert.equal(late.allows(16.7), true);
});

test("draw cap: the last camera of a gesture is always drawn, within one draw interval", () => {
  for (const hz of [60, 90, 120, 144]) {
    // The gesture ends on a frame the cap holds back (an odd frame at 120 Hz).
    const interval = 1000 / hz;
    const to = interval * 7 + interval / 2;
    const run = simulate(new DrawCap(60), hz, { count: hz, to, noise: jitter(hz) });
    assert.equal(run.shown.at(-1), run.sent, `${hz} Hz: the last image shows the last camera`);
    const lastEvent = interval * 7;
    assert.ok(
      run.draws.at(-1)! - lastEvent <= 1000 / 45 + 0.5,
      `${hz} Hz: drawn ${run.draws.at(-1)! - lastEvent} ms after the last camera`,
    );
  }
});

test("draw cap: urgent draws do not ask, but they count as the last draw", () => {
  const cap = new DrawCap(60);
  for (let k = 0; k < 4; k++) cap.frame((k * 1000) / 120);
  cap.started(25);
  // An urgent draw right after (sync completion, a new surface) is the runtime's decision;
  // the next camera then waits a draw interval from it.
  assert.equal(cap.allows(25 + 1000 / 120), false);
  assert.equal(cap.allows(25 + 1000 / 60), true);
});

test("draw cap: a redraw is allowed once its wait is over, whatever the float rounding", () => {
  const cap = new DrawCap(60);
  for (let k = 0; k < 4; k++) cap.frame((k * 1000) / 120);
  for (let start = 0; start < 200; start += 0.37) {
    cap.started(start);
    for (let time = start; time < start + 1000 / 60; time += 0.53) {
      const wait = cap.wait(time);
      assert.ok(cap.allows(time + wait), `drawn at ${start}, waited ${wait} from ${time}`);
    }
  }
});

test("draw cap: the frame interval is measured from consecutive frames only", () => {
  const cap = new DrawCap(60);
  assert.equal(cap.interval(), 1000 / 60, "60 Hz until frames were seen");
  for (let k = 0; k < 10; k++) cap.frame((k * 1000) / 144);
  assert.ok(Math.abs(cap.interval() - 1000 / 144) < 1e-9);
  // A pause and a dropped frame do not change the display's interval.
  cap.frame(5_000);
  cap.frame(5_000 + 2000 / 144);
  assert.ok(Math.abs(cap.interval() - 1000 / 144) < 1e-9);
});

test("maxDrawHz: ?maxDrawHz= beats the build option; display is 0; junk falls through", () => {
  assert.equal(maxDrawHz(""), 60);
  assert.equal(maxDrawHz("", "120"), 120);
  assert.equal(maxDrawHz("", "display"), 0);
  assert.equal(maxDrawHz("?maxDrawHz=display", "120"), 0);
  assert.equal(maxDrawHz("?maxDrawHz=90", "120"), 90);
  assert.equal(maxDrawHz("?maxDrawHz=fast", "120"), 120, "unknown query: the build option");
  assert.equal(maxDrawHz("?maxDrawHz=0", "junk"), 60, "0 and junk: the default");
  assert.equal(maxDrawHz("?maxDrawHz=-5"), 60);
  assert.equal(maxDrawHz("?maxDrawHz=5000"), 60);
});
