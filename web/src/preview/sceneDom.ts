/**
 * Builds absolutely positioned DOM for a computed scene. The browser never lays out or wraps:
 * bounds, text lines (baseline positions, as SVG text) and image placement come from the scene
 * and the shared renderer helpers. Element per node:
 *   .oc-node[data-oc-id]  position, size, opacity, blend mode; animated translate/scale/rotate/opacity
 *     .oc-box             fill (background, or text colour), radius, clip; content + children
 *       .oc-vector        a vector's <svg> with the node's fill; one .oc-part-<k> per path, over
 *                         .oc-cast with a copy of each when it casts a shadow in some scene
 *       .oc-layer-<k>, .oc-above-<k>, and .oc-below-<k> before the box: fills and shadows that
 *                         blend (`boxLayers.ts`)
 *     .oc-stroke-<k>      border overlay per stroke after the subtree, outside the node's
 *                         own clip, bottom first (`stroke`, then `extraStrokes`)
 *     .oc-rings-<k>       after it, one path per look beyond a CSS border that the stroke has in
 *                         some scene
 *     .oc-copy             after them, the same once more for every other place of a repeated node, with what is
 *                         in it as it is at rest
 *     .oc-picture          in place of all of these, for effects on whole pixels
 *   .oc-masked            the siblings that are seen through one before them, which is an SVG `<mask>`
 *                         (`maskContent.ts`) and whose own element is not in the document
 */
import { placeImage } from "../../../renderer/image-fit";
import { adjustUrl } from "./adjust";
import { appendText } from "./textContent";
import type { Bounds, Resources, Scene, SceneNode } from "../../../renderer/types";
import {
  boxDeclarations,
  nodeDeclarations,
  sceneStrokes,
  strokeDeclarations,
  insetDeclarations,
  applyDeclarations as apply,
  layersOf,
  type Declarations,
} from "./paintStyle";
import { appendVector, draw, shapeAreas } from "./vectorContent";
import { fillServers, type FillServer } from "./vectorPaint";
import { serverMarkup } from "./vectorServer";
import type { FindImage } from "./fillStyle";
import { areaOf, backdropReach, childrenOf, runsOf } from "./masks";
import { maskElement, type MaskSource } from "./maskContent";
import { ringDeclarations, ringMarkup, ringsBox, type Ring } from "./strokeRing";
import { dressedNodes, type Dressed } from "./dressed";
import { pictureDeclarations } from "./made";
import { copyDeclarations } from "./turns";

export interface NodeElements {
  node: HTMLElement;
  box: HTMLElement;
  /** What a `fill` animation plays on: the `<svg>` of a vector, else `box`. */
  paint: HTMLElement | SVGElement;
  /** Paths of a vector that it also plays on, from no fill (`vectorContent.ts`). */
  unfilled?: SVGElement[];
}

export interface SceneDom {
  root: HTMLElement;
  elements: Map<string, NodeElements>;
}

function placeholder(box: HTMLElement, label: string, background?: string) {
  const note = document.createElement("span");
  note.className = "oc-missing";
  note.textContent = label;
  if (background) box.style.background = background;
  box.append(note);
}

function imageContent(
  box: HTMLElement,
  node: SceneNode,
  scene: Scene,
  resources: Resources,
) {
  const decoded = resources.images.get(node.assetId ?? "");
  const asset = scene.assets.find((entry) => entry.id === node.assetId);
  if (!decoded || !asset) return placeholder(box, "[Missing image]", "#ffe4e6");
  const crop = node.crop ?? { x: 0, y: 0, width: 1, height: 1 };
  const source = {
    width: decoded.naturalWidth * crop.width,
    height: decoded.naturalHeight * crop.height,
  };
  const at = placeImage(node.fit, node.bounds, source);
  const fullWidth = at.width / crop.width;
  const fullHeight = at.height / crop.height;
  const image = document.createElement("img");
  image.className = "oc-image";
  image.alt = "";
  image.draggable = false;
  image.src = asset.url;
  apply(image, {
    left: `${at.x - crop.x * fullWidth}px`,
    top: `${at.y - crop.y * fullHeight}px`,
    width: `${fullWidth}px`,
    height: `${fullHeight}px`,
    ...(node.adjust && { filter: adjustUrl(node.adjust) }),
  });
  box.append(image);
}

/** The rings of stroke `k`; the first of a node has the paint servers of all of them. */
function ringsElement(
  node: SceneNode,
  k: number,
  painted: Ring[],
  all: Ring[][],
  servers: FillServer[],
  image: FindImage,
) {
  const { width, height } = node.bounds;
  const first = all.findIndex((rings) => rings?.length) === k;
  const paints = first ? servers : [];
  const markup = paints.map((server) => serverMarkup(server, node.bounds, [0, 0, width, height], image));
  const svg = draw({
    tag: "svg",
    attributes: { class: `oc-rings oc-rings-${k}`, ...ringsBox(node) },
    children: markup.flatMap((one) => one ?? []),
  });
  const shown = ringDeclarations(node, k, painted);
  painted.forEach((ring, n) => {
    const path = draw(ringMarkup(ring, servers));
    path.setAttribute("class", `oc-ring-${n}`);
    apply(path, shown[n]);
    svg.append(path);
  });
  return svg;
}

/** An element for each of the `count` layers that some scene has in a place; `shown` are those of this. */
const layerElements = (name: string, count: null[] = [], shown: Declarations[]) =>
  count.map((_, k) => {
    const layer = document.createElement("div");
    layer.className = `oc-${name} oc-${name}-${k}`;
    apply(layer, shown[k] ?? { display: "none" });
    return layer;
  });

const placed = ({ x, y, width, height }: Bounds, from = { x: 0, y: 0 }): Declarations => ({
  left: `${x - from.x}px`,
  top: `${y - from.y}px`,
  width: `${width}px`,
  height: `${height}px`,
});

/** Paints `node`, whose `element` has everything in it, in its other places. */
function appendCopies(element: HTMLElement, node: SceneNode) {
  const own = [...element.children].filter((child) => !child.matches(".oc-picture"));
  const picture = element.querySelector(":scope > .oc-picture");
  for (const declarations of copyDeclarations(node)) {
    const copy = document.createElement("div");
    copy.className = "oc-copy";
    copy.setAttribute("aria-hidden", "true");
    apply(copy, declarations);
    copy.append(...own.map((child) => child.cloneNode(true)));
    // They are not the nodes themselves: nothing finds them, and no state is theirs.
    for (const inner of copy.querySelectorAll("[data-oc-id]")) inner.removeAttribute("data-oc-id");
    element.insertBefore(copy, picture);
  }
}

/** A mask and what is seen through it. */
interface Masked {
  mask: SceneNode;
  /** The `<svg>` of the mask. */
  content: Element;
  element: HTMLElement;
  /** What `element`, which holds the others, covers, in px of the scene. */
  area: Bounds;
}

/** By node, those that mask and those that are masked. */
function maskedGroups(scene: Scene, source: Omit<MaskSource, "children" | "index">) {
  const groups = new Map<string, Masked>();
  if (!scene.nodes.some((node) => node.isMask)) return groups;
  const children = childrenOf(scene.nodes);
  const index = new Map(scene.nodes.map((node, i) => [node.id, i]));
  for (const { mask, nodes } of [...children.values()].flatMap(runsOf)) {
    if (!mask) continue;
    const id = `oc-mask-${index.get(mask.id)}`;
    const area = areaOf(mask, children, backdropReach(nodes, children));
    const element = document.createElement("div");
    element.className = "oc-masked";
    element.style.mask = `url("#${id}")`;
    const content = maskElement(mask, id, area, { ...source, children, index });
    for (const node of [mask, ...nodes]) groups.set(node.id, { mask, content, element, area });
  }
  return groups;
}

export function buildSceneDom(
  scene: Scene,
  resources: Resources,
  strokeCounts: Map<string, number>,
  insetIds: Set<string>,
  image: FindImage,
  servers = fillServers(scene),
  dressed: Dressed = dressedNodes(scene),
): SceneDom {
  const { texts, lines, rings, layers, extraFills, casts, pictured, filters } = dressed;
  const root = document.createElement("div");
  root.className = "oc-scene";
  root.style.width = `${scene.provenance.viewport.width}px`;
  root.style.height = `${scene.provenance.viewport.height}px`;
  if (filters.length)
    root.append(draw({ tag: "svg", attributes: { class: "oc-defs", width: 0, height: 0 }, children: filters }));
  const ids = new Set(scene.nodes.map((node) => node.id));
  const byId = new Map(scene.nodes.map((node) => [node.id, node]));
  const areas = shapeAreas(scene.nodes);
  const elements = new Map<string, NodeElements>();
  const groups = maskedGroups(scene, { resources, servers, dressed, areas, image });
  // Scene order is paint order; a parent always precedes its children.
  for (const node of scene.nodes) {
    const parent =
      node.parentId && ids.has(node.parentId) ? byId.get(node.parentId)! : null;
    const element = document.createElement("div");
    element.className = `oc-node oc-kind-${node.kind}`;
    element.dataset.ocId = node.id;
    const group = groups.get(node.id);
    const through = group?.mask === node ? undefined : group;
    apply(element, {
      ...placed(node.bounds, through?.area ?? parent?.bounds),
      ...nodeDeclarations(node, image),
    });
    // Hidden nodes take no space and paint nothing; the element stays in the map.
    if (node.hidden) element.style.display = "none";
    const box = document.createElement("div");
    box.className = "oc-box";
    apply(box, boxDeclarations(node, image));
    // An image always clips to its rounded bounds, like renderer/paint.ts.
    if (node.clip || node.kind === "image") box.style.overflow = "hidden";
    const [counts, extra] = [layers.get(node.id), layersOf(node, image)];
    box.append(...layerElements("layer", counts?.fills, extra.fills));
    const own = servers.get(node.id) ?? [];
    if (node.kind === "text") {
      const look = texts.get(node.id);
      const dress = look && { look, servers: own, line: lines.get(node.id) ?? 0, image };
      if (!appendText(box, node, resources, dress)) placeholder(box, "[Missing font]");
    }
    if (node.kind === "image") imageContent(box, node, scene, resources);
    const looks = {
      extra: extraFills.get(node.id), casts: casts.get(node.id), area: areas.get(node.id),
    };
    const vector = appendVector(box, node, own, image, looks);
    if (insetIds.has(node.id)) {
      const inset=document.createElement("div"); inset.className="oc-inset";
      apply(inset,insetDeclarations(node)); box.append(inset);
    }
    box.append(...layerElements("above", counts?.above, extra.above));
    element.append(...layerElements("below", counts?.below, extra.below), box);
    const strokes = sceneStrokes(node);
    for (let k = 0; k < (strokeCounts.get(node.id) ?? 0); k++) {
      const stroke = document.createElement("div");
      stroke.className = `oc-stroke oc-stroke-${k}`;
      apply(stroke, strokeDeclarations(strokes[k], node.radius ?? 0, node.bounds, node.cornerSmoothing));
      element.append(stroke);
      const painted = rings.get(node.id)?.[k];
      if (painted) element.append(ringsElement(node, k, painted, rings.get(node.id)!, own, image));
    }
    if (pictured.has(node.id)) {
      const picture = document.createElement("div");
      picture.className = "oc-picture";
      const shown = pictureDeclarations(node, image.made);
      apply(picture, shown);
      // What it stands for is there, but not seen.
      if (shown.display !== "none") element.dataset.ocPictured = "";
      element.append(picture);
    }
    const container = parent ? elements.get(parent.id)!.box : root;
    if (through) through.element.append(element);
    else if (!group) container.append(element);
    else {
      // In its place there is what is seen through it.
      apply(group.element, placed(group.area, parent?.bounds));
      container.append(group.content, group.element);
    }
    elements.set(node.id, { node: element, box, paint: box, ...vector });
  }
  // What is in them first, copies too.
  for (const node of scene.nodes.filter((node) => node.repeat).reverse())
    appendCopies(elements.get(node.id)!.node, node);
  return { root, elements };
}
