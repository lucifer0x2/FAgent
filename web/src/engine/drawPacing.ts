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
 * display the worker draws about 60 times a second (72 at 144 Hz) instead of at every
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
 * Ties go against drawing: on a 90 Hz display one frame plus half a frame is exactly 1/60 s,
 * and timestamp rounding would otherwise pick 90 or 45 draws/s at random. With this margin it
 * is 45.
 */
const TIE_MS = 0.25;
/** Float rounding: `allows(time + wait(time))` holds even when the sum rounds down. */
const ROUNDING_MS = 1e-6;

/**
 * Decides whether a capped (camera) redraw may start: when the time since the last draw
 * *start* plus half the measured animation-frame interval reaches 1000 / maxHz, so the gap is
 * 1000 / maxHz rounded to the nearest whole number of frames, ties against drawing. With the
 * default 60/s that is every frame at 60 Hz (60/s), every other frame at 90 Hz (45/s: the tie
 * goes against drawing, not to 90/s, which is above the cap), 100 Hz (50/s), 120 Hz (60/s) and
 * 144 Hz (72/s), and every third frame at 165 Hz (55/s). The first draw after idle passes at
 * once; a redraw that does not pass stays pending and passes at a later frame (or, while frames
 * compute and no animation frames run, after `wait`), so the last camera of a gesture is
 * always drawn. Urgent draws (a layout, sync completion, a new surface, paced load progress)
 * do not ask, but they count as draws.
 */
export class DrawCap {
  private budget: number;
  private intervals: number[] = [];
  private lastFrame = -Infinity;
  private lastStart = -Infinity;

  /** `maxHz` 0: no cap. */
  constructor(maxHz: number) {
    this.budget = maxHz > 0 ? 1000 / maxHz : 0;
  }

  /** An animation frame at `time` (its timestamp): measures the display's frame interval. */
  frame(time: number) {
    const delta = time - this.lastFrame;
    this.lastFrame = time;
    if (delta < MIN_FRAME_INTERVAL_MS || delta > MAX_FRAME_INTERVAL_MS) return;
    this.intervals.push(delta);
    if (this.intervals.length > FRAME_WINDOW) this.intervals.shift();
  }

  /** Measured animation-frame interval, ms (60 Hz until frames were seen). */
  interval() {
    return this.intervals.length ? Math.min(...this.intervals) : 1000 / DEFAULT_MAX_DRAW_HZ;
  }

  /** Whether a capped redraw may start at `time`. */
  allows(time: number) {
    if (!this.budget) return true;
    return time - this.lastStart + this.interval() / 2 >= this.budget + TIE_MS - ROUNDING_MS;
  }

  /**
   * How long from `time` until a capped redraw may start, ms (0: now). Between two frame
   * computations no animation frame comes, so the runtime waits this long instead.
   */
  wait(time: number) {
    if (this.allows(time)) return 0;
    return Math.max(0, this.budget + TIE_MS - this.interval() / 2 - (time - this.lastStart));
  }

  /** Any draw (capped or urgent) started at `time`. */
  started(time: number) {
    this.lastStart = time;
  }
}
