/**
 * What a text has beyond glyphs in one color: a paint, an outline and shadows, as CSS shared by the
 * DOM builder and the state stylesheet. Pure.
 *
 * The `<text>`s stay the ones that are read, measured and selected. A paint is a paint server they
 * are filled with. The outline is a copy of them (`<use>`), under them when it is outside and over
 * them when not, so that the lines of all glyphs are one; two masks leave out what lies under a
 * fill that is seen through, and what is not in a glyph. Shadows are a filter over one more copy
 * with the outline, in which nothing lies on anything else.
 */
import type { Scene, SceneNode, ScenePaint } from "../../../renderer/types.ts";
import { hides } from "./blend.ts";
import type { Declarations } from "./paintStyle.ts";
import {
  addShadows,
  filterMarkup,
  shadowDeclarations,
  shadowReach,
  type ShadowLayers,
} from "./shadowFilter.ts";
import { hexColor, serverUrl, textStrokePaint, type FillServer } from "./vectorPaint.ts";
import type { Markup } from "./vectorServer.ts";

export interface TextLook extends ShadowLayers {
  /** Ends every element ID of the node. */
  key: number;
}

/** The parts of a dressed text's `<svg>`, bottom first. */
export type TextParts = Record<"svg" | "face" | "under" | "fill" | "over", Declarations> & {
  /** One for each of `TextLook.layers`. */
  shadows: Declarations[];
};

/** Of the elements that draw the shadows, bottom first. */
export const shadowClass = (k: number) => (k ? `oc-shadow-${k}` : "oc-shadow");
export const glyphsId = (look: TextLook) => `oc-glyphs-${look.key}`;
const cutId = (look: TextLook) => `oc-cut-${look.key}`;
const insideId = (look: TextLook) => `oc-inside-${look.key}`;

/** The texts that need more than one color, at rest or in a state. */
export function textLooks(base: Scene, states: Scene[] = []): Map<string, TextLook> {
  const looks = new Map<string, TextLook>();
  const index = new Map(base.nodes.map((node, i) => [node.id, i]));
  for (const node of [base, ...states].flatMap((scene) => scene.nodes)) {
    const key = index.get(node.id);
    const shadows = node.textShadow ?? [];
    const plain = typeof node.fill !== "object" && !node.textStroke && !shadows.length;
    if (node.kind !== "text" || plain || key === undefined) continue;
    const look = looks.get(node.id) ?? { key, filters: [], layers: 0 };
    addShadows(look, key, shadows);
    looks.set(node.id, look);
  }
  return looks;
}

/** A color with its alpha apart, which then counts once where the lines of glyphs overlap. */
function split(color: string): [string, number] {
  const hex = color.slice(1);
  const digits = hex.length < 6 ? 1 : 2;
  if (hex.length % 4) return [color, 1];
  const alpha = parseInt(hex.slice(-digits).repeat(3 - digits), 16) / 255;
  return [`#${hex.slice(0, 3 * digits)}`, alpha];
}

const NONE: Declarations = { display: "none" };

export function textDeclarations(
  node: SceneNode,
  look: TextLook,
  servers: FillServer[] = [],
): TextParts {
  const { fill, textStroke: stroke, textShadow: shadows = [] } = node;
  const url = (paint: ScenePaint) =>
    typeof paint === "object" ? serverUrl(paint, servers) : undefined;
  const outside = stroke?.align === "outside";
  const cut = outside && !hides(fill);
  // SVG draws a line on both sides of an outline.
  const width = stroke ? stroke.width * (stroke.align === "center" ? 1 : 2) : 0;
  const line = (mask: string): Declarations => {
    const paint = textStrokePaint(node)!;
    const [color, alpha] =
      typeof paint === "string" ? split(hexColor(paint) ?? "#0000") : [url(paint) ?? "none", 1];
    return {
      display: "inline",
      stroke: color,
      "stroke-width": `${width}px`,
      opacity: String(alpha),
      mask,
    };
  };
  return {
    svg: { "--oc-line": stroke && stroke.align !== "inside" ? `${width}px` : "0px" },
    shadows: shadowDeclarations(look, shadows),
    // Without its shadows, which may blend with what is behind the text.
    face: { isolation: cut ? "isolate" : "auto" },
    under: outside ? line(cut ? `url("#${cutId(look)}")` : "none") : NONE,
    // The two parts of a pixel at the edge add up.
    fill: { fill: url(fill) ?? "currentColor", "mix-blend-mode": cut ? "plus-lighter" : "normal" },
    over:
      stroke && !outside
        ? line(stroke.align === "inside" ? `url("#${insideId(look)}")` : "none")
        : NONE,
  };
}

/** Everything the glyphs, the line around them, their underline and all their shadows may cover, in px of
 * the box. */
function around(node: SceneNode, more: number) {
  const { bounds, lines, fontSize, letterSpacing = 0, textPath, decoration } = node;
  const pad = fontSize + more;
  const xs = lines.flatMap((line) => [line.x - pad, line.x + line.width + pad]);
  const ys = lines.flatMap((line) => [line.y - fontSize - pad, line.y + pad]);
  if (decoration) {
    // More than a wave needs, which is the highest.
    const high = 3 * decoration.thickness + 3 + more;
    const wide = decoration.thickness + more;
    xs.push(...lines.flatMap((line) => [line.x - wide, line.x + line.width + wide]));
    ys.push(...lines.flatMap(({ y }) => [-high, high].map((by) => y + decoration.offset + by)));
  }
  if (textPath) {
    const { x, y, width, height } = textPath.bounds;
    // Half of the space after a letter is turned with it.
    const far = pad + fontSize + Math.abs(letterSpacing) / 2;
    xs.push(x - far, x + width + far);
    ys.push(y - far, y + height + far);
  }
  const [x, y] = [Math.min(0, ...xs), Math.min(0, ...ys)];
  const width = Math.max(bounds.width, ...xs) - x;
  return { x, y, width, height: Math.max(bounds.height, ...ys) - y };
}

/** What the parts refer to. `line` is the widest outline of the text in any state. */
export function textMarkup(node: SceneNode, look: TextLook, line: number): Markup[] {
  // Corners are mitered to four times the width.
  const area = around(node, 4 * line);
  const glyphs = (fill: string): Markup => ({
    tag: "use",
    attributes: { href: `#${glyphsId(look)}`, fill },
  });
  const mask = (id: string, children: Markup[]): Markup => ({
    tag: "mask",
    attributes: { id, maskUnits: "userSpaceOnUse", ...area },
    children,
  });
  const masks = [
    mask(cutId(look), [{ tag: "rect", attributes: { ...area, fill: "#fff" } }, glyphs("#000")]),
    mask(insideId(look), [glyphs("#fff")]),
  ];
  return [
    ...(line ? masks : []),
    ...look.filters.map((filter) =>
      filterMarkup(filter, around(node, 4 * line + shadowReach(filter.shadows))),
    ),
  ];
}
