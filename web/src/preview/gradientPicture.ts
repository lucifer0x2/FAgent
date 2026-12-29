/**
 * Pictures of the gradients that have no CSS or no SVG of their own, as data URIs: a turned
 * ellipse, a diamond, and for vectors a conic. Pure.
 */
import type { Bounds, RingPaint, ScenePaint } from "../../../renderer/types.ts";
import { premultipliedStops } from "../../../renderer/fill.ts";
import { hexColor } from "./vectorPaint.ts";

export type Stops = [number, string][];
export type Size = Pick<Bounds, "width" | "height">;
type Conic = Extract<ScenePaint, { type: "conic" }>;

/** Wedges of one color that a turn is drawn with: too thin for a step to show. */
const WEDGES = 360;

/** Where the rings of a gradient are 1 from the center, in the px of its box. */
export function ringRadii(paint: RingPaint, { width, height }: Size) {
  const [cx, cy] = [paint.center[0] * width, paint.center[1] * height];
  // CSS `farthest-corner`; a diamond is 1 where the parts of its radii add up to that.
  const reach = paint.type === "diamond" ? 2 : Math.SQRT2;
  const far = (at: number, side: number) =>
    reach * Math.max(Math.abs(at), Math.abs(side - at));
  const r = paint.radius ?? [far(cx, width), far(cy, height)];
  const [rx, ry] = typeof r === "number" ? [r, r] : r;
  return { cx, cy, rx, ry };
}

/** The stops with colors only, and with those that SVG needs to blend as CSS does. */
export const svgStops = (stops: Stops) =>
  premultipliedStops(stops.map(([at, color]) => [at, hexColor(color) ?? "#0000"]));

/** `paint` in a box of `size`, over `area` in the px of that box. */
export function gradientPicture(
  paint: RingPaint | Conic,
  size: Size,
  area: Bounds = { x: 0, y: 0, width: size.width, height: size.height },
) {
  const { x, y, width, height } = area;
  const content = paint.type === "conic" ? wedges(paint, size, area) : rings(paint, size, area);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="${x} ${y} ${width} ${height}">${content}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

function rings(paint: RingPaint, size: Size, area: Bounds) {
  const { cx, cy, rx, ry } = ringRadii(paint, size);
  const turned = `translate(${cx} ${cy}) rotate(${paint.angle ?? 0})`;
  const unit = `scale(${rx} ${ry})`;
  const place = (transform: string) =>
    `gradientUnits="userSpaceOnUse" gradientTransform="${transform}"`;
  const marks = (stops: Stops) =>
    svgStops(stops)
      .map(([at, color]) => `<stop offset="${at}" stop-color="${color}"/>`)
      .join("");
  if (paint.type === "radial")
    return `<radialGradient id="a" cx="0" cy="0" r="1" ${place(`${turned} ${unit}`)}>${marks(paint.stops)}</radialGradient><path fill="url(#a)" d="M${area.x} ${area.y}h${area.width}v${area.height}h${-area.width}z"/>`;
  // One line for two opposite quarters, its stops mirrored about the center, as Vello draws it.
  const mirrored: Stops = [
    ...paint.stops.map(([at, c]): [number, string] => [0.5 - at / 2, c]).reverse(),
    ...paint.stops.map(([at, c]): [number, string] => [0.5 + at / 2, c]),
  ];
  const far = 2 * reach(cx, cy, area);
  const quarters = [1, -1].map((side) => {
    const id = side > 0 ? "a" : "b";
    // Its path is turned already.
    return `<linearGradient id="${id}" x1="-.5" y1="${-0.5 * side}" x2=".5" y2="${0.5 * side}" ${place(unit)}>${marks(mirrored)}</linearGradient><path fill="url(#${id})" transform="${turned}" d="M0 0H${far}V${far * side}H0zM0 0H${-far}V${-far * side}H0z"/>`;
  });
  return `<g shape-rendering="crispEdges">${quarters.join("")}</g>`;
}

function wedges({ angle, center, stops }: Conic, { width, height }: Size, area: Bounds) {
  const [cx, cy] = [center[0] * width, center[1] * height];
  const ends = [...Array.from({ length: WEDGES + 1 }, (_, i) => i / WEDGES), ...stops.map(([at]) => at)]
    .sort((a, b) => a - b)
    .filter((at, i, all) => !i || at - all[i - 1] > 1e-6);
  // The chord of a wedge is nearer than its corners.
  const far = 1.01 * reach(cx, cy, area);
  const point = (at: number) => {
    const turn = (angle * Math.PI) / 180 + at * 2 * Math.PI;
    return `${round(cx + far * Math.sin(turn))} ${round(cy - far * Math.cos(turn))}`;
  };
  const colors = stops.map(([at, color]) => ({ at, color: premultiplied(color) }));
  const paths = ends.slice(1).map((end, i) => {
    const color = colorAt(colors, (ends[i] + end) / 2);
    return `<path d="M${round(cx)} ${round(cy)}L${point(ends[i])}L${point(end)}z" fill="${color}"/>`;
  });
  return `<g shape-rendering="crispEdges">${paths.join("")}</g>`;
}

const round = (value: number) => Math.round(value * 1000) / 1000;

/** The distance from a place to the farthest corner of `area`. */
const reach = (x: number, y: number, area: Bounds) =>
  Math.hypot(
    Math.max(Math.abs(x - area.x), Math.abs(area.x + area.width - x)),
    Math.max(Math.abs(y - area.y), Math.abs(area.y + area.height - y)),
  );

type Rgba = [number, number, number, number];

function premultiplied(color: string): Rgba {
  let hex = (hexColor(color) ?? "#0000").slice(1);
  if (hex.length <= 4) hex = [...hex].map((c) => c + c).join("");
  const [r, g, b, a = 255] = hex.match(/../g)!.map((byte) => parseInt(byte, 16));
  return [(r * a) / 255, (g * a) / 255, (b * a) / 255, a / 255];
}

function colorAt(stops: { at: number; color: Rgba }[], at: number) {
  const after = stops.findIndex((stop) => stop.at > at);
  const [from, to] =
    after < 0 ? [stops.at(-1)!, stops.at(-1)!] : [stops[Math.max(after - 1, 0)], stops[after]];
  const share = to.at > from.at ? Math.max(0, (at - from.at) / (to.at - from.at)) : 0;
  const [r, g, b, a] = from.color.map((c, k) => c + (to.color[k] - c) * share);
  const channel = (value: number) => (a > 0 ? Math.round(value / a) : 0);
  return `rgba(${channel(r)},${channel(g)},${channel(b)},${round(a)})`;
}
