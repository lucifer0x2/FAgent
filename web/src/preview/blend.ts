/** What the entries of a list of fills, and shadows, say about being put on one another. Pure. */
import type { BlendMode, SceneFill, ScenePaint, SceneShadow } from "../../../renderer/types.ts";

export const modeOf = (one: SceneFill | SceneShadow): BlendMode =>
  (typeof one === "object" && "blendMode" in one && one.blendMode) || "normal";

export const blends = (one: SceneFill | SceneShadow) => modeOf(one) !== "normal";

/** The paint of a fill: a color with a mode is an object. */
export const paintOf = (fill: SceneFill): ScenePaint =>
  typeof fill === "object" && fill.type === "solid" ? fill.color : (fill as ScenePaint);

const opaque = (color: string) => /^#(?:.{3}|.{3}f|.{6}|.{6}ff)$/i.test(color);
/** Whether nothing shows through a paint. */
export const hides = (paint: ScenePaint) =>
  typeof paint === "string"
    ? opaque(paint)
    : paint.type !== "image" && paint.stops.every(([, color]) => opaque(color));
