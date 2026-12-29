/** SVG text adapter: consumes the exact scene line origins and decoration geometry. */
import { fontFamily } from "../../../renderer/font-family";
import type { Resources, SceneNode } from "../../../renderer/types";
import { decorationMarkup, settings } from "./decoration";
import { applyDeclarations as apply } from "./paintStyle";
import { draw } from "./vectorContent";
const SVG = "http://www.w3.org/2000/svg";

export function appendText(box: HTMLElement, node: SceneNode, resources: Resources): boolean {
  const font = resources.fonts.get(node.fontId ?? "");
  if (!font) return false;
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("class", "oc-text");
  svg.setAttribute("width", String(node.bounds.width));
  svg.setAttribute("height", String(node.bounds.height));
  Object.assign(svg.style, {
    fontFamily: `"${fontFamily(font)}"`, fontWeight: String(font.weight), fontStyle: font.style,
    fontSize: `${node.fontSize}px`, letterSpacing: `${node.letterSpacing ?? 0}px`,
    whiteSpace: "pre", fontKerning: "normal", fill: "currentColor", overflow: "visible",
  });
  apply(svg, settings(node));
  const marks = node.decoration?.color ? ownMarks(svg, node) : svg;
  for (const line of node.lines) {
    const text = document.createElementNS(SVG, "text");
    text.setAttribute("xml:space", "preserve");
    text.setAttribute("x", String(line.x)); text.setAttribute("y", String(line.y));
    text.textContent = line.text;
    svg.append(text);
    marks.append(...decorationMarkup(node, line).map(draw));
  }
  if (!marks.parentNode && marks !== svg) svg.append(marks);
  box.append(svg);
  return true;
}

/** The group for a decoration with a color of its own. As in CSS an underline is behind the glyphs, and
 * a strike-through before them: it has no place yet. */
function ownMarks(svg: SVGSVGElement, node: SceneNode) {
  const marks = document.createElementNS(SVG, "g");
  if (node.decoration!.line === "underline") svg.prepend(marks);
  return marks;
}
