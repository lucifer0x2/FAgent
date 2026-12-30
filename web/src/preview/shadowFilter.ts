/** Shadows of glyphs and paths as an SVG filter over what casts them. Pure. */
import type { Bounds, SceneShadow } from "../../../renderer/types.ts";
import { blends, modeOf } from "./blend.ts";
import type { Declarations } from "./paintStyle.ts";
import { hexColor } from "./vectorPaint.ts";
import type { Markup } from "./vectorServer.ts";

export interface ShadowFilter {
  id: string;
  /** First on top. */
  shadows: SceneShadow[];
}

/** What draws the shadows that a node has in some scene. */
export interface ShadowLayers {
  /** Each list of shadows that some scene has, or each shadow where one of them blends. */
  filters: ShadowFilter[];
  /** The most of these that one scene has. */
  layers: number;
}

const same = (a: SceneShadow[], b: SceneShadow[]) => JSON.stringify(a) === JSON.stringify(b);

/** What one filter draws: all shadows, or each alone when one of them blends. Bottom first. */
const layersOf = (shadows: SceneShadow[]) =>
  !shadows.length ? [] : shadows.some(blends) ? shadows.map((s) => [s]).reverse() : [shadows];

/** Adds `shadows`, those of node `key` in one scene. */
export function addShadows(to: ShadowLayers, key: number, shadows: SceneShadow[]) {
  const layers = layersOf(shadows);
  to.layers = Math.max(to.layers, layers.length);
  for (const one of layers)
    if (!to.filters.some((filter) => same(filter.shadows, one)))
      to.filters.push({ id: `oc-shadow-${key}-${to.filters.length}`, shadows: one });
}

/** For each of `layers`, how what casts `shadows` is drawn in it. */
export function shadowDeclarations(
  { filters, layers }: ShadowLayers,
  shadows: SceneShadow[],
): Declarations[] {
  const own = layersOf(shadows);
  return Array.from({ length: layers }, (_, k): Declarations => {
    const filter = own[k] && filters.find((entry) => same(entry.shadows, own[k]));
    if (!filter) return { display: "none" };
    const mode = modeOf(own[k][0]);
    return { display: "inline", filter: `url("#${filter.id}")`, "mix-blend-mode": mode };
  });
}

/** How far from what casts them `shadows` can be seen, px. */
export const shadowReach = (shadows: SceneShadow[]) =>
  Math.max(...shadows.map((s) => Math.max(Math.abs(s.x), Math.abs(s.y)) + 1.5 * s.blur + 1));

/** `area` holds all that can be seen; `unit` is a px in the units of the SVG. */
export function filterMarkup({ id, shadows }: ShadowFilter, area: Bounds, unit = 1): Markup {
  const units = { filterUnits: "userSpaceOnUse", "color-interpolation-filters": "sRGB" };
  return {
    tag: "filter",
    attributes: { id, ...units, ...area },
    children: [
      ...shadows.flatMap((shadow, i) => shadowMarkup(shadow, i, unit)),
      {
        tag: "feMerge",
        attributes: {},
        // The first of the list is on top.
        children: shadows
          .map((_, i): Markup => ({ tag: "feMergeNode", attributes: { in: `s${i}` } }))
          .reverse(),
      },
    ],
  };
}

function shadowMarkup({ x, y, blur, color }: SceneShadow, i: number, unit: number): Markup[] {
  const shape = blur ? `b${i}` : "SourceAlpha";
  const stdDeviation = (blur / 2) * unit;
  return [
    ...(blur
      ? [
          {
            tag: "feGaussianBlur",
            attributes: { in: "SourceAlpha", stdDeviation, result: shape },
          } as const,
        ]
      : []),
    { tag: "feOffset", attributes: { in: shape, dx: x * unit, dy: y * unit, result: `o${i}` } },
    { tag: "feFlood", attributes: { "flood-color": hexColor(color) ?? "#0000", result: `c${i}` } },
    { tag: "feComposite", attributes: { in: `c${i}`, in2: `o${i}`, operator: "in", result: `s${i}` } },
  ];
}
