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
  changed,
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

const differs = (base: Declarations, next: Declarations) =>
  Object.keys(changed(base, next)).length > 0;

/** `border-radius` and `corner-shape` go together: a state may not have one of them from another. */
function changedCorners(base: Declarations, next: Declarations): Declarations {
  const { "border-radius": radius, "corner-shape": shape } = next;
  const corners = { "border-radius": radius, ...(shape && { "corner-shape": shape }) };
  return { ...changed(base, next), ...(radius && differs(base, corners) && corners) };
}

/** A node at rest and in a state. */
type Pair = [base: SceneNode, state: SceneNode];

/** An element for strokes, at rest and in a state. */
interface Overlay {
  at: string;
  from: Declarations;
  to: Declarations;
}

/** The strokes of a state replace those at rest, and those of an earlier state while both match:
 * once any of `all` differs, each that does says all of its look, and so does each that is in
 * `written`, which an earlier state changed. */
function strokeRules(selector: string, all: Overlay[], written: Set<string>) {
  if (!all.some(({ from, to }) => differs(from, to))) return [];
  const own = all.filter(({ at, from, to }) => differs(from, to) || written.has(at));
  own.forEach(({ at }) => written.add(at));
  return own.map(({ at, to }) => rule(`${selector}>${at}`, to));
}

/** The border overlays of a node, `overlays` in all scenes, and the paths beside them. `css` is
 * `nodes` with what the borders need. */
function boxStrokes(nodes: Pair, css: Pair, overlays: number, rings: Ring[][] = []): Overlay[] {
  const border = (node: SceneNode, k: number) =>
    strokeDeclarations(sceneStrokes(node)[k], node.radius ?? 0, node.bounds, node.cornerSmoothing);
  const all: Overlay[] = Array.from({ length: overlays }, (_, k) => {
    const [from, to] = css.map((node) => border(node, k));
    return { at: `.oc-stroke-${k}`, from, to };
  });
  rings.forEach((own, k) => {
    const [from, to] = nodes.map((node) => ringDeclarations(node, k, own));
    to.forEach((ring, n) =>
      all.push({ at: `.oc-rings-${k}>.oc-ring-${n}`, from: from[n], to: ring }),
    );
  });
  return all;
}

/** Only what a state changes: its stroke is already merged over the resting one. Where paths of their
 * own stand for a stroke, they are replaced like those of boxes. */
function vectorRules(
  selector: string,
  [base, state]: Pair,
  { servers, written }: Known,
  made?: MadePictures,
) {
  if (!base.vector || !state.vector) return [];
  const from = vectorDeclarations(base.vector, servers, made?.tapers(base));
  const to = vectorDeclarations(state.vector, servers, made?.tapers(state));
  const own = ".oc-box>.oc-vector";
  const svg = `${selector}>${own}`;
  return [
    rule(svg, changed(from.svg, to.svg)),
    ...from.parts.map((part, k) =>
      rule(`${svg}>.oc-part-${k}`, changed(part, to.parts[k] ?? {})),
    ),
    ...to.over.flatMap((over, k) => {
      const at = (n: number) => `${own}>.oc-part-${k}-${n}`;
      const all = over.map((part, n) => ({ at: at(n), from: from.over[k][n], to: part }));
      return strokeRules(selector, all, written);
    }),
  ];
}

/** What the elements of a node are for, over all scenes. */
interface Known {
  overlays: number;
  servers?: FillServer[];
  rings?: Ring[][];
  /** Whether its corners are smoothed in some scene. */
  smooth: boolean;
  /** The elements for strokes that states have rules for so far. */
  written: Set<string>;
}

function nodeRules(selector: string, nodes: Pair, known: Known, made?: MadePictures) {
  const { overlays, rings, smooth, written } = known;
  // A scene leaves out what does not show: the rules have to say that corners are round.
  const css = (smooth ? nodes.map((node) => ({ cornerSmoothing: 0, ...node })) : nodes) as Pair;
  const [base, state] = css;
  return [
    rule(selector, changed(nodeDeclarations(base), nodeDeclarations(state))),
    rule(
      `${selector}>.oc-box`,
      changedCorners(boxDeclarations(base), boxDeclarations(state)),
    ),
    rule(
      `${selector}>.oc-box>.oc-inset`,
      changedCorners(insetDeclarations(base), insetDeclarations(state)),
    ),
    ...strokeRules(selector, boxStrokes(nodes, css, overlays, rings), written),
    ...vectorRules(selector, nodes, known, made),
  ].filter(Boolean);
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
