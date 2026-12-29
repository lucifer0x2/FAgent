/**
 * `adjust` of an image as an SVG filter: a curve for each channel and a matrix. The formulas are
 * explained in `crates/layout/src/model/adjust.rs`, whose numbers these have to be: both are held to
 * `fixtures/adjust.json`. The painters do the same to the pixels themselves. Pure.
 */
import type { Adjust, Scene, SceneFill, SceneNode } from "../../../renderer/types.ts";
import type { Markup } from "./vectorServer.ts";

const KEYS = ["exposure", "contrast", "saturation", "temperature", "tint", "highlights", "shadows"] as const;
const STEPS = 32;
/** How much of each channel is in the luminance. */
const LIGHT = [0.2126, 0.7152, 0.0722];

export interface Curves {
  /** Of red, green and blue, at every step from 0 to 1. */
  channels: number[][];
  /** Rows for red, green and blue. */
  matrix: number[][];
}

const clamp = (v: number) => Math.min(1, Math.max(0, v));

export function curves(adjust: Adjust): Curves {
  const [exposure, contrast, saturation, temperature, tint, highlights, shadows] = KEYS.map(
    (key) => adjust[key] ?? 0,
  );
  const gains = [
    exposure + 0.3 * temperature + 0.1 * tint,
    exposure - 0.2 * tint,
    exposure - 0.3 * temperature + 0.1 * tint,
  ];
  const rise = (v: number) => {
    const t = clamp((v - 0.25) / 0.75);
    return t * t * (3 - 2 * t);
  };
  const curve = (gain: number, at: number) => {
    const v = at * 2 ** gain;
    const lit = v + 0.25 * highlights * rise(v) + 0.25 * shadows * rise(1 - v);
    return clamp(0.5 + (lit - 0.5) * 2 ** contrast);
  };
  return {
    channels: gains.map((gain) => Array.from({ length: STEPS + 1 }, (_, k) => curve(gain, k / STEPS))),
    matrix: LIGHT.map((_, row) =>
      LIGHT.map((gray, k) => gray + ((row === k ? 1 : 0) - gray) * (1 + saturation)),
    ),
  };
}

/** The same for equal sliders, in the resting scene and in states. */
const id = (adjust: Adjust) => `oc-adjust-${KEYS.map((key) => adjust[key] ?? 0).join("_")}`;
export const adjustUrl = (adjust: Adjust) => `url("#${id(adjust)}")`;

const round = (v: number) => Math.round(v * 1e5) / 1e5;
/** Chromium cuts off what a table gives after 8 bits; the painters round it. */
const HALF = 0.5 / 255;

function filter(adjust: Adjust): Markup {
  const { channels, matrix } = curves(adjust);
  const curve = (tag: "feFuncR" | "feFuncG" | "feFuncB", k: number): Markup => ({
    tag,
    attributes: { type: "table", tableValues: channels[k].map((v) => round(v + HALF)).join(" ") },
  });
  const rows = [...matrix.map((row) => [...row.map(round), 0, 0]), [0, 0, 0, 1, 0]];
  return {
    tag: "filter",
    attributes: { id: id(adjust), x: 0, y: 0, width: 1, height: 1, "color-interpolation-filters": "sRGB" },
    children: [
      {
        tag: "feComponentTransfer",
        attributes: {},
        children: [curve("feFuncR", 0), curve("feFuncG", 1), curve("feFuncB", 2)],
      },
      { tag: "feColorMatrix", attributes: { type: "matrix", values: rows.flat().join(" ") } },
    ],
  };
}

export const adjustOf = (fill: SceneFill | undefined): Adjust | undefined =>
  typeof fill === "object" && fill.type === "image" ? fill.adjust : undefined;

function adjusts(node: SceneNode): (Adjust | undefined)[] {
  const strokes = [node.stroke, ...(node.extraStrokes ?? [])].map((stroke) => stroke?.paint);
  const fills = [node.fill, ...(node.extraFills ?? []), node.vector?.fill, ...(node.vector?.extraFills ?? [])];
  return [node.adjust, ...[...fills, ...strokes, node.textStroke?.paint].map(adjustOf)];
}

/** One filter for each way in which an image of `scenes` is adjusted. */
export function adjustFilters(scenes: Scene[]): Markup[] {
  const all = scenes.flatMap((scene) => scene.nodes).flatMap(adjusts);
  const found = new Map(all.flatMap((adjust) => (adjust ? [[id(adjust), adjust] as const] : [])));
  return [...found.values()].map(filter);
}
