/**
 * Interaction-state visuals as a stylesheet. Each declared state's scene (theme/token resolved
 * by the server, same layout) is diffed per node against the default scene; the differences
 * become `!important` rules on the state's selector, so they win over the resting inline
 * styles and over animation fills of the same property. Where several states match, each property is
 * that of the last one that sets it. Pure.
 */
import type { Scene, SceneNode } from "../../../renderer/types.ts";
import { showsBehind } from "./backdrop.ts";
import { LAYERS, type BoxLayers } from "./boxLayers.ts";
import {
  UNSAID,
  boxDeclarations,
  insetDeclarations,
  changed,
  layersOf,
  nodeDeclarations,
  sceneStrokes,
  strokeDeclarations,
  type Declarations,
} from "./paintStyle.ts";
import {
  fillServers,
  vectorDeclarations,
  type FillServer,
} from "./vectorPaint.ts";
import type { FindImage } from "./fillStyle.ts";
import { layerFilter, pictureDeclarations } from "./made.ts";
import { dressedNodes, type Dressed } from "./dressed.ts";
import { ringDeclarations } from "./strokeRing.ts";
import { shadowClass, textDeclarations } from "./textLook.ts";
import type { StateName } from "./types.ts";

/** The CSS condition of each state (INTERACTION-STATES.md); later entries win ties. */
export const STATE_SELECTORS: [StateName, string][] = [
  ["hover", ":hover"],
  ["focus", ":focus-visible"],
  ["pressed", ":active"],
  ["disabled", "[data-oc-disabled]"],
];

export interface StateStyles {
  css: string;
  /** Stroke overlays per node: the most strokes in the default scene or any state. */
  strokeCounts: Map<string, number>;
  /** Nodes whose inset-shadow overlay is needed by the default scene or by some state. */
  insetIds: Set<string>;
  /** Paints of each node that CSS lacks, in the default scene or in some state. */
  servers: Map<string, FillServer[]>;
  dressed: Dressed;
  /** Nodes that differ in at least one state, per state. */
  changedIds: Map<StateName, string[]>;
}

export const nodeSelector = (id: string) =>
  `[data-oc-id="${id.replace(/["\\]/g, (c) => `\\${c}`)}"]`;

const hasInset = (node: SceneNode) => !!node.shadow?.some((s) => s.inset);

const rule = (selector: string, declarations: Declarations) => {
  const body = Object.entries(declarations)
    .map(([key, value]) => `${key}:${value} !important`)
    .join(";");
  return body ? `${selector}{${body}}` : "";
};

/** A node at rest and in a state. */
type Pair = [base: SceneNode, state: SceneNode];

/** What an element has of one property, at rest and in a state. */
interface Overlay {
  /** Its selector below that of the node. */
  at: string;
  from: Declarations;
  to: Declarations;
  /** A rule says all of it or nothing. */
  whole?: boolean;
}

/** By element, what the states so far have rules for. */
type Written = Map<string, Set<string>>;

/** What the elements of a node are for, over all scenes. */
interface Known {
  overlays: number;
  servers?: FillServer[];
  /** Whether it shows what is behind it in some scene. */
  backed: boolean;
  /** Whether its corners are smoothed in some scene. */
  smooth: boolean;
  dressed: Dressed;
  image: FindImage;
  /** For each of its `looks`. */
  written: Written[];
}

const differs = ({ from, to }: Overlay) => Object.keys(changed(from, to)).length > 0;

/** What a state says of a property replaces that at rest, and that of an earlier state while both match,
 * as of `:hover` while a node is pressed: once any of `all` differs from rest, each says what does and
 * all that an earlier state has changed. */
function replaced(place: (at: string) => string, all: Overlay[], written: Written) {
  if (!all.some(differs)) return [];
  return all.map((one) => {
    const { at, from, to, whole } = one;
    const before = written.get(at) ?? new Set();
    const own = whole && (before.size || differs(one)) ? { ...to } : changed(from, to);
    for (const key of before) if (key in to) own[key] = to[key];
    written.set(at, new Set([...before, ...Object.keys(own)]));
    return rule(place(at), own);
  });
}

/** Those of the declarations of an element, at rest and in a state, that `keys` names. */
function part(at: string, all: Declarations[], keys: RegExp): Overlay {
  const [from, to] = all.map((own) =>
    Object.fromEntries(Object.entries({ ...UNSAID, ...own }).filter(([key]) => keys.test(key))),
  );
  return { at, from, to };
}

const [NODE, BOX, INSET] = ["", ">.oc-box", ">.oc-box>.oc-inset"];
const NONE: Declarations = { display: "none" };

/** The border overlays of a node, as many as it has in any scene, and the paths beside them. `css` is
 * `nodes` with what the borders need. */
function boxStrokes(nodes: Pair, css: Pair, { overlays, dressed }: Known): Overlay[] {
  const all: Overlay[] = Array.from({ length: overlays }, (_, k) => {
    const [from, to] = css.map((node) =>
      strokeDeclarations(sceneStrokes(node)[k], node.radius ?? 0, node.bounds, node.cornerSmoothing),
    );
    return { at: `>.oc-stroke-${k}`, from, to, whole: true };
  });
  dressed.rings.get(nodes[0].id)?.forEach((rings, k) => {
    const [from, to] = nodes.map((node) => ringDeclarations(node, k, rings));
    to.forEach((ring, n) =>
      all.push({ at: `>.oc-rings-${k}>.oc-ring-${n}`, from: from[n], to: ring }),
    );
  });
  return all;
}

/** Its fills and its stroke, which is already merged over the resting one, with the outlines of that, and both
 * with its shadows when it has any, since these are copies of what is painted. */
function vectorLooks([base, state]: Pair, { servers, dressed, image: { made } }: Known): Overlay[][] {
  if (!base.vector || !state.vector) return [];
  const [extra = 0, casts] = [dressed.extraFills.get(base.id), dressed.casts.get(base.id)];
  const from = vectorDeclarations(base.vector, servers, extra, casts, made?.tapers(base));
  const to = vectorDeclarations(state.vector, servers, extra, casts, made?.tapers(state));
  const svg = ">.oc-box>.oc-vector";
  const list = (name: string, all: Declarations[], next: Declarations[]): Overlay[] =>
    all.map((one, k) => ({ at: `${svg}>${name}${k}`, from: one, to: next[k] ?? {} }));
  const parts = (keys: RegExp) =>
    from.parts.map((one, k) => part(`${svg}>.oc-part-${k}`, [one, to.parts[k] ?? {}], keys));
  const over = from.over.map((all, k) => list(`.oc-part-${k}-`, all, to.over[k] ?? []));
  const fills = [
    { at: svg, from: from.svg, to: to.svg },
    ...parts(/^fill/),
    ...over.flatMap((all) => all.slice(0, extra)),
  ];
  const strokes = [...parts(/^stroke/), ...over.flatMap((all) => all.slice(extra))];
  if (!casts) return [fills, strokes];
  const shadows = [
    ...list(".oc-cast-", from.casts, to.casts),
    ...list(".oc-cast>.oc-copy-", from.copies, to.copies),
  ];
  return [[...fills, ...strokes, ...shadows]];
}

/** The parts of a text with more than one color, at rest or in some state: its paint and its outline, and
 * its shadows. */
function textLooks([base, state]: Pair, { servers, dressed }: Known) {
  const look = dressed.texts.get(base.id);
  if (!look) return { paint: [], shadows: [] };
  const from = textDeclarations(base, look, servers);
  const to = textDeclarations(state, look, servers);
  const svg = ">.oc-box>.oc-text";
  const at = { svg, face: `${svg}>.oc-face` };
  const paint: Overlay[] = [
    ...(["svg", "face"] as const).map((name) => ({ at: at[name], from: from[name], to: to[name] })),
    ...(["under", "fill", "over"] as const).map((name) => ({
      at: `${at.face}>.oc-${name}`,
      from: from[name],
      to: to[name],
    })),
  ];
  const shadows: Overlay[] = from.shadows.map((shadow, k) => ({
    at: `${svg}>.${shadowClass(k)}`,
    from: shadow,
    to: to.shadows[k],
  }));
  return { paint, shadows };
}

/** Its picture, and whether that is seen or all that it stands for. */
function pictureLook(nodes: Pair, { image, dressed }: Known): Overlay[] {
  if (!dressed.pictured.has(nodes[0].id)) return [];
  const [from, to] = nodes.map((node) => pictureDeclarations(node, image.made));
  const rest = (own: Declarations) => ({ opacity: own.display === "none" ? "1" : "0" });
  return [
    { at: ">.oc-picture", from, to, whole: true },
    { at: ">:not(.oc-picture)", from: rest(from), to: rest(to) },
  ];
}

/**
 * What a node has of each property, and the other elements that show it. Each is replaced as a whole. Those
 * that share elements or make up one look are one: corners and strokes, shadows and effects, and all of
 * a node that a picture stands for.
 */
function looks(nodes: Pair, known: Known): Overlay[][] {
  const { image, dressed, backed, smooth } = known;
  // A scene leaves out what does not show: the rules have to say that corners are round. Rings, pictures and
  // outlines are found by the node as its scene has it.
  const css = (smooth ? nodes.map((node) => ({ cornerSmoothing: 0, ...node })) : nodes) as Pair;
  const node = css.map((own, k) => ({
    ...nodeDeclarations(own, image),
    filter: layerFilter(nodes[k], image.made),
  }));
  const box = css.map((node) => boxDeclarations(node, image));
  const inset = css.map(insetDeclarations);
  const beside = css.map((node) => layersOf(node, image));
  // As those of strokes, each has all of its declarations or none.
  const layers = (place: keyof BoxLayers): Overlay[] => {
    const [, path] = LAYERS.find(([name]) => name === place)!;
    const count = dressed.layers.get(nodes[0].id)?.[place] ?? [];
    const [from, to] = beside.map((all) => all[place]);
    return count.map((_, k) => ({ at: `${path}${k}`, from: from[k] ?? NONE, to: to[k] ?? NONE, whole: true }));
  };
  const text = textLooks(nodes, known);
  // What makes a node a group is about what it shows of what is behind it.
  const effects = backed ? /filter$|^opacity|^mix-/ : /filter$/;
  const all = [
    [part(BOX, box, /^background|^color/), ...layers("fills"), ...text.paint],
    [
      part(NODE, node, /^(border|corner)/),
      part(BOX, box, /^(border|corner)/),
      part(INSET, inset, /^(?!box-shadow)/),
      ...boxStrokes(nodes, css, known),
    ],
    [
      part(NODE, node, effects),
      part(BOX, box, /^box-shadow|filter$/),
      part(INSET, inset, /^box-shadow/),
      ...layers("below"),
      ...layers("above"),
      ...pictureLook(nodes, known),
    ],
    text.shadows,
    ...vectorLooks(nodes, known),
  ];
  const others = ["opacity", "mix-blend-mode"].map((key) => [part(NODE, node, new RegExp(`^${key}$`))]);
  if (!backed) all.push(...others);
  return dressed.pictured.has(nodes[0].id) ? [all.flat()] : all;
}

function nodeRules(selector: string, nodes: Pair, known: Known) {
  // What it paints it paints in every place it is in.
  const places = nodes[0].repeat ? `:is(${selector},${selector}>.oc-copy)` : selector;
  const place = (at: string) => (at === NODE ? selector : `${places}${at}`);
  const rules = looks(nodes, known).flatMap((all, i) =>
    replaced(place, all, (known.written[i] ??= new Map())),
  );
  return rules.filter(Boolean);
}

export function stateStyles(
  base: Scene,
  states: Partial<Record<StateName, Scene>>,
  image: FindImage,
): StateStyles {
  const strokeCounts = new Map<string, number>();
  const count = (node: SceneNode) => {
    const n = sceneStrokes(node).length;
    if (n > (strokeCounts.get(node.id) ?? 0)) strokeCounts.set(node.id, n);
  };
  base.nodes.forEach(count);
  const insetIds = new Set(base.nodes.filter(hasInset).map((n) => n.id));
  const byId = new Map(base.nodes.map((node) => [node.id, node]));
  // Overlay counts over every state first: a state hides the overlays it leaves unused,
  // including those only another state shows.
  for (const [name] of STATE_SELECTORS)
    for (const node of states[name]?.nodes ?? []) if (byId.has(node.id)) count(node);
  const others = STATE_SELECTORS.flatMap(([name]) => states[name] ?? []);
  const servers = fillServers(base, others);
  const dressed = dressedNodes(base, others);
  const all = [base, ...others].flatMap((scene) => scene.nodes);
  const backed = new Set(all.filter(showsBehind).map((node) => node.id));
  const smooth = new Set(all.filter((n) => n.cornerSmoothing !== undefined).map((n) => n.id));
  const known = new Map<string, Known>();
  const knownOf = (id: string): Known => ({
    overlays: strokeCounts.get(id) ?? 0,
    servers: servers.get(id),
    backed: backed.has(id),
    smooth: smooth.has(id),
    dressed,
    image,
    written: [],
  });
  const css: string[] = [];
  const changedIds = new Map<StateName, string[]>();
  for (const [name, condition] of STATE_SELECTORS) {
    const scene = states[name];
    if (!scene) continue;
    const ids: string[] = [];
    for (const node of scene.nodes) {
      const resting = byId.get(node.id);
      if (!resting) continue;
      if (hasInset(node)) insetIds.add(node.id);
      const own = known.get(node.id) ?? knownOf(node.id);
      known.set(node.id, own);
      const rules = nodeRules(`${nodeSelector(node.id)}${condition}`, [resting, node], own);
      if (rules.length) {
        ids.push(node.id);
        css.push(...rules);
      }
    }
    if (ids.length) changedIds.set(name, ids);
  }
  return { css: css.join("\n"), strokeCounts, insetIds, servers, dressed, changedIds };
}
