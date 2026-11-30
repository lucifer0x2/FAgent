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
 * once one differs; an overlay the state does not use gets `display:none`. */
function strokeRules(selector: string, base: SceneNode, state: SceneNode) {
  const [from, to] = [sceneStrokes(base), sceneStrokes(state)];
  const rules: string[] = [];
  for (let k = 0; k < Math.max(from.length, to.length); k++) {
    const next = strokeDeclarations(to[k], state.radius ?? 0, state.bounds);
    const before = strokeDeclarations(from[k], base.radius ?? 0, base.bounds);
    if (Object.keys(changed(before, next)).length)
      rules.push(rule(`${selector}>.oc-stroke-${k}`, next));
  }
  return rules;
}

function nodeRules(selector: string, base: SceneNode, state: SceneNode) {
  return [
    rule(selector, changed(nodeDeclarations(base), nodeDeclarations(state))),
    rule(
      `${selector}>.oc-box`,
      changed(boxDeclarations(base), boxDeclarations(state)),
    ),
    rule(`${selector}>.oc-box>.oc-inset`,changed(insetDeclarations(base),insetDeclarations(state))),
    ...strokeRules(selector, base, state),
  ].filter(Boolean);
}

export function stateStyles(
  base: Scene,
  states: Partial<Record<StateName, Scene>>,
): StateStyles {
  const strokeCounts = new Map<string, number>();
  const count = (node: SceneNode) => {
    const n = sceneStrokes(node).length;
    if (n > (strokeCounts.get(node.id) ?? 0)) strokeCounts.set(node.id, n);
  };
  base.nodes.forEach(count);
  const insetIds = new Set(base.nodes.filter(hasInset).map((n) => n.id));
  const byId = new Map(base.nodes.map((node) => [node.id, node]));
  const css: string[] = [];
  const changedIds = new Map<StateName, string[]>();
  for (const [name, condition] of STATE_SELECTORS) {
    const scene = states[name];
    if (!scene) continue;
    const ids: string[] = [];
    for (const node of scene.nodes) {
      const resting = byId.get(node.id);
      if (!resting) continue;
      count(node);
      if (hasInset(node)) insetIds.add(node.id);
      const rules = nodeRules(
        `${nodeSelector(node.id)}${condition}`,
        resting,
        node,
      );
      if (rules.length) {
        ids.push(node.id);
        css.push(...rules);
      }
    }
    if (ids.length) changedIds.set(name, ids);
  }
  return { css: css.join("\n"), strokeCounts, insetIds, changedIds };
}
