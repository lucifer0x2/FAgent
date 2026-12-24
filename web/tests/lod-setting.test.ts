// Collapse threshold picked on the main thread (web/src/engine/lodSetting.ts, Task 52): the
// screen formula, its clamp, the presets, the draw-rate factor, `?lodPx=` and storage.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  autoLodPx,
  DEFAULT_LOD_PRESET,
  LOD_MAX_PX,
  LOD_MIN_PX,
  LOD_PRESETS,
  LOD_SCREEN_PIXELS,
  LOD_STORAGE_KEY,
  lodPx,
  pinnedLodPx,
  readLodPreset,
  saveLodPreset,
  type LodInputs,
} from "../src/engine/lodSetting.ts";

const inputs = (patch: Partial<LodInputs> = {}): LodInputs => ({
  preset: "balanced",
  screen: { width: 1440, height: 900 },
  devicePixelRatio: 2,
  maxDrawHz: 60,
  search: "",
  ...patch,
});

class MemoryStorage {
  values = new Map<string, string>();
  getItem(key: string) {
    return this.values.get(key) ?? null;
  }
  setItem(key: string, value: string) {
    this.values.set(key, value);
  }
}

const throwing = {
  getItem(): string | null {
    throw new Error("SecurityError");
  },
  setItem() {
    throw new Error("QuotaExceededError");
  },
};

test("auto threshold: round(sqrt(device pixels / 5000)), clamped to 8–64", () => {
  assert.equal(autoLodPx({ width: 1920, height: 1080 }, 1), 20);
  assert.equal(autoLodPx({ width: 1440, height: 900 }, 2), 32);
  assert.equal(autoLodPx({ width: 2560, height: 1440 }, 2), 54);
  assert.equal(autoLodPx({ width: 2880, height: 1800 }, 2), 64, "5K-class screens hit the clamp");
  assert.equal(autoLodPx({ width: 5120, height: 2880 }, 2), LOD_MAX_PX);
  assert.equal(autoLodPx({ width: 320, height: 240 }, 1), LOD_MIN_PX);
  assert.equal(autoLodPx({ width: Number.NaN, height: 0 }, Number.NaN), LOD_MIN_PX, "junk: minimum");
  assert.equal(autoLodPx({ width: 1920, height: 1080 }, 0), 20, "a zero ratio counts as 1");
});

test("presets: detail ×0.5, balanced ×1, fast ×2, off 0", () => {
  assert.deepEqual(
    LOD_PRESETS.map((entry) => entry.value),
    ["detail", "balanced", "fast", "off"],
  );
  assert.equal(DEFAULT_LOD_PRESET, "balanced");
  assert.equal(lodPx(inputs({ preset: "detail" })), 16);
  assert.equal(lodPx(inputs({ preset: "balanced" })), 32);
  assert.equal(lodPx(inputs({ preset: "fast" })), 64);
  assert.equal(lodPx(inputs({ preset: "off" })), 0);
  assert.match(
    LOD_PRESETS.find((entry) => entry.value === "off")!.description ?? "",
    /slow on large boards/,
  );
});

test("a 120/s draw cap multiplies the auto threshold by √2; 60 and display do not", () => {
  assert.equal(lodPx(inputs({ maxDrawHz: 120 })), Math.round(32 * Math.SQRT2));
  assert.equal(lodPx(inputs({ maxDrawHz: 120, preset: "detail" })), Math.round(16 * Math.SQRT2));
  assert.equal(lodPx(inputs({ maxDrawHz: 0 })), 32);
  assert.equal(lodPx(inputs({ maxDrawHz: 120, preset: "off" })), 0);
});

test("?lodPx= pins the threshold over the preset, the screen and the draw rate", () => {
  assert.equal(pinnedLodPx(""), undefined);
  assert.equal(pinnedLodPx("?lodPx=24"), 24);
  assert.equal(pinnedLodPx("?lodPx=12.5"), 12.5);
  assert.equal(pinnedLodPx("?lodPx=0"), 0);
  for (const junk of ["?lodPx=", "?lodPx=-4", "?lodPx=fast", "?lodPx=99999"])
    assert.equal(pinnedLodPx(junk), undefined, junk);
  assert.equal(lodPx(inputs({ search: "?lodPx=24", preset: "off", maxDrawHz: 120 })), 24);
  assert.equal(lodPx(inputs({ search: "?lodPx=0", preset: "fast" })), 0);
  assert.equal(lodPx(inputs({ search: "?lodPx=junk", preset: "fast" })), 64, "invalid: ignored");
});

test("storage keeps the preset name under fagent.viewer.lod; anything else reads as balanced", () => {
  const storage = new MemoryStorage();
  assert.equal(LOD_STORAGE_KEY, "fagent.viewer.lod");
  assert.equal(readLodPreset(storage), "balanced", "nothing stored");
  saveLodPreset("fast", storage);
  assert.deepEqual([...storage.values], [["fagent.viewer.lod", "fast"]], "the name, not px");
  assert.equal(readLodPreset(storage), "fast");
  storage.setItem(LOD_STORAGE_KEY, "48");
  assert.equal(readLodPreset(storage), "balanced", "unknown value");
});

test("storage that throws falls back to balanced and never throws itself", () => {
  assert.equal(readLodPreset(throwing), "balanced");
  assert.doesNotThrow(() => saveLodPreset("detail", throwing));
});

test("the paint bench's copies of the auto-N constants match", () => {
  const source = readFileSync(
    new URL("../../crates/engine-wasm/examples/paint_bench/compare.rs", import.meta.url),
    "utf8",
  );
  const constant = (name: string) => {
    const match = source.match(new RegExp(`^const ${name}: f64 = ([\\d_.]+);`, "m"));
    assert.ok(match, `${name} not found in compare.rs`);
    return Number(match[1].replaceAll("_", ""));
  };
  assert.deepEqual(
    [constant("SCREEN_PIXELS"), constant("MIN_PX"), constant("MAX_PX")],
    [LOD_SCREEN_PIXELS, LOD_MIN_PX, LOD_MAX_PX],
  );
});
