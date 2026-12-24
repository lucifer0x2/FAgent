/**
 * Collapse threshold of the Vello engine (Task 52): a subtree whose on-screen size is below N
 * device px is drawn as one stand-in rect. The engine applies its bands, ramp and 0.5 scale
 * gate to N; this module only picks N on the main thread (workers have no `screen` or
 * `devicePixelRatio`).
 *
 * N follows the screen's device pixels, D = screen width × height × devicePixelRatio²:
 * auto N = clamp(round(sqrt(D / C)), 8, 64), about 20 px at 1920×1080 DPR 1, 32 px at
 * 1440×900 DPR 2 and 54 px at 2560×1440 DPR 2. The viewer's preset scales it; a draw cap
 * above 60/s scales it by sqrt(rate / 60) (√2 at 120: draw cost ∝ 1/N²); `?lodPx=` pins it.
 */

export const LOD_STORAGE_KEY = "fagent.viewer.lod";

export type LodPreset = "detail" | "balanced" | "fast" | "off";

export interface LodPresetInfo {
  value: LodPreset;
  label: string;
  /** Multiplier on the auto N; 0 = always full detail. */
  factor: number;
  description?: string;
}

export const LOD_PRESETS: readonly LodPresetInfo[] = [
  { value: "detail", label: "Detail", factor: 0.5 },
  { value: "balanced", label: "Balanced", factor: 1 },
  { value: "fast", label: "Fast", factor: 2 },
  { value: "off", label: "Off", factor: 0, description: "Full detail; may be slow on large boards" },
];

export const DEFAULT_LOD_PRESET: LodPreset = "balanced";

// Copied into the paint bench (`crates/engine-wasm/examples/paint_bench/compare.rs`);
// `tests/lod-setting.test.ts` checks that the copies match.
/** Device pixels per threshold px² (C); tuned in Task 52 phase 2. */
export const LOD_SCREEN_PIXELS = 5_000;
export const LOD_MIN_PX = 8;
export const LOD_MAX_PX = 64;
/** Largest `?lodPx=` accepted, device px. */
const LOD_PIN_MAX_PX = 4_096;

export interface LodInputs {
  preset: LodPreset;
  /** `screen.width`/`screen.height`, CSS px. */
  screen: { width: number; height: number };
  devicePixelRatio: number;
  /** The session's draw cap (`maxDrawHz` in `drawPacing.ts`); 0 = no cap. */
  maxDrawHz: number;
  /** Page query; `?lodPx=` beats every other source. */
  search?: string;
}

/** Auto N for a screen, device px, before the preset. */
export function autoLodPx(screen: { width: number; height: number }, dpr: number) {
  const ratio = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  const width = Number.isFinite(screen.width) && screen.width > 0 ? screen.width : 0;
  const height = Number.isFinite(screen.height) && screen.height > 0 ? screen.height : 0;
  const pixels = width * height * ratio * ratio;
  return Math.min(LOD_MAX_PX, Math.max(LOD_MIN_PX, Math.round(Math.sqrt(pixels / LOD_SCREEN_PIXELS))));
}

/** `?lodPx=<n>` (device px, 0 = off), or undefined when absent or invalid. */
export function pinnedLodPx(search = ""): number | undefined {
  const value = new URLSearchParams(search).get("lodPx");
  if (!value || !/^\d+(\.\d+)?$/.test(value)) return undefined;
  const px = Number(value);
  return px <= LOD_PIN_MAX_PX ? px : undefined;
}

/** The threshold the engine gets, device px (0 = off). */
export function lodPx({ preset, screen, devicePixelRatio, maxDrawHz, search }: LodInputs) {
  const pinned = pinnedLodPx(search);
  if (pinned !== undefined) return pinned;
  const factor = LOD_PRESETS.find((entry) => entry.value === preset)?.factor ?? 1;
  if (!factor) return 0;
  const rate = maxDrawHz > 60 ? Math.sqrt(maxDrawHz / 60) : 1;
  return Math.round(autoLodPx(screen, devicePixelRatio) * factor * rate);
}

const isPreset = (value: unknown): value is LodPreset =>
  LOD_PRESETS.some((entry) => entry.value === value);

/**
 * The preset this browser chose (one setting for every project). The name is stored, not px,
 * so the default follows the screen when the window moves to another monitor. Unreadable or
 * unknown values read as balanced.
 */
export function readLodPreset(storage?: Pick<Storage, "getItem">): LodPreset {
  try {
    const value = (storage ?? globalThis.localStorage)?.getItem(LOD_STORAGE_KEY);
    return isPreset(value) ? value : DEFAULT_LOD_PRESET;
  } catch {
    return DEFAULT_LOD_PRESET;
  }
}

/** Remembers `preset`; a storage that throws (private mode, blocked) keeps it for this page. */
export function saveLodPreset(preset: LodPreset, storage?: Pick<Storage, "setItem">) {
  try {
    (storage ?? globalThis.localStorage)?.setItem(LOD_STORAGE_KEY, preset);
  } catch {
    // Not remembered; the page still uses it.
  }
}
