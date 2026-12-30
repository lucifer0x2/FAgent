/**
 * Interaction-state visuals as a stylesheet. Each declared state's scene (theme/token resolved
 * by the server, same layout) is diffed per node against the default scene; the differences
 * become `!important` rules on the state's selector, so they win over the resting inline
 * styles and over animation fills of the same property. Pure.
 */
import type { Scene, SceneNode } from "../../../renderer/types.ts";
import {
  boxDeclarations,
  insetDeclarations,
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
import type { MadePictures } from "./made.ts";
import { ringDeclarations, strokeRings, type Ring } from "./strokeRing.ts";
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
  /** Gradient fills of each vector, in the default scene or in some state. */
  servers: Map<string, FillServer[]>;
  /** Per node and stroke, what a CSS border cannot be, in the default scene or in some state. */
  rings: Map<string, Ring[][]>;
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

/** What an element shows of one thing, at rest and in a state: by `keys`, or by all of its declarations.
 * `at` is its selector below the node. */
interface Look {
  at: string;
  from: Declarations;
  to: Declarations;
  keys?: string[];
}

/** What the elements of a node are for, over all scenes. */
interface Known {
  overlays: number;
  servers?: FillServer[];
  rings?: Ring[][];
  /** Whether its corners are smoothed in some scene. */
  smooth: boolean;
  /** The declarations that a state has made so far, by element. */
  written: Set<string>;
}

/**
 * The rules of a state. Each of `things` is all that one thing about a node is shown by: its fill, its
 * strokes. A scene does not say what a state sets, only what that comes to: a thing that looks as at rest
 * is not touched, and an earlier state that holds as well (a pressed node is hovered) keeps its
 * look of it. Of one that differs the state says all that is not as at rest, and what an earlier state
 * has made of it.
 */
function stateRules(selector: string, things: Look[][], written: Set<string>) {
  const rules = new Map<string, Declarations>();
  const keysOf = ({ to, keys = Object.keys(to) }: Look) => keys.filter((key) => key in to);
  for (const looks of things) {
    const differs = (look: Look) => keysOf(look).some((key) => look.from[key] !== look.to[key]);
    if (!looks.some(differs)) continue;
    for (const look of looks)
      for (const key of keysOf(look)) {
        const name = `${look.at}{${key}`;
        if (look.from[key] === look.to[key] && !written.has(name)) continue;
        written.add(name);
        const own = rules.get(look.at) ?? {};
        own[key] = look.to[key];
        rules.set(look.at, own);
      }
  }
  return [...rules].map(([at, declarations]) => rule(`${selector}${at}`, declarations));
}

const CORNERS = ["border-radius", "corner-shape"];
const STROKE = [
  "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit",
  "stroke-dasharray", "stroke-dashoffset",
];

/** The fill of a node, its corners, its shadows and the area of those inside. */
function boxThings([base, state]: Pair): Look[][] {
  const box = { at: ">.oc-box", from: boxDeclarations(base), to: boxDeclarations(state) };
  const inset = {
    at: ">.oc-box>.oc-inset", from: insetDeclarations(base), to: insetDeclarations(state),
  };
  return [
    [{ ...box, keys: ["color", "background-color", "background-image"] }],
    [{ ...box, keys: CORNERS }],
    [box, inset].map((look) => ({ ...look, keys: ["box-shadow"] })),
    [{ ...inset, keys: ["top", "right", "bottom", "left", ...CORNERS] }],
  ];
}

/** The border overlays of a node, `overlays` in all scenes, and the paths beside them. `css` is
 * `nodes` with what the borders need. */
function boxStrokes(nodes: Pair, css: Pair, { overlays, rings = [] }: Known): Look[] {
  const border = (node: SceneNode, k: number) =>
    strokeDeclarations(sceneStrokes(node)[k], node.radius ?? 0, node.bounds, node.cornerSmoothing);
  const all: Look[] = Array.from({ length: overlays }, (_, k) => {
    const [from, to] = css.map((node) => border(node, k));
    return { at: `>.oc-stroke-${k}`, from, to };
  });
  rings.forEach((own, k) => {
    const [from, to] = nodes.map((node) => ringDeclarations(node, k, own));
    to.forEach((ring, n) =>
      all.push({ at: `>.oc-rings-${k}>.oc-ring-${n}`, from: from[n], to: ring }),
    );
  });
  return all;
}

/** The fill of a vector, and its strokes: a state has one for all paths, merged over the resting one. */
function vectorThings([base, state]: Pair, { servers }: Known, made?: MadePictures): Look[][] {
  if (!base.vector || !state.vector) return [];
  const from = vectorDeclarations(base.vector, servers, made?.tapers(base));
  const to = vectorDeclarations(state.vector, servers, made?.tapers(state));
  const at = ">.oc-box>.oc-vector";
  const parts = to.parts.map((part, k) => ({ at: `${at}>.oc-part-${k}`, from: from.parts[k], to: part }));
  const over = to.over.flatMap((all, k) =>
    all.map((part, n) => ({ at: `${at}>.oc-part-${k}-${n}`, from: from.over[k][n], to: part })),
  );
  return [
    [{ at, from: from.svg, to: to.svg }, ...parts.map((part) => ({ ...part, keys: ["fill"] }))],
    [...parts.map((part) => ({ ...part, keys: STROKE })), ...over],
  ];
}

function nodeRules(selector: string, nodes: Pair, known: Known, made?: MadePictures) {
  // A scene leaves out what does not show: the rules have to say that corners are round.
  const css = (
    known.smooth ? nodes.map((node) => ({ cornerSmoothing: 0, ...node })) : nodes
  ) as Pair;
  const [from, to] = css.map(nodeDeclarations);
  const things = [
    [{ at: "", from, to }],
    ...boxThings(css),
    boxStrokes(nodes, css, known),
    ...vectorThings(nodes, known, made),
  ];
  return stateRules(selector, things, known.written);
}

export function stateStyles(
  base: Scene,
  states: Partial<Record<StateName, Scene>>,
  made?: MadePictures,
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
  const rings = strokeRings(base, others);
  const all = [base, ...others].flatMap((scene) => scene.nodes);
  const smooth = new Set(all.filter((n) => n.cornerSmoothing !== undefined).map((n) => n.id));
  const known = new Map<string, Known>();
  const knownOf = (id: string): Known => ({
    overlays: strokeCounts.get(id) ?? 0,
    servers: servers.get(id),
    rings: rings.get(id),
    smooth: smooth.has(id),
    written: new Set(),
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
      const selector = `${nodeSelector(node.id)}${condition}`;
      const rules = nodeRules(selector, [resting, node], own, made);
      if (rules.length) {
        ids.push(node.id);
        css.push(...rules);
      }
    }
    if (ids.length) changedIds.set(name, ids);
  }
  return { css: css.join("\n"), strokeCounts, insetIds, servers, rings, changedIds };
}
