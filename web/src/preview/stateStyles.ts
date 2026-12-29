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

/** A state stroke list replaces the resting one: per overlay index, write every declaration
 * once one differs. Once any index differs, every overlay the state does not use, up to
 * `overlays` (the node's most strokes in any scene), gets `display:none`, so an overlay
 * only another state shows stays hidden while both states match. */
function strokeRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  overlays: number,
) {
  const [from, to] = [sceneStrokes(base), sceneStrokes(state)];
  const rules: string[] = [];
  const used = Math.max(from.length, to.length);
  for (let k = 0; k < used; k++) {
    const next = strokeDeclarations(to[k], state.radius ?? 0, state.bounds, state.cornerSmoothing);
    const before = strokeDeclarations(from[k], base.radius ?? 0, base.bounds, base.cornerSmoothing);
    if (Object.keys(changed(before, next)).length)
      rules.push(rule(`${selector}>.oc-stroke-${k}`, next));
  }
  if (!rules.length) return rules;
  for (let k = used; k < overlays; k++)
    rules.push(rule(`${selector}>.oc-stroke-${k}`, { display: "none" }));
  return rules;
}

const ringRules = (selector: string, base: SceneNode, state: SceneNode, all: Ring[][] = []) =>
  all.flatMap((rings, k) => {
    const from = ringDeclarations(base, k, rings);
    const to = ringDeclarations(state, k, rings);
    return to.map((ring, n) =>
      rule(`${selector}>.oc-rings-${k}>.oc-ring-${n}`, changed(from[n], ring)),
    );
  });

/** Only what a state changes: its stroke is already merged over the resting one. */
function vectorRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  servers?: FillServer[],
  made?: MadePictures,
) {
  if (!base.vector || !state.vector) return [];
  const from = vectorDeclarations(base.vector, servers, made?.tapers(base));
  const to = vectorDeclarations(state.vector, servers, made?.tapers(state));
  const svg = `${selector}>.oc-box>.oc-vector`;
  return [
    rule(svg, changed(from.svg, to.svg)),
    ...from.parts.map((part, k) =>
      rule(`${svg}>.oc-part-${k}`, changed(part, to.parts[k] ?? {})),
    ),
    ...from.over.flatMap((over, k) =>
      over.map((part, n) =>
        rule(`${svg}>.oc-part-${k}-${n}`, changed(part, to.over[k]?.[n] ?? {})),
      ),
    ),
  ];
}

function nodeRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  overlays: number,
  servers?: FillServer[],
  rings?: Ring[][],
  made?: MadePictures,
) {
  // A scene leaves out what does not show: the rules have to say that corners are round again.
  if (base.cornerSmoothing !== undefined) state = { cornerSmoothing: 0, ...state };
  return [
    rule(selector, changed(nodeDeclarations(base), nodeDeclarations(state))),
    rule(
      `${selector}>.oc-box`,
      changed(boxDeclarations(base), boxDeclarations(state)),
    ),
    rule(`${selector}>.oc-box>.oc-inset`,changed(insetDeclarations(base),insetDeclarations(state))),
    ...strokeRules(selector, base, state, overlays),
    ...ringRules(selector, base, state, rings),
    ...vectorRules(selector, base, state, servers, made),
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
      const rules = nodeRules(
        `${nodeSelector(node.id)}${condition}`,
        resting,
        node,
        strokeCounts.get(node.id) ?? 0,
        servers.get(node.id),
        rings.get(node.id),
        made,
      );
      if (rules.length) {
        ids.push(node.id);
        css.push(...rules);
      }
    }
    if (ids.length) changedIds.set(name, ids);
  }
  return { css: css.join("\n"), strokeCounts, insetIds, servers, rings, changedIds };
}
