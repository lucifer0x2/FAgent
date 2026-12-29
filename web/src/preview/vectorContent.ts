/**
 * Inline `<svg>` of a vector node. The view box is drawn whole and centered in the node's box,
 * and what the path has outside it stays visible. Elements and attributes are created one by
 * one, never parsed from a string, so path data cannot add markup.
 */
import type { SceneNode } from "../../../renderer/types.ts";
import { applyDeclarations } from "./paintStyle.ts";
import {
  gradientMarkup,
  strokesOnly,
  vectorDeclarations,
  type FillServer,
  type GradientMarkup,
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

export interface Markup {
  tag: "rect" | "path" | "textPath" | "defs";
  attributes: Record<string, string | number>;
  children?: Markup[];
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
 * Appends the vector's `<svg>`: the element whose `fill` is the node's fill. `unfilled` are the
 * paths that do not inherit it at rest, although they take the node's fill.
 */
export function appendVector(
  box: HTMLElement,
  node: SceneNode,
  servers: FillServer[] = [],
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
  const paint = vectorDeclarations(vector, servers);
  applyDeclarations(svg, paint.svg);
  for (const server of servers) {
    const markup = gradientMarkup(server.paint, bounds, vector.viewBox);
    if (markup) svg.append(gradient(server.id, markup));
  }
  const unfilled: SVGPathElement[] = [];
  vector.parts.forEach((part, k) => {
    const path = element("path", { class: `oc-part-${k}`, d: part.d });
    applyDeclarations(path, paint.parts[k]);
    svg.append(path);
    if (strokesOnly(vector, part)) unfilled.push(path);
  });
  box.append(svg);
  return { paint: svg, unfilled };
}
