/**
 * How a vector's paint reads as CSS (tasks/61-vector-node.md, "Properties" and "Scene
 * contract"), shared by the DOM builder and the state stylesheet. Pure.
 *
 * The `<svg>` carries the node's fill and each path either inherits it or declares its own, so
 * a state or an animation of the node's fill recolors exactly the parts that take it. Strokes
 * are merged per path. Every color is checked here: `fill` and `stroke` accept `url()`, and the
 * state stylesheet is text.
 */
import { gradientGeometry, premultipliedStops } from "../../../renderer/fill.ts";
import type {
  Bounds,
  Paint,
  Scene,
  SceneVector,
  VectorPart,
} from "../../../renderer/types.ts";
import { isTapered, paintedParts, type Tapers } from "./joined.ts";
import type { Declarations } from "./paintStyle.ts";

/** A part that nobody gave a paint is filled like text. */
const DEFAULT_FILL = "#182230";
const HEX = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const CAPS = ["butt", "round", "square"];
const JOINS = ["miter", "round", "bevel"];

/** An SVG element with what is in it. */
export interface Markup {
  tag: "svg" | "path" | "rect" | "mask";
  attributes: Record<string, string | number>;
  children?: Markup[];
}

export type Gradient = Exclude<Paint, string>;

/** A gradient some fill of a vector refers to, at rest or in a state. */
export interface FillServer {
  id: string;
  paint: Gradient;
}

export interface VectorDeclarations {
  svg: Declarations;
  parts: Declarations[];
  /** Per part, the paths for its stroke and for each outline of that, where it tapers in some scene; none
   * for most. */
  over: Declarations[][];
}

/** The literal colors a scene holds (`#rgb` to `#rrggbbaa`); anything else is no color. */
export const hexColor = (value: unknown) =>
  typeof value === "string" && HEX.test(value) ? value : undefined;

const finite = (value: unknown, fallback: number) =>
  typeof value === "number" && Number.isFinite(value) ? value : fallback;
const oneOf = (allowed: string[], value: unknown) =>
  allowed.includes(value as string) ? (value as string) : "round";
const same = (a: Gradient, b: Gradient) =>
  JSON.stringify(a) === JSON.stringify(b);

/** Every distinct gradient fill per vector of `base`, with the element ID it gets in the DOM. */
export function fillServers(
  base: Scene,
  states: Scene[] = [],
): Map<string, FillServer[]> {
  const servers = new Map<string, FillServer[]>();
  const index = new Map(base.nodes.map((node, i) => [node.id, i]));
  for (const node of [base, ...states].flatMap((scene) => scene.nodes)) {
    const paint = node.vector?.fill;
    if (typeof paint !== "object" || !index.has(node.id)) continue;
    const list = servers.get(node.id) ?? [];
    if (list.some((server) => same(server.paint, paint))) continue;
    list.push({ id: `oc-fill-${index.get(node.id)}-${list.length}`, paint });
    servers.set(node.id, list);
  }
  return servers;
}

/** Neither the node nor the part states a paint. */
const unpainted = (vector: SceneVector, part: VectorPart) =>
  [vector.fill, vector.stroke, part.fill, part.stroke].every(
    (paint) => paint === undefined,
  );

/** The solid fill the `<svg>` rests at: where a `fill` animation starts and ends. */
export function restingFill(vector: SceneVector): string {
  return (
    hexColor(vector.fill) ??
    (vector.parts.some((part) => unpainted(vector, part))
      ? DEFAULT_FILL
      : "transparent")
  );
}

/**
 * A part that only strokes while the `<svg>` shows the default fill for a sibling: it does not
 * take that fill, but it does take one that a state or an animation gives the node.
 */
export const strokesOnly = (vector: SceneVector, part: VectorPart) =>
  part.fill === undefined &&
  vector.fill === undefined &&
  !unpainted(vector, part) &&
  restingFill(vector) === DEFAULT_FILL;

function partFill(vector: SceneVector, part: VectorPart) {
  if (part.fill !== undefined) return hexColor(part.fill) ?? "none";
  return strokesOnly(vector, part) ? "none" : "inherit";
}

const strokeOf = (vector: SceneVector, part: VectorPart) =>
  part.stroke === "none" ? {} : { ...vector.stroke, ...part.stroke };

function partStroke(vector: SceneVector, part: VectorPart): Declarations {
  const stroke = strokeOf(vector, part);
  const color = hexColor(stroke.color);
  if (!color) return { stroke: "none" };
  const dash = stroke.dash?.map((length) => `${finite(length, 0)}px`);
  return {
    stroke: color,
    "stroke-width": `${finite(stroke.width, 1)}px`,
    "stroke-linecap": oneOf(CAPS, stroke.cap),
    "stroke-linejoin": oneOf(JOINS, stroke.join),
    "stroke-miterlimit": String(finite(stroke.miterLimit, 4)),
    "stroke-dasharray": dash?.length ? dash.join(" ") : "none",
    "stroke-dashoffset": `${finite(stroke.dashOffset, 0)}px`,
  };
}

/** `tapers` are the outlines of its strokes. */
export function vectorDeclarations(
  vector: SceneVector,
  servers: FillServer[] = [],
  tapers: Tapers = { all: [] },
): VectorDeclarations {
  const painted = paintedParts(vector);
  const outlinesOf = (k: number) => tapers.all[k] ?? [];
  /** Its stroke is painted by paths of its own. */
  const isApart = (k: number) => outlinesOf(k).length > 0;
  /** An outline stands for it, or nothing of it is seen. */
  const isMade = (part: VectorPart) => !!tapers.own && isTapered(strokeOf(vector, part));
  const unseen = (part: VectorPart): Declarations => (isMade(part) ? { stroke: "none" } : {});
  const { fill } = vector;
  const server =
    typeof fill === "object" && servers.find((entry) => same(entry.paint, fill));
  return {
    svg: { fill: server ? `url("#${server.id}")` : restingFill(vector) },
    parts: painted.map((part, k) => {
      const alpha = String(finite(part.opacity, 1));
      return {
        fill: partFill(vector, part),
        "fill-rule": part.fillRule === "evenodd" ? "evenodd" : "nonzero",
        "fill-opacity": alpha,
        "stroke-opacity": alpha,
        ...(isApart(k) ? { stroke: "none" } : { ...partStroke(vector, part), ...unseen(part) }),
      };
    }),
    over: painted.map((part, k) => {
      if (!isApart(k)) return [];
      const alpha = String(finite(part.opacity, 1));
      const stroke = partStroke(vector, part);
      const own = tapers.own?.[k];
      const outlines = outlinesOf(k).map((d): Declarations =>
        d === own
          ? { display: "inline", fill: stroke.stroke, "fill-opacity": alpha }
          : { display: "none" },
      );
      return [{ fill: "none", "stroke-opacity": alpha, ...stroke, ...unseen(part) }, ...outlines];
    }),
  };
}

export interface GradientMarkup {
  tag: "linearGradient" | "radialGradient";
  attributes: Record<string, string | number>;
  stops: [number, string][];
}

/**
 * The gradient of a node's box, in the view box units its paths are drawn in: the inverse of
 * the placement (contained, centered). Nothing for a box without an area, which shows no path.
 */
export function gradientMarkup(
  paint: Gradient,
  { width, height }: Bounds,
  [left, top, across, down]: SceneVector["viewBox"],
): GradientMarkup | undefined {
  const scale = Math.min(width / across, height / down);
  if (!(scale > 0) || !Number.isFinite(scale)) return;
  const x = (at: number) => (at - (width - across * scale) / 2) / scale + left;
  const y = (at: number) => (at - (height - down * scale) / 2) / scale + top;
  // SVG interpolates straight alpha, CSS and Vello premultiplied: the same stops as Canvas2D.
  const stops = premultipliedStops(
    paint.stops.map(([at, color]) => [at, hexColor(color) ?? "#0000"]),
  );
  const line = gradientGeometry(paint, { x: 0, y: 0, width, height });
  const units = { gradientUnits: "userSpaceOnUse" };
  if ("x0" in line && line.x0 !== undefined)
    return {
      tag: "linearGradient",
      attributes: {
        ...units,
        x1: x(line.x0),
        y1: y(line.y0!),
        x2: x(line.x1!),
        y2: y(line.y1!),
      },
      stops,
    };
  const [rx, ry] = [line.rx! / scale, line.ry! / scale];
  return {
    tag: "radialGradient",
    attributes: {
      ...units,
      cx: 0,
      cy: 0,
      r: 1,
      gradientTransform: `matrix(${rx} 0 0 ${ry} ${x(line.x!)} ${y(line.y!)})`,
    },
    stops,
  };
}
