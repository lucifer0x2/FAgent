/**
 * Inline `<svg>` of a vector node. The view box is drawn whole and centered in the node's box,
 * and what the path has outside it stays visible. Elements and attributes are created one by
 * one, never parsed from a string, so path data cannot add markup.
 */
import type { Bounds, SceneNode, SceneVector } from "../../../renderer/types.ts";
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

/** Filters in the units of the view box, over the node's box and as much again on every side. */
function shadowMarkup(
  [left, top, across, down]: SceneVector["viewBox"],
  { width, height }: Bounds,
  filters: ShadowFilter[],
): Markup[] {
  const unit = 1 / Math.min(width / across, height / down);
  if (!Number.isFinite(unit)) return [];
  const [w, h] = [width * unit, height * unit];
  return filters.map((filter) => {
    const reach = shadowReach(filter.shadows) * unit;
    const area = {
      x: left + (across - w) / 2 - w - reach,
      y: top + (down - h) / 2 - h - reach,
      width: 3 * w + 2 * reach,
      height: 3 * h + 2 * reach,
    };
    return filterMarkup(filter, area, unit);
  });
}

/**
 * Appends the vector's `<svg>`: the element whose `fill` is the node's fill. `unfilled` are the
 * paths that do not inherit it at rest, although they take the node's fill. `extra` and `casts` are
 * its own of `dressedNodes`; shadows are made of black copies of the paths, under them.
 */
export function appendVector(
  box: HTMLElement,
  node: SceneNode,
  servers: FillServer[],
  image: FindImage,
  { extra, casts }: { extra?: number; casts?: ShadowLayers } = {},
): { paint: SVGSVGElement; unfilled: SVGPathElement[] } | undefined {
  const { vector, bounds } = node;
  if (!vector) return;
  const svg = element("svg", {
    class: "oc-vector",
    width: bounds.width,
    height: bounds.height,
    viewBox: vector.viewBox.join(" "),
    preserveAspectRatio: "xMidYMid meet",
  });
  const paint = vectorDeclarations(vector, servers, extra, casts);
  applyDeclarations(svg, paint.svg);
  for (const server of servers) {
    const markup = serverMarkup(server, bounds, vector.viewBox, image);
    if (markup) svg.append(draw(markup));
  }
  if (casts) svg.append(...shadowMarkup(vector.viewBox, bounds, casts.filters).map(draw));
  paint.casts.forEach((shadow, n) => {
    const cast = element("g", { class: `oc-cast oc-cast-${n}` });
    applyDeclarations(cast, shadow);
    vector.parts.forEach((part, k) => {
      const copy = element("path", { class: `oc-copy-${k}`, d: part.d });
      applyDeclarations(copy, paint.copies[k]);
      cast.append(copy);
    });
    svg.append(cast);
  });
  const unfilled: SVGPathElement[] = [];
  vector.parts.forEach((part, k) => {
    const path = element("path", { class: `oc-part-${k}`, d: part.d });
    applyDeclarations(path, paint.parts[k]);
    svg.append(path);
    paint.over[k].forEach((over, n) => {
      const copy = element("path", { class: `oc-part-${k}-${n}`, d: part.d });
      applyDeclarations(copy, over);
      svg.append(copy);
    });
    if (strokesOnly(vector, part)) unfilled.push(path);
  });
  box.append(svg);
  return { paint: svg, unfilled };
}
