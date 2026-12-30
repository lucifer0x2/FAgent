/**
 * How a text is set beyond its font and size: OpenType features and axes as CSS, and the marks of
 * its underline or strike-through. Those are drawn as `crates/paint-vello/src/decoration.rs` draws
 * them, with the numbers of Chromium's own `text-decoration`, which cannot be used on the SVG text
 * of the preview: there it takes the color of the text and skips ink unasked. Pure.
 */
import type { SceneNode, TextLine } from "../../../renderer/types.ts";
import type { Declarations } from "./paintStyle.ts";
import type { Markup } from "./vectorContent.ts";

type Span = [number, number];

const list = (tags: Record<string, number>) =>
  Object.entries(tags)
    .map(([tag, value]) => `"${tag.replace(/["\\]/g, "\\$&")}" ${value}`)
    .join(", ");

export function settings({ fontFeatures, fontVariations }: SceneNode): Declarations {
  return {
    ...(fontFeatures && { "font-feature-settings": list(fontFeatures) }),
    ...(fontVariations && { "font-variation-settings": list(fontVariations) }),
  };
}

/** Beyond this many dots, dashes or waves a line is solid. */
const MOST = 4096;
/** So are the lines of a text that would have more than this in all, of which each has an equal share. A
 * wave counts as several, and so does a dot or dash thinner than half a px. */
const MOST_OF_TEXT = 1048576;
const WAVE = 8;
const THIN = 16;

const number = (value: number) => String(+value.toFixed(3));

/** Where dashes begin in a line of `length`, at both of its ends. */
function spread(length: number, on: number, off: number): number[] {
  if (length < 2 * on) return [0];
  const gap = (dashes: number) => (length - dashes * on) / (dashes - 1);
  const fewer = Math.max(2, Math.floor((length + off) / (on + off)));
  const wider =
    gap(fewer + 1) <= 0 || Math.abs(gap(fewer) - off) < Math.abs(gap(fewer + 1) - off);
  const dashes = wider ? fewer : fewer + 1;
  return Array.from({ length: dashes }, (_, i) => i * (on + gap(dashes)));
}

/** What is left of a line between the gaps for ink. */
function spans({ width, gaps = [] }: TextLine): Span[] {
  const ends = [0, ...gaps.flat().map((x) => Math.min(x, width)), width];
  const all = ends.flatMap((from, i): Span[] => (i % 2 ? [] : [[from, ends[i + 1]]]));
  return all.filter(([from, to]) => from < to);
}

/** How many waves of `step`s are left of `x`; it never turns back. */
function reached(x: number, step: number): number {
  const whole = Math.floor(x / (2 * step));
  const rest = x / step - 2 * whole;
  let [low, high] = [0, 1];
  for (let i = 0; i < 30; i++) {
    const t = (low + high) / 2;
    if (3 * t * (1 - t) + 2 * t ** 3 < rest) low = t;
    else high = t;
  }
  return whole + (low + high) / 2;
}

/** A band `width` px wide along the waves between two x, as an outline: it has to take a fill. */
function wave(step: number, rise: number, width: number, [from, to]: Span, x0: number, y0: number) {
  const PIECES = 24;
  const [first, last] = [reached(from, step), reached(to, step)];
  const between = Array.from(
    { length: Math.max(0, Math.ceil(last * PIECES) - Math.floor(first * PIECES) - 1) },
    (_, i) => (Math.floor(first * PIECES) + 1 + i) / PIECES,
  );
  const sides = [first, ...between, last].map((at) => {
    const t = at - Math.floor(at);
    // The cubic of `Wave` in `crates/layout`, and its slope.
    const x = x0 + step * (2 * Math.floor(at) + 3 * t * (1 - t) + 2 * t ** 3);
    const y = y0 + rise * 3 * t * (1 - t) * (1 - 2 * t);
    const [dx, dy] = [step * (3 - 6 * t + 6 * t * t), rise * (3 - 18 * t + 18 * t * t)];
    const half = width / 2 / Math.hypot(dx, dy);
    return [1, -1].map((side) => `${number(x + side * dy * half)} ${number(y - side * dx * half)}`);
  });
  const [over, under] = [0, 1].map((side) => sides.map((points) => points[side]));
  return `M${over.join("L")}L${under.reverse().join("L")}z`;
}

/** The marks of one line, in px of the node's box. Without a color of its own they inherit a fill. */
export function decorationMarkup(node: SceneNode, line: TextLine): Markup[] {
  const d = node.decoration;
  if (!d) return [];
  const { thickness: t, style } = d;
  const own: Record<string, string> = d.color ? { fill: d.color } : {};
  const top = Math.round(node.bounds.y + line.y + d.offset) - node.bounds.y;
  const left = spans(line);
  const rect = (y: number, [from, to]: Span): Markup => ({
    tag: "rect",
    attributes: { x: line.x + from, y, width: to - from, height: t, ...own },
  });
  const solid = (y: number) => left.map((span) => rect(y, span));
  const path = (pieces: string[]): Markup[] =>
    pieces.length ? [{ tag: "path", attributes: { d: pieces.join(""), ...own } }] : [];
  /** What is left of a stretch of the line. */
  const cut = (from: number, to: number) =>
    left.flatMap(([a, b]): Span[] => {
      const part: Span = [Math.max(a, from), Math.min(b, to)];
      return part[0] < part[1] ? [part] : [];
    });
  const second = Math.round(t + 1);
  if (!style) return solid(top);
  if (style === "double") return [...solid(top), ...solid(top + second)];
  const [step, rise] = [Math.floor(2 * t) + 1.5, Math.floor(3 * t) + 1.5];
  const period = { dotted: 2 * t, dashed: (t < 3 ? 5 : 3) * t, wavy: 2 * step }[style];
  const counts = style === "wavy" ? WAVE : t < 0.5 ? THIN : 1;
  const all = (line.width / period) * counts * node.lines.length;
  if (line.width > MOST * 2 * t || all > MOST_OF_TEXT) return solid(top);
  if (style === "wavy") {
    const middle = top + (d.line === "underline" ? second : 0) + 0.5;
    return path(left.map((span) => wave(step, rise, t, span, line.x, middle)));
  }
  if (style === "dotted" && t > 3) {
    const r = t / 2;
    const dot = (x: number, [from, to]: Span) => {
      const half = (at: number) => Math.sqrt(Math.max(0, r * r - (at - x - r) ** 2));
      const [a, b] = [half(from), half(to)];
      const point = (at: number, y: number) => `${number(line.x + at)} ${number(top + r + y)}`;
      const arc = `A${number(r)} ${number(r)} 0 0 1 `;
      return `M${point(from, -a)}${arc}${point(to, -b)}L${point(to, b)}${arc}${point(from, a)}z`;
    };
    return path(spread(line.width, t, t).flatMap((x) => cut(x, x + t).map((part) => dot(x, part))));
  }
  const dash = ([from, to]: Span) =>
    `M${number(line.x + from)} ${number(top)}h${number(to - from)}v${number(t)}H${number(line.x + from)}z`;
  if (style === "dotted") {
    const starts = Array.from({ length: Math.ceil(line.width / (2 * t)) }, (_, i) => 2 * t * i);
    return path(starts.flatMap((x) => cut(x, x + t).map(dash)));
  }
  const [on, off] = t < 3 ? [3 * t, 2 * t] : [2 * t, t];
  if (line.width <= 2 * on) return solid(top);
  return path(spread(line.width, on, off).flatMap((x) => cut(x, x + on).map(dash)));
}
