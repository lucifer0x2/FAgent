// Per-zoom-band draw statistics and text modes for the engine browser benchmarks (Task 53),
// shared by engine-board.mjs (`--bands`) and engine-lod.mjs. A band is one `View::lod()` band
// (crates/engine-wasm/src/draw.rs): device scales (zoom × devicePixelRatio) with the same
// `k = floor(2 log2 scale)`, i.e. `[2^(k/2), 2^((k+1)/2))`. Bands run from k = -12 (0.0156) to
// k = 2 (2.0–2.83, where 100% at DPR 2 lands); scales below 0.0156 share one bucket and scales
// from 2.83 up another, so every other bucket is exactly one LOD band. Draws come from
// `fagentEngine.status().renders`, whose entries are `[startMs, drawMs, scale, encodeMs,
// submitMs, glyphs, greeked, collapsed, moving]` (worker clock; workerRuntime.ts
// `RenderTiming`; `moving` is 1 while a `whileMoving` text LOD policy is active).

/** Wheel/trackpad event interval measured on a real machine (60 Hz). */
export const EVENT_MS = 1000 / 60;
/** useCanvasTransform.ts: zoom factor exp(-deltaY × speed). */
export const WHEEL_SPEED = 0.0012;

/** `View::lod()` band index of a device scale. */
export const bandIndex = (scale) => Math.floor(2 * Math.log2(scale));
const LOWEST_K = -12;
const HIGHEST_K = 2;
const edge = (k) => 2 ** (k / 2);
const label = (value) => String(Number(value.toPrecision(3)));

/**
 * Buckets in scale order: `k` is the LOD band (null for the two open-ended buckets), `lo`/`hi`
 * its edges (`[lo, hi)`), for reading; membership is decided by `bandIndex`, as in Rust.
 */
export const BANDS = [
  { band: `<${label(edge(LOWEST_K))}`, k: null, lo: 0, hi: edge(LOWEST_K) },
  ...Array.from({ length: HIGHEST_K - LOWEST_K + 1 }, (_, i) => {
    const k = LOWEST_K + i;
    return { band: `${label(edge(k))}-${label(edge(k + 1))}`, k, lo: edge(k), hi: edge(k + 1) };
  }),
  { band: `>=${label(edge(HIGHEST_K + 1))}`, k: null, lo: edge(HIGHEST_K + 1), hi: Infinity },
];

/** Bucket position in BANDS of a device scale; -1 for a missing (0) or invalid scale. */
export function bucketOf(scale) {
  if (!(scale > 0) || !Number.isFinite(scale)) return -1;
  const k = bandIndex(scale);
  if (k < LOWEST_K) return 0;
  if (k > HIGHEST_K) return BANDS.length - 1;
  return k - LOWEST_K + 1;
}

/**
 * Text modes of the band rows, by name: `glyphAtlas` (`?glyphAtlas=1`, the atlas text mode),
 * `glyphRun` (`?engineDebug=1&glyphRun=1`, glifo glyph runs without the atlas), `greekBelowPx`
 * (`?engineDebug=1&greekBelowPx=`) and `textLod` (`?engineDebug=1&textLod=<JSON>`, the Task 53
 * phase 1 policy: `small`, `large`, `belowPx`, `band`, `whileMoving`, `atlasPpemStep`).
 *
 * A name means one policy here and in the native bench (`paint_bench --band --text-variants`,
 * `TEXT_VARIANTS` in crates/engine-wasm/examples/paint_bench/band.rs): every name in both
 * carries the same `textLod` JSON (engine-bands.test.mjs reads band.rs and checks it).
 *
 * | name | policy | native |
 * | --- | --- | --- |
 * | outlines, atlas, glyphrun | no policy; text mode outlines / atlas / glyph-run | full |
 * | bars | `greekBelowPx=inf` | bars |
 * | c6band, c8band | greek below 6 / 8 px at the band scale (C) | same name |
 * | words | word bars below 4 px (D) | same name |
 * | c8words | word bars below 8 px at the band scale (C + D) | same name |
 * | bandGlyphs, linePaths | A1, A2 (outlines text mode only: with a glyph pipeline they draw as outlines) | same name |
 * | atlasSnap, atlasSnap25 | atlas, ppem snapped to 1/8, 1/4 octave (B) | snap125, snap25 (shape only) |
 * | fBars, fWords, fAtlasSnap | gesture-only (F) | none |
 *
 * Native only: c6, c8 (exact-scale decision).
 */
export const TEXT_MODES = {
  outlines: {},
  atlas: { glyphAtlas: true },
  bars: { greekBelowPx: "inf" },
  glyphrun: { glyphRun: true },
  c6band: { textLod: { belowPx: 6, band: true } },
  c8band: { textLod: { belowPx: 8, band: true } },
  words: { textLod: { small: "words" } },
  c8words: { textLod: { small: "words", belowPx: 8, band: true } },
  bandGlyphs: { textLod: { large: "bandGlyphs" } },
  linePaths: { textLod: { large: "linePaths" } },
  atlasSnap: { glyphAtlas: true, textLod: { atlasPpemStep: 0.125 } },
  atlasSnap25: { glyphAtlas: true, textLod: { atlasPpemStep: 0.25 } },
  fBars: { textLod: { whileMoving: true, belowPx: 1e9 } },
  fWords: { textLod: { whileMoving: true, small: "words", belowPx: 1e9 } },
  fAtlasSnap: { glyphAtlas: true, textLod: { whileMoving: true, atlasPpemStep: 0.125 } },
};

/** The text mode names of a comma list; throws on an unknown one. */
export function textModes(list) {
  const names = list.split(",").filter(Boolean);
  for (const name of names)
    if (!TEXT_MODES[name])
      throw new Error(`unknown text mode ${name} (${Object.keys(TEXT_MODES).join(",")})`);
  return names;
}

/** URL query parameters of a text mode (`engineDebug=1` whenever a debug flag is needed). */
export function textQuery(name) {
  const mode = TEXT_MODES[name];
  const debug = mode.glyphRun || mode.greekBelowPx !== undefined || mode.textLod;
  return {
    ...(debug ? { engineDebug: "1" } : {}),
    ...(mode.glyphAtlas ? { glyphAtlas: "1" } : {}),
    ...(mode.glyphRun ? { glyphRun: "1" } : {}),
    ...(mode.greekBelowPx !== undefined ? { greekBelowPx: String(mode.greekBelowPx) } : {}),
    ...(mode.textLod ? { textLod: JSON.stringify(mode.textLod) } : {}),
  };
}

/**
 * Why `status` (fagentEngine.status()) does not draw text mode `name`, or null when it does:
 * text mode, greeking threshold, and every requested policy field echoed by the engine's
 * effective `textLod` (null when the mode sets no policy), and no `textLodError` (a policy the
 * engine refused: the worker then draws without one).
 */
export function textMismatch(name, status) {
  const mode = TEXT_MODES[name];
  const textMode = mode.glyphAtlas ? "atlas" : mode.glyphRun ? "glyph-run" : "outlines";
  const greek = mode.greekBelowPx === "inf" ? Infinity : (mode.greekBelowPx ?? null);
  const lod = status.textLod ?? null;
  const error = status.textLodError ?? null;
  const policy = mode.textLod
    ? lod !== null && Object.entries(mode.textLod).every(([key, value]) => lod[key] === value)
    : lod === null;
  if (status.textMode === textMode && status.greekBelowPx === greek && policy && error === null)
    return null;
  return (
    `text mode ${status.textMode} (want ${textMode}), greek ${status.greekBelowPx} (want ${greek}), ` +
    `textLod ${JSON.stringify(lod)} (want ${JSON.stringify(mode.textLod ?? null)})` +
    (error === null ? "" : `, refused: ${error}`)
  );
}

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
 * Per band, the draws whose start lies in `[from, to)` (worker clock) and pass `filter` (a
 * predicate on the render entry; all by default): count, encode, submit and encode + submit
 * p50/p95 (engine report), worker draw p95 (encode + submit + transferToImageBitmap), glyphs
 * p50/max, greeked p50 and collapsed max. Every band is returned; one without draws has
 * `draws: 0` and null statistics.
 */
export function bandStats(renders, from, to, filter = () => true) {
  const drawn = renders.filter((r) => r[0] >= from && r[0] < to && filter(r));
  return BANDS.map((band, i) => {
    const rows = drawn.filter(([, , scale]) => bucketOf(scale) === i);
    const col = (k) => rows.map((r) => r[k]);
    const sum = rows.map((r) => r[3] + r[4]);
    const glyphs = col(5);
    return {
      band: band.band,
      k: band.k,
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

/** Draws made while a `whileMoving` text policy was active (`moving`, entry index 8). */
export const movingDraw = (render) => render[8] === 1;
/**
 * `{moving, rest}` band statistics when some draw in `[from, to)` was made while moving (a
 * `whileMoving` policy), else null: the split would only repeat `bandStats`.
 */
export function movingSplit(renders, from, to) {
  if (!renders.some((r) => r[0] >= from && r[0] < to && movingDraw(r))) return null;
  return {
    moving: bandStats(renders, from, to, movingDraw),
    rest: bandStats(renders, from, to, (r) => !movingDraw(r)),
  };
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
