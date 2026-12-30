/**
 * What a mask (`isMask`) draws, as the content of an SVG `<mask>`. A browser draws no HTML in one, so
 * boxes are paths here; texts and vectors are the SVGs that they are anyway. It has everything that a
 * node is seen by but inset shadows, and strokes with a color for each side have the first of them.
 */
import type { Bounds, ImagePaint, Resources, SceneNode, ScenePaint } from "../../../renderer/types";
import { modeOf, paintOf } from "./blend";
import type { Dressed } from "./dressed";
import type { FindImage } from "./fillStyle";
import { isPictured } from "./made";
import { runsOf } from "./masks";
import { applyDeclarations as apply, nodeDeclarations, sceneStrokes } from "./paintStyle";
import { outline, ringMarkup } from "./strokeRing";
import { appendText } from "./textContent";
import { copyTransforms, turnTransform } from "./turns";
import { appendVector, draw } from "./vectorContent";
import { hexColor, strokePaint, type FillServer } from "./vectorPaint";
import { serverMarkup, type Markup } from "./vectorServer";

export interface MaskSource {
  children: Map<string, SceneNode[]>;
  /** By node, a number that is its own. */
  index: Map<string, number>;
  resources: Resources;
  servers: Map<string, FillServer[]>;
  dressed: Dressed;
  image: FindImage;
}

type Point = Pick<Bounds, "x" | "y">;
const group = (attributes: Markup["attributes"] = {}, ...children: Element[]) => {
  const created = draw({ tag: "g", attributes });
  created.append(...children);
  return created;
};

/**
 * The `<svg>` with the `<mask>` of `node`, whose ID is `id`, for an element that covers `area`: both are
 * placed where that begins.
 */
export function maskElement(node: SceneNode, id: string, area: Bounds, source: MaskSource) {
  const svg = draw({ tag: "svg", attributes: { class: "oc-defs", width: 0, height: 0 } });
  svg.append(maskOf(node, id, { ...area, x: 0, y: 0 }, area, source));
  return svg;
}

/** `area` is all that can be seen of it, in px from `origin` on. */
function maskOf(node: SceneNode, id: string, area: Bounds, origin: Point, source: MaskSource) {
  const mask = draw({ tag: "mask", attributes: { id, maskUnits: "userSpaceOnUse", ...area } });
  mask.style.setProperty("mask-type", node.isMask ?? "alpha");
  mask.append(...drawn(node, origin, source, true));
  return mask;
}

/** `nodes`, siblings, from `origin` on. Those that a mask is for are a group behind that. */
const siblings = (nodes: SceneNode[], origin: Point, source: MaskSource) =>
  runsOf(nodes).flatMap(({ mask, nodes }) => {
    const all = nodes.flatMap((node) => drawn(node, origin, source));
    if (!mask) return all;
    const id = `oc-mask-in-${source.index.get(mask.id)}`;
    const far = { x: -1e4, y: -1e4, width: 2e4, height: 2e4 };
    return [maskOf(mask, id, far, origin, source), group({ mask: `url("#${id}")` }, ...all)];
  });

/** `alone`: it is the mask itself, whose blend mode has nothing to work on. */
function drawn(node: SceneNode, origin: Point, source: MaskSource, alone = false): Element[] {
  if (node.hidden) return [];
  const { bounds } = node;
  const key = source.index.get(node.id)!;
  const place = `translate(${bounds.x - origin.x} ${bounds.y - origin.y}) ${turnTransform(node)}`;
  const content = group();
  const defs = draw({ tag: "defs", attributes: {} });
  const url = (paint: ScenePaint, name: string) => {
    if (typeof paint === "string") return hexColor(paint) ?? "none";
    const id = `oc-mask-${name}-${key}`;
    const box: [number, number, number, number] = [0, 0, bounds.width, bounds.height];
    const server = serverMarkup({ id, paint }, bounds, box, source.image);
    if (server) defs.append(draw(server));
    return server ? `url("#${id}")` : "none";
  };
  const clip = (name: string, d: string) => {
    const id = `oc-mask-${name}-${key}`;
    const path: Markup = { tag: "path", attributes: { d, "clip-rule": "evenodd" } };
    defs.append(draw({ tag: "clipPath", attributes: { id }, children: [path] }));
    return `url("#${id}")`;
  };

  const own = source.servers.get(node.id) ?? [];
  // It has everything in it, with the effects.
  const picture = isPictured(node) ? source.image.made?.node(node) : undefined;
  if (picture) {
    const [x, y, width, height] = picture.area;
    const place = { x: x - bounds.x, y: y - bounds.y, width, height };
    const attributes = { href: picture.uri, ...place, preserveAspectRatio: "none" };
    content.append(draw({ tag: "image", attributes }));
  } else if (node.kind === "text") {
    if (typeof node.fill === "string") content.style.color = node.fill;
    const { texts, lines } = source.dressed;
    const look = texts.get(node.id);
    const dress = look && { look, servers: own, line: lines.get(node.id) ?? 0, image: source.image };
    appendText(content, node, source.resources, dress);
  } else if (node.vector) {
    const { extraFills, casts } = source.dressed;
    const looks = { extra: extraFills.get(node.id), casts: casts.get(node.id) };
    appendVector(content, node, own, source.image, looks);
  } else {
    shadows(node, content, clip);
    const fills = [node.fill, ...(node.extraFills ?? [])];
    fills.forEach((fill, k) => {
      const paint = url(paintOf(fill), `fill-${k}`);
      const path = draw({ tag: "path", attributes: { d: outline(node), fill: paint } });
      path.style.setProperty("mix-blend-mode", modeOf(fill));
      content.append(path);
    });
    if (node.kind === "image") {
      const paint = url(imageOf(node), "image");
      content.append(draw({ tag: "path", attributes: { d: outline(node), fill: paint } }));
    }
  }
  const kids = picture ? [] : (source.children.get(node.id) ?? []);
  const children = siblings(kids, bounds, source);
  if (children.length)
    content.append(group(node.clip ? { "clip-path": clip("clip", outline(node)) } : {}, ...children));
  if (node.kind !== "text" && !picture)
    sceneStrokes(node).forEach((stroke, k) => {
      const paint = url(strokePaint(stroke) ?? stroke.color[0], `stroke-${k}`);
      content.append(draw(ringMarkup({ ...node, stroke }, [], paint)));
    });

  const places = picture ? [] : copyTransforms(node);
  if (places.length) {
    const id = `oc-mask-copy-${key}`;
    const once = group({ id }, ...content.children);
    content.append(once, ...places.map((transform) => draw({ tag: "use", attributes: { href: `#${id}`, transform } })));
  }

  // The turn is about the middle of the box, not of the drawing.
  const { mask, rotate, flip, ...look } = node;
  const blendMode = alone ? undefined : node.blendMode;
  apply(content, { ...nodeDeclarations({ ...look, blendMode }), ...(picture && { filter: "none" }) });
  const placed = group({ transform: place }, defs);
  if (!mask) {
    placed.append(content);
    return [placed];
  }
  // Its own, over its box and in its corners.
  const id = `oc-mask-own-${key}`;
  const alpha = draw({ tag: "path", attributes: { d: outline(node), fill: url(mask, "paint") } });
  const seen = draw({ tag: "mask", attributes: { id, maskUnits: "userSpaceOnUse", x: 0, y: 0, width: bounds.width, height: bounds.height } });
  seen.style.setProperty("mask-type", "alpha");
  seen.append(alpha);
  placed.append(seen, group({ mask: `url("#${id}")` }, content));
  return [placed];
}

const imageOf = (node: SceneNode): ImagePaint => ({
  type: "image",
  assetId: node.assetId ?? "",
  fit: node.fit === "cover" || node.fit === "contain" ? node.fit : "fit",
  ...(node.crop && { crop: node.crop }),
  ...(node.adjust && { adjust: node.adjust }),
});

/** The outer shadows, first on top, each cut under the box unless it shows behind. */
function shadows(node: SceneNode, content: Element, clip: (name: string, d: string) => string) {
  const outer = (node.shadow ?? []).filter((shadow) => !shadow.inset).reverse();
  outer.forEach((shadow, k) => {
    const d = outline(node, shadow.spread);
    const path = draw({ tag: "path", attributes: { d, fill: hexColor(shadow.color) ?? "none" } });
    path.setAttribute("transform", `translate(${shadow.x} ${shadow.y})`);
    if (shadow.blur) path.style.filter = `blur(${shadow.blur / 2}px)`;
    const beside = `M-1e4-1e4h2e4v2e4h-2e4z${outline(node)}`;
    content.append(shadow.showBehind ? path : group({ "clip-path": clip(`beside-${k}`, beside) }, path));
  });
}
