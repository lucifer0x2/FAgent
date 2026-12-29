/**
 * Which nodes of a scene are seen through a sibling (`isMask`), and how large what they are in has to be.
 * Pure. A mask paint of a node is CSS alone (`maskDeclarations`); what a mask draws is `maskContent.ts`.
 */
import type { Bounds, SceneNode } from "../../../renderer/types.ts";
import { seenBox, waysOf, type Way } from "./turns.ts";

/** A hidden mask is none, for the siblings after it as well. */
const masks = (node: SceneNode) => !!node.isMask && !node.hidden;

/** `siblings` in order: those before the first mask, and every mask with those after it. */
export function runsOf(siblings: SceneNode[]): { mask?: SceneNode; nodes: SceneNode[] }[] {
  const runs: { mask?: SceneNode; nodes: SceneNode[] }[] = [{ nodes: [] }];
  for (const node of siblings)
    if (masks(node)) runs.push({ mask: node, nodes: [] });
    else runs.at(-1)!.nodes.push(node);
  return runs;
}

/** The children of every node, in order. */
export function childrenOf(nodes: SceneNode[]): Map<string, SceneNode[]> {
  const children = new Map<string, SceneNode[]>();
  for (const node of nodes) {
    if (!node.parentId) continue;
    const list = children.get(node.parentId);
    if (list) list.push(node);
    else children.set(node.parentId, [node]);
  }
  return children;
}

/** How far `node` paints out of its box, at most. */
function reach(node: SceneNode) {
  const cast = node.vector?.shadow ?? node.textShadow ?? [];
  const shadows = [...(node.shadow ?? []), ...cast].map(
    (s) => Math.max(Math.abs(s.x), Math.abs(s.y)) + 1.5 * s.blur + Math.max(0, s.spread),
  );
  const strokes = [node.stroke, ...(node.extraStrokes ?? [])].flatMap((s) => s?.width ?? []);
  const effects = (node.effects ?? []).map((effect) =>
    effect.type === "blur" ? 3 * effect.radius : effect.type === "texture" ? effect.radius : 0);
  // A path may leave its box, and so may glyphs.
  const own = node.vector
    ? Math.max(node.bounds.width, node.bounds.height)
    : node.kind === "text" ? node.fontSize + 4 * (node.textStroke?.width ?? 0) : 0;
  return Math.max(0, ...shadows, ...strokes) + own + effects.reduce((a, b) => a + b, 1);
}

/** How far what is behind something in `nodes` shows in it. */
export function backdropReach(nodes: SceneNode[], children: Map<string, SceneNode[]>): number {
  const own = nodes.flatMap(({ effects = [] }) =>
    effects.map((effect) => (effect.type === "backdrop-blur" ? 3 * effect.radius : 0)));
  const inside = nodes.map((node) => backdropReach(children.get(node.id) ?? [], children));
  return Math.max(0, ...own, ...inside);
}

/** Holds everything that `node` lets through as a mask, and `more` px around it, in those of the scene. */
export function areaOf(node: SceneNode, children: Map<string, SceneNode[]>, more = 0): Bounds {
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  const add = (one: SceneNode, more: number, around?: Way) => {
    if (one.hidden) return;
    const { x, y, width, height } = one.bounds;
    const all = more + reach(one);
    const own = { x: x - all, y: y - all, width: width + 2 * all, height: height + 2 * all };
    for (const way of waysOf(one, around)) {
      const seen = seenBox(own, way);
      [left, top] = [Math.min(left, seen.left), Math.min(top, seen.top)];
      [right, bottom] = [Math.max(right, seen.right), Math.max(bottom, seen.bottom)];
      for (const child of children.get(one.id) ?? []) add(child, all, way);
    }
  };
  add(node, more);
  [left, top] = [Math.floor(left), Math.floor(top)];
  return { x: left, y: top, width: Math.ceil(right) - left, height: Math.ceil(bottom) - top };
}
