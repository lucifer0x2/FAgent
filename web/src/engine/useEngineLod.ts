import { useEffect, useSyncExternalStore } from "react";
import { engineClient } from "./client";
import { lodPx, readLodPreset, saveLodPreset, type LodPreset } from "./lodSetting";

/** The viewer's level-of-detail preset: one value per browser, shared by every view. */
let preset: LodPreset | undefined;
const listeners = new Set<() => void>();
const currentPreset = () => (preset ??= readLodPreset());
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

export function useLodPreset(): LodPreset {
  return useSyncExternalStore(subscribe, currentPreset);
}

export function setLodPreset(next: LodPreset) {
  if (next === currentPreset()) return;
  preset = next;
  saveLodPreset(next);
  for (const listener of listeners) listener();
}

/**
 * Sends the collapse threshold to the engine worker (`lodSetting.ts`), and again whenever the
 * preset, the device pixel ratio (`matchMedia` resolution: zoom, another monitor) or the
 * window size (another monitor) changes. `maxDrawHz`: the session's draw cap.
 */
export function useEngineLod(enabled: boolean, maxDrawHz: number) {
  const chosen = useLodPreset();
  useEffect(() => {
    if (!enabled) return;
    const send = () =>
      engineClient.setLod(
        lodPx({
          preset: chosen,
          screen: { width: screen.width, height: screen.height },
          devicePixelRatio,
          maxDrawHz,
          search: location.search,
        }),
      );
    let media: MediaQueryList | undefined;
    const watch = () => {
      media?.removeEventListener("change", changed);
      // Matches only the current ratio, so a change fires once; then watch the new one.
      media = globalThis.matchMedia?.(`(resolution: ${devicePixelRatio}dppx)`);
      media?.addEventListener("change", changed);
    };
    const changed = () => {
      send();
      watch();
    };
    send();
    watch();
    addEventListener("resize", send);
    return () => {
      media?.removeEventListener("change", changed);
      removeEventListener("resize", send);
    };
  }, [enabled, chosen, maxDrawHz]);
}
