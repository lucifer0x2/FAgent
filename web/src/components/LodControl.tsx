import { useMemo } from "react";
import { LOD_PRESETS, pinnedLodPx, type LodPreset } from "../engine/lodSetting";
import { setLodPreset, useLodPreset } from "../engine/useEngineLod";
import { CustomSelect } from "./CustomSelect";

const LABEL = "Level of detail";

const OPTIONS = LOD_PRESETS.map(({ value, label, description }) => ({
  value,
  label,
  ...(description ? { description } : {}),
}));

/** What the disabled select shows while `?lodPx=` pins the threshold (0 = off). */
const pinnedLabel = (px: number) => (px ? `Pinned: ${px} px` : "Pinned: off");

/**
 * Level of detail of the Vello engine (Task 52): how small a group of layers may get on
 * screen before it is drawn as one block. While `?lodPx=` pins the threshold, the select is
 * disabled and shows the pinned value instead of the stored preset.
 */
export function LodControl() {
  const preset = useLodPreset();
  const pinned = useMemo(() => pinnedLodPx(location.search), []);
  if (pinned !== undefined) {
    const label = pinnedLabel(pinned);
    return (
      <CustomSelect
        label={LABEL}
        title={`${LABEL}: ${label}`}
        value="pinned"
        options={[{ value: "pinned", label }]}
        disabled
        onChange={() => {}}
      />
    );
  }
  const selected = OPTIONS.find((option) => option.value === preset)?.label ?? preset;
  return (
    <CustomSelect
      label={LABEL}
      title={`${LABEL}: ${selected}`}
      value={preset}
      options={OPTIONS}
      onChange={(value) => setLodPreset(value as LodPreset)}
    />
  );
}
