/**
 * What a box shows of what is behind it, beyond one even blur: elements under the box, each with a
 * `backdrop-filter`. A blur that grows is a few of them, each twice as wide as the one before and let in by
 * a mask. Glass is a blur with a light on its edge: CSS cannot bend what is behind a box. (An SVG
 * filter as a `backdrop-filter` could, but is documented as working in Chromium alone.) Pure.
 *
 * In a node that is a group a `backdrop-filter` sees nothing of what is behind the node, only on its element,
 * which has one: a blur that grows is an even one there (an SVG filter in it ends Chromium's page).
 */
import type { Effect, SceneNode } from "../../../renderer/types.ts";
import type { Declarations } from "./paintStyle.ts";

type Growing = Extract<Effect, { angle: number }>;
type Glass = Extract<Effect, { type: "glass" }>;

const px = (value: number) => `${Math.round(value * 1000) / 1000}px`;
const percent = (part: number) => `${Math.round(part * 1e5) / 1000}%`;

export const isGrowing = (effect: Effect): effect is Growing => "angle" in effect;

/** The blurs that one that grows is mixed from, finest first, and how far along its line each is alone. */
export function blursOf({ radius: [start, end] }: Growing): { radius: number; at: number }[] {
  const [least, most] = [Math.min(start, end), Math.max(start, end)];
  const radii = [most];
  while (radii[0] / 2 > Math.max(least, 1)) radii.unshift(radii[0] / 2);
  return [least, ...radii].map((radius) => ({ radius, at: (radius - start) / (end - start) + 0 }));
}

/** Of `declarations` each element under a box has all, so that a state can put one in place of another. */
const NONE: Declarations = {
  display: "block",
  "mix-blend-mode": "normal",
  inset: "0px",
  "background-color": "transparent",
  filter: "none",
  "box-shadow": "none",
  "backdrop-filter": "none",
  "mask-image": "none",
};

function growing(effect: Growing): Declarations[] {
  const [least, ...others] = blursOf(effect);
  const down = effect.radius[0] < effect.radius[1];
  const all = others.map(({ radius, at }, i) => {
    const before = [least, ...others][i];
    const stops = [`transparent ${percent(before.at)}`, `#000 ${percent(at)}`];
    return {
      ...NONE,
      // It blurs what those under it have blurred already, and variances add up.
      "backdrop-filter": `blur(${px(Math.sqrt(radius ** 2 - before.radius ** 2))})`,
      "mask-image": `linear-gradient(${effect.angle}deg,${(down ? stops : stops.reverse()).join(",")})`,
    };
  });
  return [
    ...(least.radius ? [{ ...NONE, "backdrop-filter": `blur(${px(least.radius)})` }] : []),
    ...all,
  ];
}

const white = (alpha: number) => `rgba(255,255,255,${Math.round(alpha * 1000) / 1000})`;

function glass({ radius, depth, lightIntensity, lightAngle, splay }: Glass): Declarations[] {
  const angle = (lightAngle * Math.PI) / 180;
  // Against the light: an inset shadow is seen on the side that it is moved away from.
  const [x, y] = [-1.25 * Math.sin(angle), 1.25 * Math.cos(angle)];
  const light = [
    `inset ${px(x)} ${px(y)} 0.5px ${white(0.6 * lightIntensity)}`,
    `inset ${px(-x)} ${px(-y)} 0.5px ${white(0.36 * lightIntensity)}`,
    `inset 0 0 0 1px ${white(0.8 * splay * lightIntensity)}`,
    `inset 0 0 ${px(depth / 2)} ${white(0.4 * splay * lightIntensity)}`,
    `inset 0 0 0 1px rgba(0,0,0,${Math.round(100 * (1 - splay) * lightIntensity) / 1000})`,
  ];
  return [
    {
      ...NONE,
      "backdrop-filter": radius ? `blur(${px(radius)})` : "none",
      "box-shadow": lightIntensity ? light.join(",") : "none",
    },
  ];
}

const isBackdrop = (effect: Effect): effect is Glass | Extract<Effect, { type: "backdrop-blur" }> =>
  effect.type === "backdrop-blur" || effect.type === "glass";
export const showsBehind = ({ effects = [] }: SceneNode) => effects.some(isBackdrop);

/** Whether the element of `node` is a group for what is in it (a CSS "backdrop root"). */
export const isGroup = ({ opacity = 1, mask, blendMode, effects = [] }: SceneNode) =>
  opacity < 1 || !!mask || !!blendMode || effects.some((effect) => !isBackdrop(effect));

/** Bottom first, without their corners. One even blur is the box's own `backdrop-filter`. */
export const behind = (node: SceneNode): Declarations[] =>
  (node.effects ?? []).flatMap((effect) => {
    const alone = !isGroup(node);
    if (effect.type === "glass")
      return glass(effect).map((layer) => (alone ? layer : { ...layer, "backdrop-filter": "none" }));
    return effect.type === "backdrop-blur" && isGrowing(effect) && alone ? growing(effect) : [];
  });

const blur = (radius: number) => (radius ? `blur(${px(radius)})` : "none");

/** What the box of a node that is no group has itself: one even blur. */
export function ownBackdrop({ effects = [] }: SceneNode) {
  const own = effects.find((effect) => effect.type === "backdrop-blur" && !isGrowing(effect));
  return blur(own && "radius" in own ? (own.radius as number) : 0);
}

/** What the element of a node that is a group has: as far as the blur goes on average. */
export function backdropFilter({ effects = [] }: SceneNode) {
  const radius = effects.find(isBackdrop)?.radius ?? 0;
  return blur(typeof radius === "number" ? radius : (radius[0] + radius[1]) / 2);
}

/** How far what is behind a box shows in it. */
export const reachBehind = ({ effects = [] }: SceneNode) =>
  Math.max(0, ...effects.flatMap((effect) =>
    isBackdrop(effect) ? [effect.radius].flat() : [])) * 3;
