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
 *     .oc-picture          in place of all of these, for effects on whole pixels
 */
import { placeImage } from "../../../renderer/image-fit";
import { appendText } from "./textContent";
import type { Resources, Scene, SceneNode } from "../../../renderer/types";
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
import { appendVector, draw } from "./vectorContent";
import { fillServers, type FillServer } from "./vectorPaint";
import { serverMarkup } from "./vectorServer";
import type { FindImage } from "./fillStyle";
import { ringDeclarations, ringMarkup, type Ring } from "./strokeRing";
import { dressedNodes, type Dressed } from "./dressed";
import { pictureDeclarations } from "./made";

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
    attributes: { class: `oc-rings oc-rings-${k}`, width, height },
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

export function buildSceneDom(
  scene: Scene,
  resources: Resources,
  strokeCounts: Map<string, number>,
  insetIds: Set<string>,
  image: FindImage,
  servers = fillServers(scene),
  {
    texts,
    lines,
    rings,
    layers,
    extraFills,
    casts,
    pictured,
    filters,
  }: Dressed = dressedNodes(scene),
): SceneDom {
  const root = document.createElement("div");
  root.className = "oc-scene";
  root.style.width = `${scene.provenance.viewport.width}px`;
  root.style.height = `${scene.provenance.viewport.height}px`;
  const ids = new Set(scene.nodes.map((node) => node.id));
  const byId = new Map(scene.nodes.map((node) => [node.id, node]));
  if (filters.length)
    root.append(draw({ tag: "svg", attributes: { class: "oc-filters" }, children: filters }));
  const elements = new Map<string, NodeElements>();
  // Scene order is paint order; a parent always precedes its children.
  for (const node of scene.nodes) {
    const parent =
      node.parentId && ids.has(node.parentId) ? byId.get(node.parentId)! : null;
    const element = document.createElement("div");
    element.className = `oc-node oc-kind-${node.kind}`;
    element.dataset.ocId = node.id;
    apply(element, {
      left: `${node.bounds.x - (parent?.bounds.x ?? 0)}px`,
      top: `${node.bounds.y - (parent?.bounds.y ?? 0)}px`,
      width: `${node.bounds.width}px`,
      height: `${node.bounds.height}px`,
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
    const looks = { extra: extraFills.get(node.id), casts: casts.get(node.id) };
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
    (parent ? elements.get(parent.id)!.box : root).append(element);
    elements.set(node.id, { node: element, box, paint: box, ...vector });
  }
  return { root, elements };
}
