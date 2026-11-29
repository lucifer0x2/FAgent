import assert from "node:assert/strict";
import test from "node:test";
import { wireMotion } from "../src/preview/motion.ts";
import { tokenTable } from "../src/preview/tokens.ts";
import type { NodeMotion } from "../src/preview/model.ts";
import type { NodeElements, SceneDom } from "../src/preview/sceneDom.ts";
import type { Scene } from "../../renderer/types.ts";

/** Records listeners; the motion wiring needs nothing else from an element before playing. */
function element() {
  const listeners: string[] = [];
  return {
    listeners,
    addEventListener: (type: string) => listeners.push(type),
    removeEventListener: () => {},
    classList: { add: () => {} },
  };
}

test("a hidden hover trigger skips its animation with a warning, like a missing one", () => {
  const ids = ["card", "ghost", "button"];
  const fakes = new Map(ids.map((id) => [id, element()]));
  const dom = {
    root: element(),
    elements: new Map(
      ids.map((id) => [id, { node: fakes.get(id), box: element() } as unknown as NodeElements]),
    ),
  } as unknown as SceneDom;
  const scene = {
    provenance: { theme: "default" },
    nodes: [
      { id: "card", kind: "frame", opacity: 1, fill: "#ffffff" },
      { id: "ghost", kind: "frame", opacity: 1, fill: "#ffffff", hidden: true },
      { id: "button", kind: "frame", opacity: 1, fill: "#ffffff" },
    ],
  } as unknown as Scene;
  const hover = (name: string, triggerNodeId: string) => ({
    name,
    on: "hover" as const,
    triggerNodeId,
    duration: 200,
    keyframes: [{ opacity: 0.5 }],
  });
  const motion = new Map<string, NodeMotion>([
    ["card", { animations: [hover("fade", "ghost"), hover("lift", "button")], links: [] }],
  ]);
  const controller = wireMotion(dom, scene, motion, tokenTable([], []), {
    reducedMotion: false,
    onLink: () => {},
  });
  assert.deepEqual(controller.warnings, [
    'card:fade: hover trigger "ghost" is hidden (visible:false) in the preview; animation skipped',
  ]);
  assert.deepEqual(fakes.get("ghost")!.listeners, []);
  assert.deepEqual(fakes.get("button")!.listeners, ["pointerenter", "pointerleave"]);
  controller.dispose();
});
