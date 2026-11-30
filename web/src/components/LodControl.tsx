import { useMemo } from "react";
import { LOD_PRESETS, pinnedLodPx, type LodPreset } from "../engine/lodSetting";
import { setLodPreset, useLodPreset } from "../engine/useEngineLod";
import { CustomSelect } from "./CustomSelect";

const OPTIONS = LOD_PRESETS.map(({ value, label, description }) => ({
  value,
  label,
  ...(description ? { description } : {}),
}));

/**
 * Level of detail of the Vello engine (Task 52): how small a group of layers may get on
 * screen before it is drawn as one block. Disabled while `?lodPx=` pins the threshold.
 */
export function LodControl() {
  const preset = useLodPreset();
  const pinned = useMemo(() => pinnedLodPx(location.search) !== undefined, []);
  return (
    <CustomSelect
      label="Level of detail"
      value={preset}
      options={OPTIONS}
      disabled={pinned}
      onChange={(value) => setLodPreset(value as LodPreset)}
    />
  );
}
