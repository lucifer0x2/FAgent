/**
 * Fills and shadows of a box that one background and one `box-shadow` cannot show: each is an element
 * of its own, for `mix-blend-mode`, for an opacity, or because CSS cuts it under the box. And what is
 * behind it as `backdrop.ts` has it. Pure.
 *
 * The box itself is no group in CSS, whether it clips or not, so what is in it blends with what is
 * behind it, as on the board. Only a `backdrop-filter` makes it one.
 */
import type {
  BlendMode,
  Scene,
  SceneFill,
  SceneNode,
  SceneShadow,
} from "../../../renderer/types.ts";
import { clampedCorners, corners } from "../../../renderer/corners.ts";
import { adjustOf, adjustUrl } from "./adjust.ts";
import { behind, showsBehind } from "./backdrop.ts";
import { blends, hides, modeOf, paintOf } from "./blend.ts";
import { smoothCorners } from "./cornerShape.ts";
import { backgroundDeclarations, type FindImage } from "./fillStyle.ts";
import type { Declarations } from "./paintStyle.ts";

/** The elements of a box, bottom first in each place. */
export interface BoxLayers<Layer = Declarations> {
  /** Outer shadows, and what shows what is behind the box, under it. */
  below: Layer[];
  /** Fills, in the box under its content. */
  fills: Layer[];
  /** Inset shadows, over its content. */
  above: Layer[];
}

const px = (value: number) => `${Math.round(value * 1000) / 1000}px`;

/** What CSS makes of a corner for a shadow with this spread. */
export const spreadRadius = (r: number, by: number) => {
  if (!r || by <= 0) return Math.max(0, r && r + by);
  return r + by * (r < by ? 1 + (r / by - 1) ** 3 : 1);
};

const fade = (fill: SceneFill) =>
  typeof fill === "object" && fill.type === "image" ? (fill.opacity ?? 1) : 1;
/** Whether an image needs an element for its opacity or its filter. */
const isApart = (fill: SceneFill) => fade(fill) < 1 || !!adjustOf(fill);

/** Which fills are one background, with their modes, and which need elements over that. */
export function splitFills({ fill, extraFills = [] }: SceneNode): {
  background: SceneFill[];
  over: SceneFill[][];
} {
  const all: SceneFill[] = [fill || "transparent", ...extraFills];
  const shown = all.filter((one) => one !== "transparent");
  const first = shown.findIndex((one) => blends(one) || isApart(one));
  if (first < 0) return { background: shown, over: [] };
  // The modes of a background work within it. That is the same over a fill that hides all behind.
  const solid = shown.findIndex((one) => !blends(one) && hides(paintOf(one)));
  const within = (one: SceneFill, i: number) =>
    !isApart(one) && (!blends(one) || (solid >= 0 && solid < i && modeOf(one) !== "plus-lighter"));
  if (shown.every(within)) return { background: shown, over: [] };
  const over: SceneFill[][] = [];
  let plain = false;
  for (const one of shown.slice(first)) {
    const alone = blends(one) || isApart(one);
    if (plain && !alone) over.at(-1)!.push(one);
    else over.push([one]);
    plain = !alone;
  }
  return { background: shown.slice(0, first), over };
}

const filterOf = (fill: SceneFill) => {
  const adjust = adjustOf(fill);
  return adjust ? adjustUrl(adjust) : "none";
};

/** What is behind a bar or a pane is painted over what its shadow has there: no use for `showBehind`. */
const outer = (node: SceneNode) => {
  const own = (node.shadow ?? []).filter((s) => !s.inset);
  return showsBehind(node) ? own.map((s): SceneShadow => ({ ...s, showBehind: undefined })) : own;
};
const inset = ({ shadow = [] }: SceneNode) => shadow.filter((s) => s.inset);
const special = (s: SceneShadow) => blends(s) || !!s.showBehind;

/** Those shadows that the box itself has: all of a kind, or none when one of them needs an element. */
export const plainShadows = (node: SceneNode, isInset: boolean) => {
  const own = isInset ? inset(node) : outer(node);
  return own.some(special) ? [] : own;
};

/** The first of a list of shadows is on top. */
const apart = (own: SceneShadow[]) => (own.some(special) ? [...own].reverse() : []);

export const shadowText = (s: SceneShadow) =>
  `${s.inset ? "inset " : ""}${px(s.x)} ${px(s.y)} ${px(s.blur)} ${px(s.spread)} ${s.color}`;

/** The corners of the box, with `more` around it. */
function outline(node: SceneNode, more = 0): Declarations {
  const own = clampedCorners(node.bounds, node.radius);
  if (!more)
    return {
      "border-radius": corners(node.radius).map(px).join(" "),
      ...smoothCorners(node.bounds, own, node.cornerSmoothing),
    };
  const radii = own.map((r) => spreadRadius(r, more));
  return {
    "border-radius": radii.map(px).join(" "),
    ...smoothCorners(node.bounds, own, node.cornerSmoothing, radii.map((r) => [r, r])),
  };
}

const shown = (mode: BlendMode): Declarations => ({ display: "block", "mix-blend-mode": mode });
/** Of what is behind a box a shadow shows nothing (`backdrop.ts`). */
const opaque: Declarations = { "backdrop-filter": "none", "mask-image": "none" };

function below(node: SceneNode, s: SceneShadow): Declarations {
  if (!s.showBehind)
    return {
      ...shown(modeOf(s)),
      ...opaque,
      inset: "0px",
      "background-color": "transparent",
      filter: "none",
      "box-shadow": shadowText(s),
      ...outline(node),
    };
  const { width, height } = node.bounds;
  if (Math.min(width, height) + 2 * s.spread <= 0) return { display: "none" };
  const sides = [s.y - s.spread, -s.x - s.spread, -s.y - s.spread, s.x - s.spread];
  return {
    ...shown(modeOf(s)),
    ...opaque,
    inset: sides.map(px).join(" "),
    "background-color": s.color,
    filter: s.blur ? `blur(${px(s.blur / 2)})` : "none",
    "box-shadow": "none",
    ...outline(node, s.spread),
  };
}

export function boxLayers(
  node: SceneNode,
  image: FindImage,
  insets: (node: SceneNode) => Declarations,
): BoxLayers {
  if (node.kind === "text" || node.vector) return { below: [], fills: [], above: [] };
  return {
    below: [
      ...apart(outer(node)).map((s) => below(node, s)),
      ...behind(node).map((layer) => ({ ...layer, ...outline(node) })),
    ],
    fills: splitFills(node).over.map((fills) => ({
      ...shown(modeOf(fills[0])),
      opacity: String(fade(fills[0])),
      filter: filterOf(fills[0]),
      ...backgroundDeclarations(fills.map(paintOf), node.bounds, image),
    })),
    above: apart(inset(node)).map((s) => ({
      ...insets(node),
      ...shown(modeOf(s)),
      "box-shadow": shadowText(s),
    })),
  };
}

/** How many elements of each place every node needs, over all `scenes`; none for most. */
export function layerCounts(scenes: Scene[]): Map<string, BoxLayers<null>> {
  const counts = new Map<string, BoxLayers<null>>();
  const some = (n: number) => Array<null>(n).fill(null);
  for (const node of scenes.flatMap((scene) => scene.nodes)) {
    if (!node.extraFills && !node.shadow && !node.effects) continue;
    if (node.kind === "text" || node.vector) continue;
    const own = [apart(outer(node)), splitFills(node).over, apart(inset(node))];
    const [shadows, b, c] = own.map((list) => list.length);
    const a = shadows + behind(node).length;
    if (!a && !b && !c) continue;
    const { below, fills, above } = counts.get(node.id) ?? { below: [], fills: [], above: [] };
    counts.set(node.id, {
      below: some(Math.max(a, below.length)),
      fills: some(Math.max(b, fills.length)),
      above: some(Math.max(c, above.length)),
    });
  }
  return counts;
}

/** Where the elements of each place are, below that of the node. */
export const LAYERS: [keyof BoxLayers, string][] = [
  ["below", ">.oc-below-"],
  ["fills", ">.oc-box>.oc-layer-"],
  ["above", ">.oc-box>.oc-above-"],
];
