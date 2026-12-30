/** SVG text adapter: consumes the exact scene line origins and decoration geometry. */
import { fontFamily } from "../../../renderer/font-family";
import type { Resources, SceneNode } from "../../../renderer/types";
import { decorationMarkup, settings } from "./decoration";
import type { FindImage } from "./fillStyle";
import { applyDeclarations as apply } from "./paintStyle";
import { glyphsId, shadowClass, textDeclarations, textMarkup, type TextLook } from "./textLook";
import { draw } from "./vectorContent";
import type { FillServer } from "./vectorPaint";
import { serverMarkup } from "./vectorServer";
import { textPathMarkup } from "./textPath";
const SVG = "http://www.w3.org/2000/svg";
/** Texts on a path so far: each path needs a name of its own. */
let ways = 0;

/** What a text with more than one color needs (`textLook.ts`). */
export interface Dress {
  look: TextLook;
  servers: FillServer[];
  /** The widest outline it has in any scene. */
  line: number;
  image: FindImage;
}

export function appendText(
  box: Element,
  node: SceneNode,
  resources: Resources,
  dress?: Dress,
): boolean {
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
  const [glyphs, rules] = dress ? dressed(svg, node, dress) : [svg, svg];
  const marks = node.decoration?.color ? ownMarks(svg, node, dress) : rules;
  const way = textPathMarkup(node, `oc-way-${++ways}`);
  // Nothing of its path can be seen.
  if (node.textPath && !way) return true;
  if (way) svg.prepend(draw(way.defs));
  for (const line of node.lines) {
    const text = document.createElementNS(SVG, "text");
    text.setAttribute("xml:space", "preserve");
    if (way) {
      const along = draw({ tag: "textPath", attributes: way.attributes });
      along.textContent = line.text;
      text.append(along);
    } else {
      text.setAttribute("x", String(line.x)); text.setAttribute("y", String(line.y));
      text.textContent = line.text;
    }
    glyphs.append(text);
    marks.append(...decorationMarkup(node, line).map(draw));
  }
  if (!marks.parentNode && marks !== svg) svg.append(marks);
  box.append(svg);
  return true;
}

/** The group for a decoration with a color of its own. As in CSS an underline is behind the glyphs,
 * with what is around them, and a strike-through before them: it has no place yet. */
function ownMarks(svg: SVGSVGElement, node: SceneNode, dress?: Dress) {
  const marks = document.createElementNS(SVG, "g");
  const face = svg.querySelector(":scope > .oc-face") ?? svg;
  if (node.decoration!.line === "underline") face.prepend(marks);
  if (dress) {
    marks.id = `${glyphsId(dress.look)}-own`;
    for (const shadow of svg.querySelectorAll(':scope > [class^="oc-shadow"]'))
      shadow.append(draw({ tag: "use", attributes: { class: "oc-shape", href: `#${marks.id}` } }));
  }
  return marks;
}

/** Adds what is under and over the glyphs; returns the groups for them and for their underlines. */
function dressed(svg: SVGSVGElement, node: SceneNode, { look, servers, line, image }: Dress) {
  const group = (name: string, ...children: SVGElement[]) => {
    const created = document.createElementNS(SVG, "g");
    created.setAttribute("class", name);
    created.append(...children);
    return created;
  };
  const glyphs = group("oc-glyphs");
  glyphs.id = glyphsId(look);
  const rules = group("oc-rules", glyphs);
  rules.id = `${glyphs.id}-all`;
  const copy = (name: string, of: SVGElement) => {
    const created = draw({ tag: "use", attributes: { class: name, href: `#${of.id}` } });
    created.setAttribute("aria-hidden", "true");
    return created;
  };
  const parts = {
    under: copy("oc-under", glyphs),
    fill: group("oc-fill", rules),
    over: copy("oc-over", glyphs),
  };
  const { svg: own, face, shadows, ...paint } = textDeclarations(node, look, servers);
  apply(svg, own);
  for (const [name, part] of Object.entries(parts)) apply(part, paint[name as keyof typeof parts]);
  const cast = shadows.map((shadow, k) => {
    const all = [copy("oc-line", glyphs), copy("oc-shape", rules)];
    const part = group(shadowClass(k), ...all);
    apply(part, shadow);
    return part;
  });
  const front = group("oc-face", ...Object.values(parts));
  apply(front, face);
  const { width, height } = node.bounds;
  const markup = [
    ...servers.map((server) => serverMarkup(server, node.bounds, [0, 0, width, height], image)),
    ...textMarkup(node, look, line),
  ];
  svg.append(...markup.flatMap((one) => (one ? [draw(one)] : [])), ...cast, front);
  return [glyphs, rules];
}
