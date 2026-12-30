/**
 * What a `fill` or `stroke` in an SVG refers to when it is no solid color: SVG's own gradients, or a
 * `<pattern>` with a picture. Everything is placed in the node's box, in px, and brought into the
 * view box units of the paths by one transform. Pure.
 */
import type { Bounds, ImagePaint, SceneVector } from "../../../renderer/types.ts";
import { adjustUrl } from "./adjust.ts";
import { MISSING, type FindImage } from "./fillStyle.ts";
import { isMade } from "./made.ts";
import { gradientPicture, ringRadii, svgStops, type Stops } from "./gradientPicture.ts";
import { gradientMarkup, sidesOf, unitOf, type FillServer } from "./vectorPaint.ts";

export interface Markup {
  tag:
    | "linearGradient" | "radialGradient" | "stop" | "pattern" | "image" | "svg" | "rect"
    | "path" | "textPath" | "use" | "mask" | "filter" | "g" | "defs" | "clipPath"
    | "feTurbulence" | "feDisplacementMap" | "feImage"
    | "feComponentTransfer" | "feFuncR" | "feFuncG" | "feFuncB" | "feColorMatrix"
    | "feGaussianBlur" | "feOffset" | "feFlood" | "feComposite" | "feMerge" | "feMergeNode";
  attributes: Record<string, string | number>;
  children?: Markup[];
}

const marks = (stops: Stops): Markup[] =>
  stops.map(([offset, color]) => ({
    tag: "stop",
    attributes: { offset, "stop-color": color },
  }));

/** Nothing for a vector without an area, which shows no path. */
export function serverMarkup(
  { id, paint }: FillServer,
  bounds: Bounds,
  viewBox: SceneVector["viewBox"],
  image: FindImage,
): Markup | undefined {
  const { width, height } = bounds;
  const [left, top, across, down] = viewBox;
  const scale = unitOf(bounds, viewBox);
  if (!(scale > 0) || !Number.isFinite(scale)) return;
  const [x, y] = [(width - across * scale) / 2, (height - down * scale) / 2];
  const units = `translate(${left} ${top}) scale(${1 / scale}) translate(${-x} ${-y})`;
  const box = { x: 0, y: 0, width, height };
  const gradient = (
    tag: "linearGradient" | "radialGradient",
    place: string,
    attributes: Markup["attributes"],
    stops: Stops,
  ): Markup => ({
    tag,
    attributes: {
      id,
      gradientUnits: "userSpaceOnUse",
      gradientTransform: `${units}${place}`,
      ...attributes,
    },
    children: marks(svgStops(stops)),
  });
  const pattern = (cell: Bounds, content: Markup): Markup => ({
    tag: "pattern",
    attributes: {
      id,
      patternUnits: "userSpaceOnUse",
      patternTransform: units,
      ...cell,
      // Without it the content starts at the corner of the cell.
      viewBox: `${cell.x} ${cell.y} ${cell.width} ${cell.height}`,
    },
    children: [content],
  });
  const [over, right, below, before] = sidesOf(paint).map((side) => side * scale);
  /** What an image or a mesh is stretched over. */
  const all = { x: 0 - before, y: 0 - over, width: before + width + right, height: over + height + below };
  // Paths and strokes may reach out of the box, and a pattern repeats.
  const aside = (width || height) + Math.max(before, right);
  const above = (height || width) + Math.max(over, below);
  const around = { x: -aside, y: -above, width: width + 2 * aside, height: height + 2 * above };

  if (paint.type === "image") return imageServer(paint, all, around, image, pattern);
  if (isMade(paint)) {
    const found = image.made?.paint(paint);
    if (!found) return;
    const [, , w, h] = found.area;
    const place = paint.type === "mesh" ? all : { ...box, width: w, height: h };
    const attributes = { href: found.uri, preserveAspectRatio: "none", ...place };
    return pattern(paint.type === "mesh" ? around : place, { tag: "image", attributes });
  }
  if (paint.type === "linear" && "from" in paint) {
    const [x1, y1] = [paint.from[0] * width, paint.from[1] * height];
    const [x2, y2] = [paint.to[0] * width, paint.to[1] * height];
    return gradient("linearGradient", "", { x1, y1, x2, y2 }, paint.stops);
  }
  if (paint.type === "radial" || paint.type === "diamond") {
    const { rx, ry } = ringRadii(paint, box);
    // Without a length there is its last stop, which SVG only has for lines.
    if (!rx || !ry) return gradient("linearGradient", "", { x1: 0, y1: 0, x2: 0, y2: 0 }, paint.stops);
  }
  if (paint.type === "radial" && "angle" in paint && paint.angle) {
    const { cx, cy, rx, ry } = ringRadii(paint, box);
    const place = ` translate(${cx} ${cy}) rotate(${paint.angle}) scale(${rx} ${ry})`;
    return gradient("radialGradient", place, { cx: 0, cy: 0, r: 1 }, paint.stops);
  }
  if (paint.type === "conic" || paint.type === "diamond")
    return pattern(around, {
      tag: "image",
      attributes: { href: gradientPicture(paint, box, around), ...around },
    });
  const plain = gradientMarkup(paint, bounds, viewBox);
  return (
    plain && {
      tag: plain.tag,
      attributes: { id, ...plain.attributes },
      children: marks(plain.stops),
    }
  );
}

function imageServer(
  { assetId, fit, crop, scale = 1, opacity, adjust }: ImagePaint,
  box: Bounds,
  around: Bounds,
  image: FindImage,
  place: (cell: Bounds, content: Markup) => Markup,
): Markup {
  const pattern: typeof place = (cell, content) => {
    if (opacity !== undefined) content.attributes.opacity = opacity;
    return place(cell, content);
  };
  const found = image(assetId);
  const filter = adjust && { filter: adjustUrl(adjust) };
  if (!found) return pattern(around, { tag: "rect", attributes: { ...around, fill: MISSING } });
  if (fit === "tile") {
    const tile = { ...box, width: found.width * scale, height: found.height * scale };
    const attributes = { href: found.url, preserveAspectRatio: "none", ...tile, ...filter };
    return pattern(tile, { tag: "image", attributes });
  }
  const preserveAspectRatio =
    fit === "fit" ? "none" : `xMidYMid ${fit === "cover" ? "slice" : "meet"}`;
  if (!crop)
    return pattern(around, {
      tag: "image",
      attributes: { href: found.url, preserveAspectRatio, ...box, ...filter },
    });
  const { width, height } = found;
  const part = [crop.x * width, crop.y * height, crop.width * width, crop.height * height];
  return pattern(around, {
    tag: "svg",
    attributes: { viewBox: part.join(" "), preserveAspectRatio, ...box },
    children: [{ tag: "image", attributes: { href: found.url, width, height, ...filter } }],
  });
}
