// The 12-frame board of web/tests/repaint-fixture.mjs as PNGs of a chromium and of a vello server
// (MCP render_frame), compared frame by frame with compare.mjs. See README.md, "Board".
// Usage: node spikes/native-paint-parity/board.mjs
//   Needs a release server (REPAINT_SERVER_BIN, default target/release/fagent-server) and, for its
//   chromium run, release layout-step (FAGENT_LAYOUT_BIN), renderer/dist and .runtime/browsers.
//   → out/board-<time>/{frame-N-chromium.png,frame-N-vello.png,frame-N-diff.png,report.json}
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { HEIGHTS, killBackends, seedProject, startBackend } from "../../web/tests/repaint-fixture.mjs";
import { connectMcp } from "../e2e/protocol.mjs";
import { compare, gate } from "./compare.mjs";
import { decodePNG, encodePNG } from "./png.mjs";

const here = fileURLToPath(new URL(".", import.meta.url)), root = join(here, "../..");
process.env.REPAINT_SERVER_BIN ??= join(root, "target/release/fagent-server");
const out = join(here, "out", `board-${new Date().toISOString().replaceAll(":", "-")}`);

/** The PNG and the scene of every frame, from a temporary server with this backend. */
async function renderBoard(backend) {
  const server = await startBackend({
    RENDER_BACKEND: backend,
    FAGENT_LAYOUT_BIN: process.env.FAGENT_LAYOUT_BIN ?? join(root, "target/release/layout-step"),
    PLAYWRIGHT_BROWSERS_PATH: process.env.PLAYWRIGHT_BROWSERS_PATH ?? join(root, ".runtime/browsers"),
  });
  try {
    const project = await seedProject(server.base), mcp = await connectMcp(server.base), frames = [];
    for (const [i, height] of HEIGHTS.entries()) {
      let job = await mcp.call("render_frame", { projectId: project.projectId, revision: project.revision,
        frameId: `frame-${i}`, viewport: { width: 1440, height } });
      while (job.status === "pending")
        job = await mcp.call("render_frame", { projectId: project.projectId, jobId: job.jobId, waitMs: 10_000 });
      if (job.status !== "ready") throw Error(`${backend} frame-${i}: ${JSON.stringify(job.error)}`);
      const png = Buffer.from(await (await fetch(new URL(job.imageUrl, server.base))).arrayBuffer());
      const { scene } = await (await fetch(new URL(`/api/v1/jobs/${job.jobId}`, server.base))).json();
      await writeFile(join(out, `frame-${i}-${backend}.png`), png);
      frames.push({ image: decodePNG(png), scene });
    }
    await mcp.close(); await project.close();
    return frames;
  } finally { await server.stop(); }
}

/** Per kind of node: the pixels whose topmost node has it, and how many of them are off. */
function byKind(scene, a, b, kinds) {
  const owner = new Uint8Array(a.width * a.height), names = [...new Set(scene.nodes.map(node => node.kind))];
  for (const { kind, bounds } of scene.nodes) {
    const [left, right] = [bounds.x, bounds.x + bounds.width].map(x => Math.min(a.width, Math.max(0, Math.round(x))));
    const [top, bottom] = [bounds.y, bounds.y + bounds.height].map(y => Math.min(a.height, Math.max(0, Math.round(y))));
    for (let y = top; y < bottom; y++) owner.fill(names.indexOf(kind), y * a.width + left, y * a.width + right);
  }
  for (const [p, index] of owner.entries()) {
    const entry = (kinds[names[index]] ??= { pixels: 0, off: 0 });
    entry.pixels++;
    if ([0, 1, 2, 3].some(c => Math.abs(a.data[p * 4 + c] - b.data[p * 4 + c]) > gate.channelDeltaExclusive)) entry.off++;
  }
}

for (const [signal, code] of [["SIGINT", 130], ["SIGTERM", 143]])
  process.once(signal, () => { killBackends(); process.exit(code); });
await mkdir(out, { recursive: true });
// When one server fails, the other one would outlive this script.
const [chromium, vello] = await Promise.all([renderBoard("chromium"), renderBoard("vello")]).finally(killBackends);
const frames = [], kinds = {};
for (const [i, height] of HEIGHTS.entries()) {
  const a = chromium[i].image, b = vello[i].image;
  const { report, diff } = compare(a, b, { category: "text" });
  byKind(vello[i].scene, a, b, kinds);
  await writeFile(join(out, `frame-${i}-diff.png`), encodePNG(diff));
  frames.push({ frame: `frame-${i}`, height, ...report });
}
await writeFile(join(out, "report.json"), JSON.stringify({ gate, frames, kinds }, null, 2) + "\n");
const percent = fraction => `${(fraction * 100).toFixed(2)} %`;
for (const { frame, height, totalPixels, visibleStraight: m } of frames)
  console.log(`${frame} 1440×${height}: ${percent(m.pixelsOver8 / totalPixels)} of the pixels off by more than ` +
    `${gate.channelDeltaExclusive}/255, at most ${m.maxDelta}, mean ${m.meanChannelDelta.toFixed(3)}`);
const total = key => frames.reduce((sum, frame) => sum + key(frame), 0), pixels = total(f => f.totalPixels);
console.log(`Board: ${percent(total(f => f.visibleStraight.pixelsOver8) / pixels)}, of which under a node of the kind`);
for (const [kind, k] of Object.entries(kinds))
  console.log(`  ${kind}: ${percent(k.off / pixels)}; it covers ${percent(k.pixels / pixels)}, ${percent(k.off / k.pixels)} of that is off`);
console.log(out);
