/**
 * Inline `<svg>` of a vector node. The view box is drawn whole and centered in the node's box,
 * and what the path has outside it stays visible. Elements and attributes are created one by
 * one, never parsed from a string, so path data cannot add markup.
 */
import type { SceneNode } from "../../../renderer/types.ts";
import { applyDeclarations } from "./paintStyle.ts";
import type { FindImage } from "./fillStyle.ts";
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
 * Appends the vector's `<svg>`: the element whose `fill` is the node's fill. `unfilled` are the
 * paths that do not inherit it at rest, although they take the node's fill.
 */
export function appendVector(
  box: HTMLElement,
  node: SceneNode,
  servers: FillServer[],
  image: FindImage,
  extra = 0,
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
  const paint = vectorDeclarations(vector, servers, extra);
  applyDeclarations(svg, paint.svg);
  for (const server of servers) {
    const markup = serverMarkup(server, bounds, vector.viewBox, image);
    if (markup) svg.append(draw(markup));
  }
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
