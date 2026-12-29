// Vectors (Task 61, phase 2, AC 7): one MCP session on a real server draws the 14 icons, each a
// component of its own (phase 3), looks at them with `preview`, renders, inspects and exports. A
// `vello` server draws all of them; a `chromium` server with its worker says VECTOR_NOT_DRAWN
// wherever it hands out a picture.
// Usage: node spikes/vector-parity/session.mjs vello|chromium [--keep]   (see README.md)
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { connectMcp } from "../e2e/protocol.mjs";
import { startServer, workspace } from "../e2e/server.mjs";
import { decodePNG } from "../native-paint-parity/png.mjs";

const [backend, keep] = process.argv.slice(2);
assert.ok(["vello", "chromium"].includes(backend), "usage: session.mjs vello|chromium [--keep]");
process.env.RENDER_BACKEND = backend;
process.env.PLAYWRIGHT_BROWSERS_PATH ??= join(workspace, ".runtime/browsers");
const drawn = backend === "vello";
const CODE = "VECTOR_NOT_DRAWN";
const COLUMNS = 7, CELL = 40;

const icons = JSON.parse(await readFile(join(workspace, "crates/vector/fixtures/icons.json"), "utf8"));
const value = (json) => JSON.stringify(json);
const line = (icon) => {
  const paint = icon.strokeWidth ? `stroke=$ink,${icon.strokeWidth}` : "fill=$ink";
  const rule = icon.fillRule ? ` fillRule=${icon.fillRule}` : "";
  const box = icon.viewBox.join(",");
  return `    icon#${icon.name} 24x24 viewBox=${box}${rule} ${paint} path=${value(icon.parts ?? icon.d)}`;
};
const size = [COLUMNS * CELL, Math.ceil(icons.length / COLUMNS) * CELL];
const source = [
  "@token ink #17324d",
  "page#home",
  `  frame#icons w=${size[0]} h=hug row wrap p=8 gap=16 fill=#ffffff`,
  ...icons.map(line),
].join("\n");

/** Pixels of icon `index` that are not the frame's white. */
function ink(picture, index, scale) {
  const [left, top] = [8 + (index % COLUMNS) * CELL, 8 + Math.floor(index / COLUMNS) * CELL];
  let count = 0;
  for (let y = top * scale; y < (top + 24) * scale; y++)
    for (let x = left * scale; x < (left + 24) * scale; x++) {
      const at = (y * picture.width + x) * 4;
      if (picture.data[at] < 200) count++;
    }
  return count;
}

const folder = await mkdtemp(join(tmpdir(), "vector-session-"));
const server = await startServer(join(folder, "data"));
const report = [];
/** The messages of one place, which have the code exactly once on a server that draws none. */
function told(place, list) {
  const messages = (list ?? []).map((entry) => (typeof entry === "string" ? entry : value(entry)));
  const found = messages.filter((message) => message.includes(CODE));
  assert.equal(found.length, drawn ? 0 : 1, `${place}: ${value(messages)}`);
  report.push(`${place}: ${found[0] ?? "nothing about vectors"}`);
}
const bytes = async (url) => Buffer.from(await (await fetch(url)).arrayBuffer());
const save = (name, data) => writeFile(join(folder, name), data);

try {
  const mcp = await connectMcp(server.base);
  const { projectId } = await mcp.call("create_project", { slug: "icons", name: "Icons" });

  // Draw and look, in one call.
  const made = await mcp.call("apply_batch", { projectId, idempotencyKey: "draw", source, preview: 1024 });
  assert.equal(made.committedRevision, 1);
  told("warnings of the preview of apply_batch", made.preview.warnings.items);
  const revision = made.committedRevision;

  // The picture itself: every icon has ink, or none has.
  const at = { projectId, revision, frameId: "icons", viewport: { width: size[0], height: size[1] } };
  const job = await mcp.call("render_frame", { ...at, waitMs: 10_000 });
  assert.equal(job.status, "ready", value(job));
  told("diagnostics of render_frame", job.diagnostics ?? job.scene?.diagnostics);
  const png = await bytes(job.imageUrl);
  await save("icons.png", png);
  const picture = decodePNG(png);
  icons.forEach((icon, index) => {
    const count = ink(picture, index, 1);
    assert.ok(drawn ? count > 20 : count === 0, `${icon.name}: ${count} px`);
  });
  report.push(`render_frame: ${drawn ? "ink in all 14 icons" : "no ink where the 14 icons are"}`);

  const layout = await mcp.call("inspect_layout", { ...at, waitMs: 10_000 });
  told("diagnostics of inspect_layout", layout.diagnostics);

  const seen = await mcp.call("export_nodes", { projectId, revision, nodeIds: ["icons"], preview: 512 });
  told("warnings of the preview of export_nodes", seen.preview.warnings.items);

  // Files: the PNG says it, the SVG has the icon as it was written.
  const name = "lucide-search";
  const icon = icons.find((entry) => entry.name === name);
  const settings = [{ format: "svg" }, { scale: 1 }, { scale: 2 }];
  const { exports } = await mcp.call("export_nodes", { projectId, revision, nodeIds: [name], settings });
  const [svg, ...pngs] = exports[0].files;
  for (const file of pngs) told(`diagnostics of ${file.fileName}`, file.diagnostics);
  assert.equal(svg.diagnostics, undefined, value(svg));
  const markup = (await bytes(svg.url)).toString();
  await save(`${name}.svg`, markup);
  assert.equal(markup.match(/<svg/g).length, 1, markup);
  assert.ok(markup.includes(`viewBox="${icon.viewBox.join(" ")}"`), markup);
  assert.ok(markup.includes(icon.d), markup);
  report.push(`${svg.fileName}: one <svg> with the icon's viewBox and path, ${markup.length} B`);

  // Reading it back costs no path data.
  const read = await mcp.call("get_design_context", { projectId, frameId: "icons", nodeFormat: "ocd" });
  const listed = read.source.match(/^ +icon#\S+ .*\/\/ path=\d+B(\/\d+)?$/gm);
  assert.equal(listed?.length, icons.length, read.source);
  assert.ok(!read.source.includes(icon.d));
  report.push(`get_design_context: ${read.source.length} B for 14 icons with ${value(icons).length} B of path data`);
  await mcp.close();
} finally {
  await server.stop();
  if (keep) console.log(`kept ${folder}`);
  else await rm(folder, { recursive: true });
}
console.log(`${backend}\n  ${report.join("\n  ")}`);
