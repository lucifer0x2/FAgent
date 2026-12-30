/**
 * Paints as CSS backgrounds: gradients and images CSS has, and a picture for the gradients it
 * lacks (`gradientPicture.ts`). Pure.
 */
import type {
  BlendMode,
  ImagePaint,
  Paint,
  Resources,
  Scene,
  ScenePaint,
} from "../../../renderer/types.ts";
import { placeImage } from "../../../renderer/image-fit.ts";
import { gradientPicture, type Size, type Stops } from "./gradientPicture.ts";
import { isMade, type MadePictures } from "./made.ts";
import type { Declarations } from "./paintStyle.ts";

/** What stands where an image is missing, as in a missing image node. */
export const MISSING = "#ffe4e6";

/** Where an image is and how large it is; `undefined` for one that is missing. */
export interface FindImage {
  (assetId: string): (Size & { url: string }) | undefined;
  /** The pictures of paints and nodes that are one (`made.ts`). */
  made?: MadePictures;
}

/** The images of `scenes` that are in `resources`. */
export function findImage(
  scenes: Scene[],
  resources: Resources,
  made?: MadePictures,
): FindImage {
  const urls = new Map(
    scenes.flatMap((scene) => scene.assets).map((asset) => [asset.id, asset.url]),
  );
  const find = (id: string) => {
    const image = resources.images.get(id);
    const url = urls.get(id);
    return image && url
      ? { url, width: image.naturalWidth, height: image.naturalHeight }
      : undefined;
  };
  return Object.assign(find, { made });
}

/** One background layer. */
interface Layer {
  image: string;
  size?: string;
  position?: string;
  repeat?: string;
}

const px = (value: number) => `${Math.round(value * 1000) / 1000}px`;
const percent = (value: number) => `${value * 100}%`;
const list = (stops: Stops, at: (position: number) => string) =>
  stops.map(([position, color]) => `${color} ${at(position)}`).join(",");

/**
 * `background-*` for `paints`, bottom first, in a box of `size`. An image that is missing leaves
 * the color of a missing image node. `modes`, one for each paint, say how it is put on those below.
 */
export function backgroundDeclarations(
  paints: ScenePaint[],
  size: Size,
  image: FindImage,
  modes?: BlendMode[],
): Declarations {
  const shown = paints.filter((paint) => paint !== "transparent");
  const color = typeof shown[0] === "string" ? (shown.shift() as string) : "transparent";
  const layers = shown.map((paint) => layer(paint, size, image)).reverse();
  if (!layers.length)
    return { "background-color": color, "background-image": "none" };
  const each = (key: Exclude<keyof Layer, "image">, normal: string) =>
    layers.map((l) => l[key] ?? normal).join(",");
  return {
    "background-color": color,
    "background-image": layers.map((l) => l.image).join(","),
    "background-size": each("size", "100% 100%"),
    "background-position": each("position", "0px 0px"),
    "background-repeat": each("repeat", "no-repeat"),
    ...(modes && { "background-blend-mode": modes.slice(-layers.length).reverse().join(",") }),
  };
}

/** `mask-*` for the alpha of `paint` in a box of `size`. */
export function maskDeclarations(paint: ScenePaint, size: Size, image: FindImage): Declarations {
  const opacity = typeof paint === "object" && paint.type === "image" ? (paint.opacity ?? 1) : 1;
  // An image has no opacity here: it is multiplied by a color that has.
  const layers = [layer(paint, size, image), ...(opacity < 1 ? [solid(`rgb(0 0 0/${opacity})`)] : [])];
  const each = (key: Exclude<keyof Layer, "image">, normal: string) =>
    layers.map((l) => l[key] ?? normal).join(",");
  return {
    "mask-image": layers.map((l) => l.image).join(","),
    "mask-size": each("size", "100% 100%"),
    "mask-position": each("position", "0px 0px"),
    "mask-repeat": each("repeat", "no-repeat"),
    "mask-composite": "intersect",
  };
}

function layer(paint: ScenePaint, size: Size, image: FindImage): Layer {
  if (typeof paint === "string") return solid(paint);
  if (paint.type === "image") {
    const found = image(paint.assetId);
    return found ? imageLayer(paint, size, found) : solid(MISSING);
  }
  if (isMade(paint)) {
    const found = image.made?.paint(paint);
    if (!found) return solid("transparent");
    const [, , width, height] = found.area;
    const tile = { size: `${px(width)} ${px(height)}`, repeat: "repeat" };
    return { image: `url("${found.uri}")`, ...(paint.type === "mesh" ? {} : tile) };
  }
  if (paint.type === "conic") {
    const at = paint.center.map(percent).join(" ");
    return {
      image: `conic-gradient(from ${paint.angle}deg at ${at},${list(paint.stops, percent)})`,
    };
  }
  if (paint.type === "linear")
    return { image: "from" in paint ? between(paint, size) : gradient(paint) };
  if (paint.type === "diamond" || ("angle" in paint && paint.angle))
    return { image: `url("${gradientPicture(paint, size)}")` };
  return { image: gradient(paint) };
}

const solid = (color: string): Layer => ({
  image: `linear-gradient(${color},${color})`,
});

/** The gradients that CSS writes like the scene does. */
function gradient(paint: Exclude<Paint, string>) {
  const stops = list(paint.stops, percent);
  if (paint.type === "linear")
    return `linear-gradient(${paint.angle ?? 180}deg,${stops})`;
  const r = paint.radius;
  const [x, y] = paint.center ?? [0.5, 0.5];
  const shape =
    typeof r === "number"
      ? `circle ${px(r)}`
      : r
        ? `${px(r[0])} ${px(r[1])}`
        : "ellipse farthest-corner";
  return `radial-gradient(${shape} at ${percent(x)} ${percent(y)},${stops})`;
}

/**
 * A line from one place to another. A CSS line has any angle and stops at any distance from where
 * it starts, but always passes through the center: the stops move along it to where they are here.
 */
function between(
  { from, to, stops }: Extract<ScenePaint, { from: unknown }>,
  { width, height }: Size,
) {
  const start = [from[0] * width, from[1] * height];
  const along = [to[0] * width - start[0], to[1] * height - start[1]];
  const length = Math.hypot(...along);
  const [dx, dy] = along.map((v) => v / (length || 1));
  const angle = (Math.atan2(dx, -dy) * 180) / Math.PI;
  const line = Math.abs(width * dx) + Math.abs(height * dy);
  const offset =
    (start[0] - width / 2) * dx + (start[1] - height / 2) * dy + line / 2;
  return `linear-gradient(${angle}deg,${list(stops, (at) => px(offset + at * length))})`;
}

/**
 * Sized and placed like an image node's. What `crop` leaves out shows beside a `contain`ed part, as
 * it does there: a background has no clip of its own.
 */
function imageLayer(
  { fit, crop, scale = 1 }: ImagePaint,
  size: Size,
  source: Size & { url: string },
): Layer {
  const image = `url(${JSON.stringify(source.url)})`;
  if (fit === "tile")
    return {
      image,
      size: `${px(source.width * scale)} ${px(source.height * scale)}`,
      repeat: "repeat",
    };
  if (!crop)
    return {
      image,
      size: fit === "fit" ? "100% 100%" : fit,
      position: "50% 50%",
    };
  const at = placeImage(fit, size, {
    width: source.width * crop.width,
    height: source.height * crop.height,
  });
  const [width, height] = [at.width / crop.width, at.height / crop.height];
  return {
    image,
    size: `${px(width)} ${px(height)}`,
    position: `${px(at.x - crop.x * width)} ${px(at.y - crop.y * height)}`,
  };
}
