import type { WorkerMessage } from "./protocol.ts";

/**
 * Pacing of the board redraws a frame load triggers. Every draw encodes the whole board
 * (~16 ms for ~230 frames at Fit), so drawing after each committed frame cost more than
 * computing the frames. While a sync computes, committed frames are shown together at most
 * once per gap; the gap grows with the last draw time so draws stay a bounded share of the
 * load, and is capped so frames still appear progressively.
 */

/** Shortest gap between two progress draws, ms. */
export const PROGRESS_DRAW_MIN_MS = 100;
/** Longest gap between two progress draws, ms (commit → pixels stays below this + one frame). */
export const PROGRESS_DRAW_MAX_MS = 250;
/** Gap as a multiple of the last draw time: progress draws take at most ~1/10 of a load. */
export const PROGRESS_DRAW_FACTOR = 10;

/** Gap before the next progress draw, given how long the last draw took. */
export function progressGap(lastDrawMs: number) {
  return Math.min(
    PROGRESS_DRAW_MAX_MS,
    Math.max(PROGRESS_DRAW_MIN_MS, lastDrawMs * PROGRESS_DRAW_FACTOR),
  );
}

/**
 * Holds the `frame` messages of committed frames until they are shown. The page drops a
 * frame's skeleton when its message arrives, so a message never goes out before an image
 * with the frame's pixels. Only a release changes what the page publishes (and, for frames
 * that hug their content, the board layout it sends back), so camera and layout draws in
 * between show the committed frames without releasing them: otherwise each layout draw
 * would release the next frames, whose heights change the layout again, one draw per frame.
 */
export class FramePacer {
  private held: WorkerMessage[] = [];
  /** Something was released in this sync (before any sync: as if it had been). */
  private released = true;
  /** A computed (not restored) frame was released in this sync. */
  private computedShown = true;
  /** A computed (not restored) frame of this sync is held now. */
  private computedHeld = false;
  /** When the held frames started waiting. */
  private heldAt = -Infinity;
  private releasedAt = -Infinity;
  private drawMs = 0;
  private now: () => number;
  private post: (message: WorkerMessage) => void;

  constructor(now: () => number, post: (message: WorkerMessage) => void) {
    this.now = now;
    this.post = post;
  }

  /**
   * A new sync: its first computed frame is shown without waiting for the gap. Frames
   * restored from the scene cache arrive a few hundred per second, so they wait for the gap
   * (from the first of them) or the end of the sync: a warm load draws once or twice.
   */
  startSync() {
    this.released = false;
    this.computedShown = false;
    this.computedHeld = false;
  }

  hold(message: WorkerMessage) {
    if (!this.held.length) this.heldAt = this.now();
    if (!(message.type === "frame" && message.restored)) this.computedHeld = true;
    this.held.push(message);
  }

  pending() {
    return this.held.length > 0;
  }

  /** Whether a `frame` message for `frameId` still waits for the image that shows it. */
  holds(frameId: string) {
    return this.held.some((message) => message.type === "frame" && message.frameId === frameId);
  }

  /**
   * Held frames should be shown now: the first computed frame of a sync (also after restored
   * frames were released before it), or the gap has passed since the first held frame of the
   * sync, then since the last release.
   */
  due() {
    if (!this.held.length) return false;
    if (this.computedHeld && !this.computedShown) return true;
    const since = this.released ? this.releasedAt : this.heldAt;
    return this.now() - since >= progressGap(this.drawMs);
  }

  /** Duration of the last draw, which sets the gap. */
  drew(ms: number) {
    this.drawMs = ms;
  }

  /** Posts the held messages: their frames are in the image posted next, or already shown. */
  release() {
    if (!this.held.length) return;
    this.released = true;
    this.computedShown ||= this.computedHeld;
    this.computedHeld = false;
    this.releasedAt = this.now();
    for (const message of this.held.splice(0)) this.post(message);
  }
}

/**
 * Cap on camera redraws (Task 52). Draws are tuned for a ~16 ms budget, so on a 120 or 144 Hz
 * display the worker draws 60 times a second on average (`DrawCap`) instead of at every
 * animation frame. Layout redraws are an urgent exception: a page switch must replace the old
 * page at once, so they are not capped. `0` = no cap (`display`: every animation frame).
 */
export const DEFAULT_MAX_DRAW_HZ = 60;
/** Accepted numeric caps, draws per second. */
const MIN_DRAW_HZ = 1;
const MAX_DRAW_HZ = 1000;

/**
 * Build option `VITE_FAGENT_MAX_DRAW_HZ` (`60` default, `120`, `display`), overridden by
 * `?maxDrawHz=`. Returns draws per second, or 0 for `display` (no cap). Unknown values fall
 * back to the next source, then to 60.
 */
export function maxDrawHz(search = globalThis.location?.search ?? "", build?: string): number {
  const query = new URLSearchParams(search).get("maxDrawHz");
  return parseDrawHz(query) ?? parseDrawHz(build) ?? DEFAULT_MAX_DRAW_HZ;
}

function parseDrawHz(value: string | null | undefined): number | undefined {
  if (value === "display") return 0;
  if (!value || !/^\d+(\.\d+)?$/.test(value)) return undefined;
  const hz = Number(value);
  return hz >= MIN_DRAW_HZ && hz <= MAX_DRAW_HZ ? hz : undefined;
}

/** Animation-frame intervals above this are pauses (idle, a hidden page), not a display rate. */
const MAX_FRAME_INTERVAL_MS = 100;
/** Intervals below this are not display frames (two callbacks in one frame, a timer). */
const MIN_FRAME_INTERVAL_MS = 2;
/** Recent intervals kept; the shortest is the display's (dropped frames only lengthen one). */
const FRAME_WINDOW = 16;
/**
 * A capped draw passes when the accumulator is within this fraction of a measured frame interval
 * of the budget (and at most this fraction of the budget). Frame timestamps jitter: with ±0.5 ms
 * per timestamp, two frames at 120 Hz can add up to 1 ms less than 1/60 s, which without the
 * margin would skip to a third frame; a quarter frame (2.1 ms at 120 Hz, 4.2 ms at 60 Hz) also
 * absorbs a busy machine's jitter. The margin only shifts which frame draws: what a draw takes
 * out is always one budget, so the average rate does not change.
 */
const TOLERANCE_FRAMES = 0.25;
/** A frame longer than this many measured intervals is late: the schedule restarts, no catch-up. */
const LATE_FRAMES = 1.5;
/** Float rounding: `allows(time + wait(time))` holds even when the sum rounds down. */
const ROUNDING_MS = 1e-6;

/**
 * Fixed-timestep accumulator for capped (camera) redraws, as in a game loop: the worker still
 * runs every animation frame, each frame adds its elapsed time to the accumulator, and a pending
 * redraw starts only when the accumulator reaches the budget (1000 / maxHz, less a small
 * tolerance); a draw then takes one budget out. The remainder carries over, so the average rate
 * is exactly min(display, maxHz) and the gaps alternate between the two nearest whole numbers of
 * frames (at 144 Hz with the default 60/s: 3, 2, 3, 2, … frames, 60/s).
 *
 * Credit never builds up into a burst: when a draw was already allowed and not taken (nothing
 * pending), after idle, or after a late frame (longer than 1.5 measured intervals), the credit
 * is capped at one budget, so the first draw after idle passes at once and the schedule
 * restarts from it. The accumulator stays within [−budget, budget].
 *
 * A redraw that does not pass stays pending and passes at a later frame (or, while frames
 * compute and no animation frames run, after `wait`), so the last camera of a gesture is always
 * drawn. Urgent draws (a layout, sync completion, a new surface, paced load progress) do not
 * ask, but they count as draws: each restarts the budget (`restart`, the accumulator goes to 0),
 * so the next capped draw waits one budget from it and the cap is not exceeded right after.
 * Taking a budget out instead would hold a camera up to two budgets after a burst of urgent
 * draws (a layout, then the first frame of a load), for no gain.
 */
export class DrawCap {
  private budget: number;
  private intervals: number[] = [];
  private lastFrame = -Infinity;
  /** Accumulated time, ms, as of `last` (the last frame or draw). */
  private acc: number;
  private last = -Infinity;

  /** `maxHz` 0: no cap. */
  constructor(maxHz: number) {
    this.budget = maxHz > 0 ? 1000 / maxHz : 0;
    this.acc = this.budget;
  }

  /** An animation frame at `time` (its timestamp): measures the interval and accumulates. */
  frame(time: number) {
    const delta = time - this.lastFrame;
    this.lastFrame = time;
    if (delta >= MIN_FRAME_INTERVAL_MS && delta <= MAX_FRAME_INTERVAL_MS) {
      this.intervals.push(delta);
      if (this.intervals.length > FRAME_WINDOW) this.intervals.shift();
    }
    this.advance(time);
  }

  /** Early margin for a capped draw, ms (`TOLERANCE_FRAMES`). */
  private tolerance() {
    return TOLERANCE_FRAMES * Math.min(this.interval(), this.budget);
  }

  /** Measured animation-frame interval, ms (60 Hz until frames were seen). */
  interval() {
    return this.intervals.length ? Math.min(...this.intervals) : 1000 / DEFAULT_MAX_DRAW_HZ;
  }

  /** Whether a capped redraw may start at `time`. */
  allows(time: number) {
    if (!this.budget) return true;
    return this.credit(time) >= this.budget - this.tolerance() - ROUNDING_MS;
  }

  /**
   * How long from `time` until a capped redraw may start, ms (0: now). Between two frame
   * computations no animation frame comes, so the runtime waits this long instead.
   */
  wait(time: number) {
    if (this.allows(time)) return 0;
    // Below the threshold no burst cap applies: the credit grows 1:1 from `last`.
    return Math.max(0, this.last + this.budget - this.tolerance() - this.acc - time);
  }

  /**
   * How long frame computation may wait for one held redraw, ms: one budget and one frame
   * interval. A `wait` starts only before this deadline, so the whole hold stays within about
   * two budgets and one frame however often animation frames draw meanwhile.
   */
  maxWait() {
    return this.budget + this.interval();
  }

  /** A capped draw started at `time` (`allows` said yes): takes one budget out. */
  started(time: number) {
    if (!this.budget) return;
    this.advance(time);
    this.acc = Math.min(this.budget, Math.max(-this.budget, this.acc - this.budget));
  }

  /** An urgent (uncapped) draw started at `time`: the next budget counts from it. */
  restart(time: number) {
    if (!this.budget) return;
    this.advance(time);
    this.acc = 0;
  }

  /** The accumulator at `time` (not before `last`), with the burst caps described above. */
  private credit(time: number) {
    const elapsed = time - this.last;
    if (!(elapsed > 0)) return this.acc;
    const credit = this.acc + elapsed;
    const due = this.acc >= this.budget - this.tolerance();
    const late = elapsed > LATE_FRAMES * this.interval();
    return due || late ? Math.min(credit, this.budget) : credit;
  }

  private advance(time: number) {
    if (!this.budget || !(time > this.last)) return;
    this.acc = this.credit(time);
    this.last = time;
  }
}
