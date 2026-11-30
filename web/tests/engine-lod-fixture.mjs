// Seeds large boards for engine-lod.mjs (Task 52 phase 3) through MCP on a temporary backend:
// two component masters on their own page (Card: 6 nodes; Section: a heading and 8 Card
// instances, 50 nodes expanded) and screens on the board page, each one authored frame, a
// hero text and `sections` Section instances (2 + 50 × sections nodes expanded). So a board
// of ~50k expanded nodes takes ~2k operations and ~200k takes ~6k (500 per batch).
// The server caps a project at 200,000 expanded nodes (`MAX_NODES` in scene-input), so a
// 1M board cannot be seeded without a bench-only build of the server and the engine.
import { connectMcp } from "../../spikes/e2e/protocol.mjs";

const node = (id, kind, parentId, props) => ({ op: "create_node", id, kind, parentId, props });
const text = (id, parentId, x, y, width, size, value, fill = "#1d2433") =>
  node(id, "text", parentId, {
    name: id, text: value, x, y, width, height: "hug",
    fontId: "font_bundled", fontSize: size, lineHeight: Math.round(size * 1.4), fill,
  });
const COPY =
  "Plan, review and ship design changes with live previews, shared tokens and precise layout.";
const SECTION = { width: 1344, height: 600, pitch: 640 };
/** Expanded nodes: Card master, Section master, one screen frame. */
export const CARD_NODES = 6;
export const SECTION_NODES = 2 + 8 * CARD_NODES;
export const screenNodes = (sections) => 2 + sections * SECTION_NODES;

/** Board shapes: frames × sections per frame. */
export const BOARDS = {
  "50k": { frames: 490, sections: 2 },
  "200k": { frames: 980, sections: 4 },
};

function masterOps() {
  const ops = [
    node("components", "page", null, { name: "Components" }),
    node("card", "frame", "components", {
      name: "Card", component: { name: "Card" }, width: 300, height: 250, radius: 12,
      fill: "#ffffff", stroke: { color: "#c9d3e0", width: 1 },
      shadow: [{ x: 0, y: 4, blur: 12, color: "#1d2433" }],
    }),
    node("card-media", "rectangle", "card", {
      name: "Media", x: 8, y: 8, width: 284, height: 110, radius: 8, fill: "#dbe8ef",
    }),
    text("card-title", "card", 12, 128, 276, 16, "Card title"),
    text("card-body", "card", 12, 156, 276, 12, COPY, "#505b6b"),
    node("card-cta", "rectangle", "card", {
      name: "Button", x: 12, y: 206, width: 96, height: 30, radius: 6, fill: "#1672e8",
    }),
    text("card-cta-label", "card", 24, 213, 72, 12, "Open", "#ffffff"),
    node("section", "frame", "components", {
      name: "Section", component: { name: "Section" }, x: 400, width: SECTION.width,
      height: SECTION.height, radius: 16, fill: "#eef3f8", stroke: { color: "#d9dfe8", width: 1 },
    }),
    text("section-heading", "section", 24, 20, 800, 22, "Section heading"),
  ];
  for (let i = 0; i < 8; i++)
    ops.push(
      node(`section-card-${i}`, "instance", "section", {
        componentId: "card", x: 24 + (i % 4) * 328, y: 64 + Math.floor(i / 4) * 266,
      }),
    );
  return ops;
}

function screenOps(index, sections) {
  const id = `screen-${index}`;
  const ops = [
    node(id, "frame", "page", {
      name: `Screen ${index + 1}`, width: 1440, height: 140 + sections * SECTION.pitch,
      fill: "#ffffff",
    }),
    text(`${id}-hero`, id, 96, 48, 900, 40, `Screen ${index + 1} — product overview`),
  ];
  for (let s = 0; s < sections; s++)
    ops.push(
      node(`${id}-s${s}`, "instance", id, {
        componentId: "section", x: 48, y: 140 + s * SECTION.pitch,
        ...(s % 2 ? { fill: "#f6f8fb" } : {}),
      }),
    );
  return ops;
}

/** Creates one board project; returns its ID, revision, node counts and seed timing. */
export async function seedBoard(base, name, { frames, sections }) {
  const started = performance.now();
  const mcp = await connectMcp(base);
  try {
    const { projectId } = await mcp.call("create_project", {
      slug: `lod-${name}`, name: `LOD board ${name}`,
    });
    const ops = [...masterOps(), node("page", "page", null, { name: "Board" })];
    for (let i = 0; i < frames; i++) ops.push(...screenOps(i, sections));
    let revision = 0;
    let batches = 0;
    for (let offset = 0; offset < ops.length; offset += 500) {
      const result = await mcp.call("apply_batch", {
        projectId, expectedRevision: revision, idempotencyKey: `seed-${offset}`,
        operations: ops.slice(offset, offset + 500),
      });
      revision = result.committedRevision;
      batches++;
    }
    return {
      projectId,
      revision,
      frames,
      operations: ops.length,
      batches,
      /** Board page, expanded: what the viewer draws. */
      nodes: frames * screenNodes(sections),
      seedMs: Math.round(performance.now() - started),
    };
  } finally {
    await mcp.close();
  }
}
