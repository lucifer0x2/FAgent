// Band buckets and text modes of the engine browser benchmarks (engine-bands.mjs, Task 53).
import assert from "node:assert/strict";
import test from "node:test";
import {
  BANDS,
  bandIndex,
  bandStats,
  bucketOf,
  movingSplit,
  TEXT_MODES,
  textMismatch,
  textQuery,
} from "./engine-bands.mjs";

test("bands: one bucket per View::lod band from 2^-6 to 2.83, open-ended below and above", () => {
  const bands = BANDS.filter((b) => b.k !== null);
  assert.deepEqual(
    bands.map((b) => b.k),
    Array.from({ length: 15 }, (_, i) => i - 12),
  );
  for (const band of bands) {
    assert.equal(bucketOf(band.lo), BANDS.indexOf(band), `${band.band} holds its lower edge`);
    assert.equal(bandIndex(band.lo * 1.0001), band.k);
    assert.equal(bandIndex(band.hi * 0.9999), band.k);
  }
  assert.equal(BANDS[bucketOf(0.5)].band, "0.5-0.707");
  assert.equal(BANDS[bucketOf(0.49)].band, "0.354-0.5");
  assert.equal(BANDS[bucketOf(2)].band, "2-2.83", "100% at DPR 2 is its own band");
  assert.equal(BANDS[bucketOf(0.01)].band, "<0.0156");
  assert.equal(BANDS[bucketOf(3)].band, ">=2.83");
  assert.equal(bucketOf(0), -1, "a missing scale is in no band");
});

test("bands: statistics per band, filtered, and the moving/rest split", () => {
  const renders = [
    [10, 5, 0.3, 3, 1, 100, 0, 0, 1],
    [20, 6, 0.3, 4, 1, 120, 0, 0, 1],
    [30, 7, 0.4, 5, 1, 90, 0, 0, 0],
    [99, 7, 0.4, 5, 1, 90, 0, 0, 0],
  ];
  const at = (stats, band) => stats.find((b) => b.band === band);
  const all = bandStats(renders, 0, 50);
  assert.equal(at(all, "0.25-0.354").draws, 2);
  assert.equal(at(all, "0.354-0.5").draws, 1, "outside [from, to) is left out");
  const split = movingSplit(renders, 0, 50);
  assert.equal(at(split.moving, "0.25-0.354").draws, 2);
  assert.equal(at(split.moving, "0.354-0.5").draws, 0);
  assert.equal(at(split.rest, "0.354-0.5").sumP50, 6);
  assert.equal(movingSplit(renders, 25, 100), null, "no draw while moving: no split");
});

test("text modes: URL flags and the status each one must report", () => {
  assert.deepEqual(textQuery("outlines"), {});
  assert.deepEqual(textQuery("atlas"), { glyphAtlas: "1" });
  assert.deepEqual(textQuery("bars"), { engineDebug: "1", greekBelowPx: "inf" });
  assert.deepEqual(textQuery("glyphrun"), { engineDebug: "1", glyphRun: "1" });
  assert.deepEqual(textQuery("fAtlasSnap"), {
    engineDebug: "1",
    glyphAtlas: "1",
    textLod: '{"whileMoving":true,"atlasPpemStep":0.125}',
  });
  const plain = { textMode: "outlines", greekBelowPx: null, textLod: null };
  assert.equal(textMismatch("outlines", plain), null);
  assert.equal(textMismatch("bars", { ...plain, greekBelowPx: Infinity }), null);
  assert.match(textMismatch("c8band", plain), /textLod null/);
  // The engine echoes its effective policy: defaults may be filled in.
  const echoed = { small: "bars", large: "outlines", belowPx: 8, band: true, whileMoving: false };
  assert.equal(textMismatch("c8band", { ...plain, textLod: echoed }), null);
  assert.match(textMismatch("c6band", { ...plain, textLod: echoed }), /want/);
  assert.match(textMismatch("outlines", { ...plain, textLod: echoed }), /want null/);
  for (const name of Object.keys(TEXT_MODES)) assert.ok(textQuery(name));
});
