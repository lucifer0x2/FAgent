// Per-zoom-band draw statistics for the engine browser benchmarks (Task 53 phase 0), shared by
// engine-board.mjs (`--bands`) and engine-lod.mjs. A band is a range of device scales
// (zoom × devicePixelRatio) between powers of √2, the bands `View::lod()` decides level of
// detail by (crates/engine-wasm/src/draw.rs: `floor(2 log2 scale)`), from below 0.25 up to
// 100% at DPR 2. Draws come from `fagentEngine.status().renders`, whose entries are
// `[startMs, drawMs, scale, encodeMs, submitMs, glyphs, greeked, collapsed]` (worker clock;
// workerRuntime.ts `RenderTiming`).

/** Wheel/trackpad event interval measured on a real machine (60 Hz). */
export const EVENT_MS = 1000 / 60;
/** useCanvasTransform.ts: zoom factor exp(-deltaY × speed). */
export const WHEEL_SPEED = 0.0012;

/** Device-scale bands `[lo, hi)` with √2 edges; the last one also holds its upper edge. */
export const BANDS = [
  { band: "<0.25", lo: 0, hi: 0.25 },
  { band: "0.25-0.354", lo: 0.25, hi: Math.SQRT1_2 / 2 },
  { band: "0.354-0.5", lo: Math.SQRT1_2 / 2, hi: 0.5 },
  { band: "0.5-0.707", lo: 0.5, hi: Math.SQRT1_2 },
  { band: "0.707-1.0", lo: Math.SQRT1_2, hi: 1 },
  { band: "1.0-1.414", lo: 1, hi: Math.SQRT2 },
  { band: "1.414-2.0", lo: Math.SQRT2, hi: 2 },
];

const inBand = (scale, { lo, hi }, last) => scale >= lo && (scale < hi || (last && scale === hi));

const pct = (values, p) => {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return Math.round(sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] * 10) / 10;
};

/** `count` sends, one every EVENT_MS from now (node clock); then the trailing draw settles. */
export async function paced(page, count, send) {
  const start = performance.now();
  for (let i = 0; i < count; i++) {
    const wait = start + i * EVENT_MS - performance.now();
    if (wait > 1) await new Promise((resolve) => setTimeout(resolve, wait));
    await send(i);
  }
  await page.waitForTimeout(500);
}

/**
 * Zoom from `fitZoom` to 100% in `events` equal wheel steps, one every EVENT_MS, at the
 * mouse position (move it first). Returns the wheel delta per event. The page sees a CDP
 * wheel delta divided by the device scale factor (2 in these benchmarks).
 */
export async function pacedZoom(page, fitZoom, events) {
  const deltaY = (2 * Math.log(fitZoom)) / (events * WHEEL_SPEED);
  await paced(page, events, () => page.mouse.wheel(0, deltaY));
  return deltaY;
}

/**
 * Per band, the draws whose start lies in `[from, to)` (worker clock): count, encode, submit
 * and encode + submit p50/p95 (engine report), worker draw p95 (encode + submit +
 * transferToImageBitmap), glyphs p50/max, greeked p50 and collapsed max. Every band is
 * returned; one without draws has `draws: 0` and null statistics.
 */
export function bandStats(renders, from, to) {
  const drawn = renders.filter(([at]) => at >= from && at < to);
  return BANDS.map((band, i) => {
    const rows = drawn.filter(([, , scale]) => inBand(scale, band, i === BANDS.length - 1));
    const col = (k) => rows.map((r) => r[k]);
    const sum = rows.map((r) => r[3] + r[4]);
    const glyphs = col(5);
    return {
      band: band.band,
      draws: rows.length,
      encodeP50: pct(col(3), 0.5),
      encodeP95: pct(col(3), 0.95),
      submitP50: pct(col(4), 0.5),
      submitP95: pct(col(4), 0.95),
      sumP50: pct(sum, 0.5),
      sumP95: pct(sum, 0.95),
      drawP95: pct(col(1), 0.95),
      glyphsP50: pct(glyphs, 0.5),
      glyphsMax: glyphs.length ? Math.max(...glyphs) : null,
      greekedP50: pct(col(6), 0.5),
      collapsedMax: rows.length ? Math.max(...col(7)) : null,
    };
  });
}

/** One line per band that has draws (`indent` before each). */
export function bandLines(stats, indent = "  ") {
  return stats
    .filter((b) => b.draws)
    .map(
      (b) =>
        `${indent}band ${b.band}: ${b.draws} draws, encode p50/p95 ${b.encodeP50}/${b.encodeP95} ms, ` +
        `submit ${b.submitP50}/${b.submitP95} ms, sum ${b.sumP50}/${b.sumP95} ms, draw p95 ${b.drawP95} ms, ` +
        `glyphs p50/max ${b.glyphsP50}/${b.glyphsMax}, greeked p50 ${b.greekedP50}, collapsed max ${b.collapsedMax}`,
    );
}

export function printBands(stats, indent = "  ") {
  for (const line of bandLines(stats, indent)) console.log(line);
}
