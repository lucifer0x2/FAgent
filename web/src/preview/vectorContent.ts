/**
 * Inline `<svg>` of a vector node. The view box is drawn whole and centered in the node's box,
 * and what the path has outside it stays visible. Elements and attributes are created one by
 * one, never parsed from a string, so path data cannot add markup.
 */
import type { Bounds, SceneNode, SceneVector } from "../../../renderer/types.ts";
import { isJoined, paintedParts, shapeArea, shapeMarkup } from "./joined.ts";
import { applyDeclarations } from "./paintStyle.ts";
import type { FindImage } from "./fillStyle.ts";
import { filterMarkup, shadowReach, type ShadowFilter, type ShadowLayers } from "./shadowFilter.ts";
import { strokesOnly, vectorDeclarations, type FillServer } from "./vectorPaint.ts";
import { serverMarkup, type Markup } from "./vectorServer.ts";

const SVG = "http://www.w3.org/2000/svg";

function element<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attributes: Record<string, string | number>,
): SVGElementTagNameMap[K] {
  const created = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes))
    created.setAttribute(name, String(value));
  return created;
}

export function draw({ tag, attributes, children = [] }: Markup): SVGElement {
  const created = element(tag, attributes);
  created.append(...children.map(draw));
  return created;
}

/**
 * By node, what the shapes among `nodes` are cut from. Only the page knows how far a path reaches. It lays
 * them out for that, each distinct one once and all in one go; nothing of it is painted.
 */
export function shapeAreas(nodes: SceneNode[]): Map<string, Bounds> {
  const joined = nodes.filter(({ vector }) => vector && isJoined(vector));
  const areas = new Map<string, Bounds>();
  if (!joined.length) return areas;
  const data = new Set(joined.flatMap(({ vector }) => vector!.parts.map((part) => part.d)));
  const paths = [...data].map((d) => element("path", { d }));
  const ruler = element("svg", { width: 0, height: 0 });
  applyDeclarations(ruler, { position: "fixed", visibility: "hidden" });
  ruler.append(...paths);
  document.body.append(ruler);
  const boxes = new Map([...data].map((d, k) => [d, paths[k].getBBox()]));
  ruler.remove();
  for (const { id, vector } of joined) areas.set(id, shapeArea(vector!, (d) => boxes.get(d)!));
  return areas;
}

/** Vectors with a shape so far: their masks need names of their own. */
let shapes = 0;

/** Filters in the units of the view box, over the node's box and as much again on every side, or over the
 * `area` that a shape is cut from. */
function shadowMarkup(
  [left, top, across, down]: SceneVector["viewBox"],
  { width, height }: Bounds,
  filters: ShadowFilter[],
  area?: Bounds,
): Markup[] {
  const unit = 1 / Math.min(width / across, height / down);
  if (!Number.isFinite(unit)) return [];
  const [w, h] = [width * unit, height * unit];
  const cast = area ?? {
    x: left + (across - w) / 2 - w,
    y: top + (down - h) / 2 - h,
    width: 3 * w,
    height: 3 * h,
  };
  return filters.map((filter) => {
    const reach = shadowReach(filter.shadows) * unit;
    const around = {
      x: cast.x - reach,
      y: cast.y - reach,
      width: cast.width + 2 * reach,
      height: cast.height + 2 * reach,
    };
    return filterMarkup(filter, around, unit);
  });
}

/** What a vector needs beyond its paints. */
export interface VectorLooks {
  /** Its own of `dressedNodes`. */
  extra?: number;
  casts?: ShadowLayers;
  /** What its shape is cut from, when it is one ([`shapeAreas`]). */
  area?: Bounds;
}

/**
 * Appends the vector's `<svg>`: the element whose `fill` is the node's fill. `unfilled` are the
 * paths that do not inherit it at rest, although they take the node's fill. Shadows are made of black
 * copies of the paths, under them.
 */
export function appendVector(
  box: Element,
  node: SceneNode,
  servers: FillServer[],
  image: FindImage,
  { extra = 0, casts, area }: VectorLooks = {},
): { paint: SVGSVGElement; unfilled: SVGElement[] } | undefined {
  const { vector, bounds } = node;
  if (!vector) return;
  const svg = element("svg", {
    class: "oc-vector",
    width: bounds.width,
    height: bounds.height,
    viewBox: vector.viewBox.join(" "),
    preserveAspectRatio: "xMidYMid meet",
  });
  const tapers = image.made?.tapers(node);
  const paint = vectorDeclarations(vector, servers, extra, casts, tapers);
  applyDeclarations(svg, paint.svg);
  for (const server of servers) {
    const markup = serverMarkup(server, bounds, vector.viewBox, image);
    if (markup) svg.append(draw(markup));
  }
  if (casts) svg.append(...shadowMarkup(vector.viewBox, bounds, casts.filters, area).map(draw));
  const parts = paintedParts(vector);
  const shape = area && { area, ...shapeMarkup(vector, `oc-shape-${++shapes}`, area) };
  if (shape) svg.append(...shape.masks.map(draw));
  const outline = (name: string, d: string): SVGElement =>
    shape
      ? element("rect", { class: name, ...shape.area, mask: shape.url })
      : element("path", { class: name, d });
  paint.casts.forEach((shadow, n) => {
    const cast = element("g", { class: `oc-cast oc-cast-${n}` });
    applyDeclarations(cast, shadow);
    [...parts.map((part) => part.d), ...(tapers?.all.flat() ?? [])].forEach((d, k) => {
      const copy = outline(`oc-copy-${k}`, d);
      applyDeclarations(copy, paint.copies[k]);
      cast.append(copy);
    });
    svg.append(cast);
  });
  const unfilled: SVGElement[] = [];
  parts.forEach((part, k) => {
    const path = outline(`oc-part-${k}`, part.d);
    applyDeclarations(path, paint.parts[k]);
    svg.append(path);
    paint.over[k].forEach((over, n) => {
      // The fills and the stroke, then the outlines of that.
      const copy = outline(`oc-part-${k}-${n}`, tapers?.all[k]?.[n - extra - 1] ?? part.d);
      applyDeclarations(copy, over);
      svg.append(copy);
    });
    if (strokesOnly(vector, part)) unfilled.push(path);
  });
  box.append(svg);
  return { paint: svg, unfilled };
}
