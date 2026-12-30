/**
 * Inline `<svg>` of a vector node. The view box is drawn whole and centered in the node's box,
 * and what the path has outside it stays visible. Elements and attributes are created one by
 * one, never parsed from a string, so path data cannot add markup.
 */
import type { Bounds, SceneNode } from "../../../renderer/types.ts";
import { isJoined, paintedParts, shapeArea, shapeMarkup, type Tapers } from "./joined.ts";
import { applyDeclarations } from "./paintStyle.ts";
import {
  gradientMarkup,
  strokesOnly,
  vectorDeclarations,
  type FillServer,
  type GradientMarkup,
  type Markup,
} from "./vectorPaint.ts";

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

function gradient(id: string, { tag, attributes, stops }: GradientMarkup) {
  const created = element(tag, { id, ...attributes });
  for (const [offset, color] of stops)
    created.append(element("stop", { offset, "stop-color": color }));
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

/**
 * Appends the vector's `<svg>`: the element whose `fill` is the node's fill. `unfilled` are the
 * paths that do not inherit it at rest, although they take the node's fill. `tapers` are the outlines
 * of its strokes, and `area` is what its shape is cut from, when it is one.
 */
export function appendVector(
  box: HTMLElement,
  node: SceneNode,
  servers: FillServer[] = [],
  tapers?: Tapers,
  area?: Bounds,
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
  const paint = vectorDeclarations(vector, servers, tapers);
  applyDeclarations(svg, paint.svg);
  for (const server of servers) {
    const markup = gradientMarkup(server.paint, bounds, vector.viewBox);
    if (markup) svg.append(gradient(server.id, markup));
  }
  const shape = area && { area, ...shapeMarkup(vector, `oc-shape-${++shapes}`, area) };
  if (shape) svg.append(...shape.masks.map(draw));
  const outline = (name: string, d: string): SVGElement =>
    shape
      ? element("rect", { class: name, ...shape.area, mask: shape.url })
      : element("path", { class: name, d });
  const unfilled: SVGElement[] = [];
  paintedParts(vector).forEach((part, k) => {
    const path = outline(`oc-part-${k}`, part.d);
    applyDeclarations(path, paint.parts[k]);
    svg.append(path);
    paint.over[k].forEach((over, n) => {
      // The stroke, then the outlines of that.
      const copy = outline(`oc-part-${k}-${n}`, tapers?.all[k]?.[n - 1] ?? part.d);
      applyDeclarations(copy, over);
      svg.append(copy);
    });
    if (strokesOnly(vector, part)) unfilled.push(path);
  });
  box.append(svg);
  return { paint: svg, unfilled };
}
