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
  SceneNode,
  ScenePaint,
  SceneStroke,
  SceneVector,
  VectorPart,
} from "../../../renderer/types.ts";
import { modeOf, paintOf } from "./blend.ts";
import { isTapered, paintedParts, type Tapers } from "./joined.ts";
import type { Declarations } from "./paintStyle.ts";
import { shadowDeclarations, type ShadowLayers } from "./shadowFilter.ts";

/** A part that nobody gave a paint is filled like text. */
const DEFAULT_FILL = "#182230";
const HEX = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const CAPS = ["butt", "round", "square"];
const JOINS = ["miter", "round", "bevel"];

export type Gradient = Exclude<Paint, string>;

/** A paint that a vector, a text or a stroke refers to, at rest or in a state. */
export interface FillServer {
  id: string;
  paint: Exclude<ScenePaint, string>;
}

export interface VectorDeclarations {
  svg: Declarations;
  parts: Declarations[];
  /** Per part, the paths for the fills over that one, then for its stroke, and then for each outline of
   * that where it tapers; none for most. */
  over: Declarations[][];
  /** The groups of black copies that shadows are made of, bottom first, and the copies in each. */
  casts: Declarations[];
  /** Those of the parts, then those of all outlines of tapered strokes. */
  copies: Declarations[];
}

/** The literal colors a scene holds (`#rgb` to `#rrggbbaa`); anything else is no color. */
export const hexColor = (value: unknown) =>
  typeof value === "string" && HEX.test(value) ? value : undefined;

const finite = (value: unknown, fallback: number) =>
  typeof value === "number" && Number.isFinite(value) ? value : fallback;
const oneOf = (allowed: string[], value: unknown) =>
  allowed.includes(value as string) ? (value as string) : "round";
const same = (a: FillServer["paint"], b: FillServer["paint"]) =>
  JSON.stringify(a) === JSON.stringify(b);

/** Top, right, bottom and left. */
type Sides = [number, number, number, number];
const reaches = (align: "outside" | "center" | "inside") =>
  align === "outside" ? 1 : align === "center" ? 0.5 : 0;

/** `paint` for a stroke that goes `sides` out of the box of its node. An image but for tiles and a mesh are
 * stretched over all of that; `serverMarkup` reads it. */
function overStroke<P extends ScenePaint>(paint: P, sides: Sides): P {
  if (typeof paint !== "object") return paint;
  const stretched = paint.type === "mesh" || (paint.type === "image" && paint.fit !== "tile");
  return stretched && sides.some((side) => side > 0) ? { ...paint, sides } : paint;
}
export const sidesOf = (paint: ScenePaint): Sides =>
  (paint as { sides?: Sides }).sides ?? [0, 0, 0, 0];

/** The paint of the stroke that a vector, a text or a box has, if it has one. */
export function vectorStrokePaint({ stroke }: SceneVector): ScenePaint | undefined {
  const side = finite(stroke?.width, 1) / 2;
  return stroke && overStroke(stroke.color, [side, side, side, side]);
}
export function textStrokePaint({ textStroke: stroke }: SceneNode): ScenePaint | undefined {
  const side = stroke ? stroke.width * reaches(stroke.align) : 0;
  return stroke && overStroke(stroke.paint, [side, side, side, side]);
}
export const strokePaint = ({ paint, width, align }: SceneStroke): ScenePaint | undefined =>
  paint && overStroke(paint, width.map((side) => side * reaches(align)) as Sides);

/** The paints of a node that CSS cannot give it. */
const paints = (node: SceneNode): (ScenePaint | undefined)[] =>
  node.vector
    ? [node.vector.fill, ...(node.vector.extraFills ?? []).map(paintOf), vectorStrokePaint(node.vector)]
    : node.kind === "text"
      ? [node.fill, textStrokePaint(node)]
      : [node.stroke, ...(node.extraStrokes ?? [])].map((stroke) => stroke && strokePaint(stroke));

/** What `fill` and `stroke` have to be for `paint`, one of `servers`. */
export function serverUrl(paint: FillServer["paint"], servers: FillServer[]) {
  const server = servers.find((entry) => same(entry.paint, paint));
  return server && `url("#${server.id}")`;
}

/** Every distinct paint per node of `base` that needs one, with the element ID it gets in the DOM. */
export function fillServers(
  base: Scene,
  states: Scene[] = [],
): Map<string, FillServer[]> {
  const servers = new Map<string, FillServer[]>();
  const index = new Map(base.nodes.map((node, i) => [node.id, i]));
  for (const node of [base, ...states].flatMap((scene) => scene.nodes))
    for (const paint of paints(node)) {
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

function partStroke(
  vector: SceneVector,
  part: VectorPart,
  servers: FillServer[],
): Declarations {
  if (part.stroke === "none") return { stroke: "none" };
  const stroke = strokeOf(vector, part);
  const paint = part.stroke?.color ?? vectorStrokePaint(vector);
  const color = typeof paint === "object" ? serverUrl(paint, servers) : hexColor(paint);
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

/** How many fills over the first some of `scenes` has, per vector. */
export function extraFillCounts(scenes: Scene[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const { id, vector } of scenes.flatMap((scene) => scene.nodes)) {
    const count = vector?.extraFills?.length ?? 0;
    if (count > (counts.get(id) ?? 0)) counts.set(id, count);
  }
  return counts;
}

/** Whether a color or a paint server can be seen. */
const shows = (paint: string) =>
  paint !== "none" && paint !== "transparent" && !/^#(?:.{3}0|.{6}00)$/.test(paint);

/** `extra` is the vector's own of `extraFillCounts`, `casts` its shadows in all scenes, `tapers` the
 * outlines of its strokes. */
export function vectorDeclarations(
  vector: SceneVector,
  servers: FillServer[] = [],
  extra = 0,
  casts?: ShadowLayers,
  tapers: Tapers = { all: [] },
): VectorDeclarations {
  const painted = paintedParts(vector);
  const outlinesOf = (k: number) => tapers.all[k] ?? [];
  /** Its stroke is painted by paths of its own. */
  const isApart = (k: number) => extra > 0 || outlinesOf(k).length > 0;
  /** An outline stands for its stroke, or nothing of that is seen. */
  const isMade = (part: VectorPart) => !!tapers.own && isTapered(strokeOf(vector, part));
  const lineOf = (part: VectorPart): Declarations => {
    const line = partStroke(vector, part, servers);
    return isMade(part) ? { ...line, stroke: "none" } : line;
  };
  const { fill, extraFills = [], shadow = [] } = vector;
  const paintUrl = (paint: ScenePaint) =>
    typeof paint === "object" ? serverUrl(paint, servers) : hexColor(paint);
  const server = typeof fill === "object" && serverUrl(fill, servers);
  const own = server || restingFill(vector);
  const fillsOver = (part: VectorPart) => (part.fill === undefined ? extraFills : []);
  const alphaOf = (part: VectorPart) => String(finite(part.opacity, 1));
  const ruleOf = (part: VectorPart) => (part.fillRule === "evenodd" ? "evenodd" : "nonzero");
  return {
    svg: { fill: own },
    parts: painted.map((part, k) => ({
      fill: partFill(vector, part),
      "fill-rule": ruleOf(part),
      "fill-opacity": alphaOf(part),
      "stroke-opacity": alphaOf(part),
      ...(isApart(k) ? { stroke: "none" } : lineOf(part)),
    })),
    over: painted.map((part, k) => {
      const alpha = alphaOf(part);
      const fills = Array.from({ length: extra }, (_, n): Declarations => {
        const over = fillsOver(part)[n];
        const paint = over && paintUrl(paintOf(over));
        if (!paint) return { display: "none" };
        return {
          display: "inline",
          fill: paint,
          "fill-rule": ruleOf(part),
          "fill-opacity": alpha,
          "mix-blend-mode": modeOf(over),
        };
      });
      if (!isApart(k)) return [];
      const paint = partStroke(vector, part, servers).stroke;
      const outlines = outlinesOf(k).map((d): Declarations =>
        d === tapers.own?.[k]
          ? { display: "inline", fill: paint, "fill-opacity": alpha }
          : { display: "none" },
      );
      return [...fills, { fill: "none", "stroke-opacity": alpha, ...lineOf(part) }, ...outlines];
    }),
    casts: casts ? shadowDeclarations(casts, shadow) : [],
    // A shadow is as strong as its color, whatever the paints let through.
    copies: casts ? [...painted.map(copyOf), ...painted.flatMap(outlineCopies)] : [],
  };
  function outlineCopies(part: VectorPart, k: number): Declarations[] {
    const paint = partStroke(vector, part, servers).stroke;
    const seen = Number(alphaOf(part)) > 0 && shows(paint);
    return outlinesOf(k).map((d) => ({ fill: seen && d === tapers.own?.[k] ? "#000" : "none" }));
  }
  function copyOf(part: VectorPart): Declarations {
      const seen = (paint = "none") => Number(alphaOf(part)) > 0 && shows(paint);
      const inside = partFill(vector, part);
      const over = fillsOver(part).map((fill) => paintUrl(paintOf(fill)));
      const fills = [inside === "inherit" ? own : inside, ...over];
      const line = lineOf(part);
      return {
        fill: fills.some(seen) ? "#000" : "none",
        "fill-rule": ruleOf(part),
        ...line,
        stroke: seen(line.stroke) ? "#000" : "none",
      };
  }
}

export interface GradientMarkup {
  tag: "linearGradient" | "radialGradient";
  attributes: Record<string, string | number>;
  stops: [number, string][];
}

/** How large a unit of the view box is in the box of its node; 1 where it is that box itself, which may have no
 * height, as that of a line with a stroke. */
export const unitOf = ({ width, height }: Bounds, [, , across, down]: SceneVector["viewBox"]) =>
  width === across && height === down ? 1 : Math.min(width / across, height / down);

/**
 * The gradient of a node's box, in the view box units its paths are drawn in: the inverse of
 * the placement (contained, centered). Nothing for a box without an area, which shows no path.
 */
export function gradientMarkup(
  paint: Gradient,
  bounds: Bounds,
  viewBox: SceneVector["viewBox"],
): GradientMarkup | undefined {
  const { width, height } = bounds;
  const [left, top, across, down] = viewBox;
  const scale = unitOf(bounds, viewBox);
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
