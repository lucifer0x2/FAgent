// Camera/layout draw cap (`DrawCap` and `maxDrawHz` in web/src/engine/drawPacing.ts, Task 52):
// simulated animation frames at 60, 90, 100, 120, 144 and 165 Hz. No real 120 Hz display was
// available, so these simulations are the only check of the high-refresh behaviour.
import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_MAX_DRAW_HZ, DrawCap, maxDrawHz } from "../src/engine/drawPacing.ts";

const DISPLAYS = [60, 90, 100, 120, 144, 165];

/** Deterministic timestamp jitter in [-0.5, 0.5) ms. */
function jitter(seed = 1) {
  let state = seed;
  return () => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return state / 2147483648 - 0.5;
  };
}

interface Run {
  /** Frame times that drew, ms. */
  draws: number[];
  /** Frame index of each draw. */
  frames: number[];
  /** Camera sequence each draw showed. */
  shown: number[];
  /** Last camera sequence sent. */
  sent: number;
}

/**
 * Animation frames at `hz` from `start` for `count` frames; a new camera arrives at each
 * frame whose time is in [`from`, `to`). As in the worker, a pending camera draws when the
 * cap allows it, and frames keep coming while one is pending. `hitch` delays every frame from
 * `hitch.frame` on by `hitch.ms` (one long frame).
 */
function simulate(
  cap: DrawCap,
  hz: number,
  {
    start = 0,
    count,
    from = -Infinity,
    to = Infinity,
    noise = () => 0,
    hitch,
  }: {
    start?: number;
    count: number;
    from?: number;
    to?: number;
    noise?: () => number;
    hitch?: { frame: number; ms: number };
  },
  run: Run = { draws: [], frames: [], shown: [], sent: 0 },
) {
  let pending = false;
  for (let k = 0; k < count; k++) {
    const late = hitch && k >= hitch.frame ? hitch.ms : 0;
    const time = start + (k * 1000) / hz + late + noise();
    if (time >= from && time < to) {
      run.sent++;
      pending = true;
    }
    cap.frame(time);
    if (pending && cap.allows(time)) {
      cap.started(time);
      run.draws.push(time);
      run.frames.push(k);
      run.shown.push(run.sent);
      pending = false;
    }
  }
  return run;
}

/** Gaps between consecutive draws, in frames. */
function gaps(run: Run) {
  return run.frames.slice(1).map((frame, k) => frame - run.frames[k]);
}

test("draw cap: the average rate is min(display, cap) within 1%, gaps the two nearest frame counts", () => {
  // 3 s of a continuous pan, with and without ±0.5 ms timestamp jitter. Bound asserted: every
  // gap is floor or ceil of the frames per budget (at least one frame), so 120 Hz at the 60/s
  // cap never skips to a 3-frame gap, 60 Hz draws every frame, and 144 Hz alternates 2 and 3.
  for (const maxHz of [60, 120]) {
    for (const hz of DISPLAYS) {
      for (const [name, noise] of [
        ["exact", () => 0],
        ["jitter", jitter(hz + maxHz)],
      ] as const) {
        const label = `${hz} Hz, cap ${maxHz}, ${name}`;
        const run = simulate(new DrawCap(maxHz), hz, { count: 3 * hz, noise });
        const rate = ((run.draws.length - 1) * 1000) / (run.draws.at(-1)! - run.draws[0]);
        const expected = Math.min(hz, maxHz);
        assert.ok(Math.abs(rate - expected) <= expected / 100, `${label}: ${rate}/s`);
        const perDraw = hz / maxHz;
        const g = gaps(run);
        assert.ok(Math.min(...g) >= Math.max(1, Math.floor(perDraw)), `${label}: gaps ${g}`);
        assert.ok(Math.max(...g) <= Math.max(1, Math.ceil(perDraw)), `${label}: gaps ${g}`);
      }
    }
  }
});

test("draw cap: 144 Hz at the default cap alternates 3 and 2 frames per draw", () => {
  // 2.4 frames per budget: every 5 gaps are two of 3 frames and three of 2 (12 frames, 60/s).
  const g = gaps(simulate(new DrawCap(DEFAULT_MAX_DRAW_HZ), 144, { count: 288 }));
  assert.deepEqual(g.slice(0, 10), [3, 2, 2, 3, 2, 3, 2, 2, 3, 2]);
  for (let k = 0; k + 5 <= g.length; k++) {
    const window = g.slice(k, k + 5);
    assert.equal(window.reduce((a, b) => a + b), 12, `gaps ${window}`);
    assert.equal(window.filter((gap) => gap === 3).length, 2, `gaps ${window}`);
  }
});

test("draw cap display: every animation frame", () => {
  for (const hz of DISPLAYS) {
    const run = simulate(new DrawCap(0), hz, { count: hz, noise: jitter(hz) });
    assert.equal(run.draws.length, hz, `${hz} Hz`);
  }
});

test("draw cap: a late frame restarts the schedule instead of bursting", () => {
  // A 30 ms hitch (a slow draw, GC) and a 0.6-frame one at 120 Hz: the frames after it still
  // draw at most every other frame, never on two consecutive frames.
  for (const ms of [30, 0.4 * (1000 / 120), 0.6 * (1000 / 120)]) {
    for (const frame of [11, 12]) {
      const run = simulate(new DrawCap(60), 120, { count: 60, hitch: { frame, ms } });
      const times = run.draws.slice(1).map((time, k) => time - run.draws[k]);
      assert.ok(Math.min(...times) > 1.5 * (1000 / 120), `hitch ${ms} ms at ${frame}: ${times}`);
    }
  }
});

test("draw cap: the first draw after idle is immediate", () => {
  const cap = new DrawCap(60);
  // A gesture, then 2 s without frames (the worker requests none while nothing is dirty).
  const run = simulate(cap, 120, { count: 60 });
  const next = simulate(cap, 120, { start: 2_500, count: 1 });
  assert.equal(run.draws[0], 0, "the very first camera draws on its frame");
  assert.deepEqual(next.draws, [2_500], "after idle the first camera draws on its frame");
  // A short pause (frames stopped after the last draw) is idle once a budget has passed.
  const short = new DrawCap(60);
  short.frame(0);
  short.started(0);
  short.frame(1000 / 120);
  assert.equal(short.allows(1000 / 120), false, "half a budget after a draw");
  assert.equal(short.allows(40), true);
  short.frame(40);
  short.started(40);
  // The pause's extra time does not carry over: no draw on the next frame.
  assert.equal(short.allows(40 + 1000 / 120), false);
});

test("draw cap: unused credit does not burst when a pan starts during running frames", () => {
  // Frames keep running (a load's progress) with no camera; then a pan starts at 500 ms.
  const run = simulate(new DrawCap(60), 120, { count: 120, from: 500 });
  assert.equal(run.frames[0], 60, "the pan's first camera draws on its frame");
  assert.ok(gaps(run).every((gap) => gap === 2), `gaps ${gaps(run)}`);
});

test("draw cap: the last camera of a gesture is always drawn, within one draw interval", () => {
  for (const hz of DISPLAYS) {
    // The gesture ends on a frame the cap holds back (an odd frame at 120 Hz).
    const interval = 1000 / hz;
    const to = interval * 7 + interval / 2;
    const run = simulate(new DrawCap(60), hz, { count: hz, to, noise: jitter(hz) });
    assert.equal(run.shown.at(-1), run.sent, `${hz} Hz: the last image shows the last camera`);
    const lastEvent = interval * 7;
    assert.ok(
      run.draws.at(-1)! - lastEvent <= 1000 / 60 + interval,
      `${hz} Hz: drawn ${run.draws.at(-1)! - lastEvent} ms after the last camera`,
    );
  }
});

test("draw cap: urgent draws do not ask, but each restarts the budget", () => {
  const frames120 = () => {
    const cap = new DrawCap(60);
    for (let k = 0; k < 4; k++) cap.frame((k * 1000) / 120);
    return cap;
  };
  // An urgent draw (sync completion, a new surface) is the runtime's decision; the next
  // camera then waits a budget from it, less the tolerance (a quarter of a 120 Hz frame).
  const tolerance = 1000 / 480;
  const cap = frames120();
  cap.restart(25);
  assert.equal(cap.allows(25 + 1000 / 120), false);
  assert.equal(cap.allows(25 + 1000 / 60 - tolerance - 0.1), false);
  assert.equal(cap.allows(25 + 1000 / 60 - tolerance), true);
  // Right after a capped draw: the budget counts from the urgent draw, not the capped one.
  const after = frames120();
  after.started(25);
  after.restart(30);
  assert.equal(after.allows(25 + 1000 / 60), false);
  assert.equal(after.allows(30 + 1000 / 60), true);
  // Many urgent draws in a row hold a camera back one budget after the last of them.
  for (let k = 0; k < 10; k++) after.restart(30 + k);
  assert.equal(after.allows(39 + 1000 / 60 - tolerance - 0.1), false);
  assert.equal(after.allows(39 + 1000 / 60), true);
  // Displays without a cap ignore them.
  const display = new DrawCap(0);
  display.restart(0);
  assert.equal(display.allows(0), true);
});

test("draw cap: a redraw is allowed once its wait is over, whatever the float rounding", () => {
  const cap = new DrawCap(60);
  for (let k = 0; k < 4; k++) cap.frame((k * 1000) / 120);
  for (let start = 30; start < 230; start += 0.37) {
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
