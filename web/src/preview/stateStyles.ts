/**
 * Interaction-state visuals as a stylesheet. Each declared state's scene (theme/token resolved
 * by the server, same layout) is diffed per node against the default scene; the differences
 * become `!important` rules on the state's selector, so they win over the resting inline
 * styles and over animation fills of the same property. Pure.
 */
import type { Scene, SceneNode } from "../../../renderer/types.ts";
import { LAYERS } from "./boxLayers.ts";
import {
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
import { layerFilter, pictureDeclarations, type MadePictures } from "./made.ts";
import { dressedNodes, type Dressed } from "./dressed.ts";
import type { ShadowLayers } from "./shadowFilter.ts";
import { ringDeclarations } from "./strokeRing.ts";
import { shadowClass, textDeclarations, type TextLook } from "./textLook.ts";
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

/** Only what a state changes: its stroke is already merged over the resting one. */
function vectorRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  servers?: FillServer[],
  extra?: number,
  casts?: ShadowLayers,
  made?: MadePictures,
) {
  if (!base.vector || !state.vector) return [];
  const from = vectorDeclarations(base.vector, servers, extra, casts, made?.tapers(base));
  const to = vectorDeclarations(state.vector, servers, extra, casts, made?.tapers(state));
  const svg = `${selector}>.oc-box>.oc-vector`;
  return [
    rule(svg, changed(from.svg, to.svg)),
    ...from.parts.map((part, k) =>
      rule(`${svg}>.oc-part-${k}`, changed(part, to.parts[k] ?? {})),
    ),
    ...from.over.flatMap((over, k) =>
      over.map((one, n) =>
        rule(`${svg}>.oc-part-${k}-${n}`, changed(one, to.over[k]?.[n] ?? {})),
      ),
    ),
    ...from.casts.map((cast, k) =>
      rule(`${svg}>.oc-cast-${k}`, changed(cast, to.casts[k] ?? {})),
    ),
    ...from.copies.map((copy, k) =>
      rule(`${svg}>.oc-cast>.oc-copy-${k}`, changed(copy, to.copies[k] ?? {})),
    ),
  ];
}

/** The parts of a text with more than one color, at rest or in some state. */
function textRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  look?: TextLook,
  servers?: FillServer[],
) {
  if (!look) return [];
  const from = textDeclarations(base, look, servers);
  const to = textDeclarations(state, look, servers);
  const svg = `${selector}>.oc-box>.oc-text`;
  return [
    rule(svg, changed(from.svg, to.svg)),
    ...from.shadows.map((shadow, k) =>
      rule(`${svg}>.${shadowClass(k)}`, changed(shadow, to.shadows[k])),
    ),
    rule(`${svg}>.oc-face`, changed(from.face, to.face)),
    ...(["under", "fill", "over"] as const).map((part) =>
      rule(`${svg}>.oc-face>.oc-${part}`, changed(from[part], to[part])),
    ),
  ];
}

const ringRules = (selector: string, base: SceneNode, state: SceneNode, dressed: Dressed) =>
  (dressed.rings.get(base.id) ?? []).flatMap((rings, k) => {
    const from = ringDeclarations(base, k, rings);
    const to = ringDeclarations(state, k, rings);
    return to.map((ring, n) =>
      rule(`${selector}>.oc-rings-${k}>.oc-ring-${n}`, changed(from[n], ring)),
    );
  });

/** The elements beside a box, over the resting scene and all states. As those of strokes, each has all
 * of its declarations or none. */
function layerRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  image: FindImage,
  { layers }: Dressed,
) {
  const counts = layers.get(base.id);
  if (!counts) return [];
  const [from, to] = [layersOf(base, image), layersOf(state, image)];
  const none = { display: "none" };
  return LAYERS.flatMap(([place, path]) =>
    counts[place].map((_, k) => {
      const next = to[place][k] ?? none;
      const differs = Object.keys(changed(from[place][k] ?? none, next)).length;
      return rule(`${selector}${path}${k}`, differs ? next : {});
    }),
  );
}

/** Its picture, and whether that is seen or all that it stands for. */
function pictureRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  image: FindImage,
  { pictured }: Dressed,
) {
  if (!pictured.has(base.id)) return [];
  const [from, to] = [base, state].map((node) => pictureDeclarations(node, image.made));
  if (!Object.keys(changed(from, to)).length) return [];
  const opacity = to.display === "none" ? "1" : "0";
  return [rule(`${selector}>.oc-picture`, to), rule(`${selector}>:not(.oc-picture)`, { opacity })];
}

function nodeRules(
  selector: string,
  base: SceneNode,
  state: SceneNode,
  overlays: number,
  image: FindImage,
  dressed: Dressed,
  servers?: FillServer[],
) {
  // Pictures are found by the node of the scene itself.
  const own = state;
  // What it paints it paints in every place it is in.
  const node = selector;
  if (base.repeat) selector = `:is(${selector},${selector}>.oc-copy)`;
  // A scene leaves out what does not show: the rules have to say that corners are round again.
  if (base.cornerSmoothing !== undefined) state = { cornerSmoothing: 0, ...state };
  return [
    rule(node, changed(nodeDeclarations(base, image), {
      ...nodeDeclarations(state, image),
      filter: layerFilter(own, image.made),
    })),
    rule(
      `${selector}>.oc-box`,
      changed(boxDeclarations(base, image), boxDeclarations(state, image)),
    ),
    rule(`${selector}>.oc-box>.oc-inset`,changed(insetDeclarations(base),insetDeclarations(state))),
    ...layerRules(selector, base, state, image, dressed),
    ...pictureRules(node, base, own, image, dressed),
    ...strokeRules(selector, base, state, overlays),
    ...ringRules(selector, base, state, dressed),
    ...vectorRules(
      selector,
      base,
      state,
      servers,
      dressed.extraFills.get(base.id),
      dressed.casts.get(base.id),
      image.made,
    ),
    ...textRules(selector, base, state, dressed.texts.get(base.id), servers),
  ].filter(Boolean);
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
        image,
        dressed,
        servers.get(node.id),
      );
      if (rules.length) {
        ids.push(node.id);
        css.push(...rules);
      }
    }
    if (ids.length) changedIds.set(name, ids);
  }
  return { css: css.join("\n"), strokeCounts, insetIds, servers, dressed, changedIds };
}
