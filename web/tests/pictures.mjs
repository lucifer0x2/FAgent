// One design in all three pictures: the server's PNG, drawn by Vello, against its SVG file and the
// HTML preview in a real Chromium, at rest, hovered and pressed. Requires target/debug/fagent-server and
// web/dist. `KEEP=<folder>` writes the pictures there, and the scenes of the states.
import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { decodePNG, encodePNG } from "../../spikes/native-paint-parity/png.mjs";
import { connectMcp, json, waitFor } from "../../spikes/e2e/protocol.mjs";
import { startServer } from "../../spikes/e2e/server.mjs";

process.env.PLAYWRIGHT_BROWSERS_PATH ??= fileURLToPath(
  new URL("../../.runtime/browsers", import.meta.url),
);
process.env.RENDER_BACKEND = "vello";
const { chromium } = await import("playwright");

const FRAME = "design";
const SCALE = 2;
/** What nodes that show a state in the preview begin with. */
const STATES = { hover: "hover-", pressed: "press-" };

/** Quarters of 20 × 10 pixels: red, green, blue, and yellow at half its alpha. */
export function photo() {
  const colors = [[255, 0, 0, 255], [0, 200, 0, 255], [0, 0, 255, 255], [255, 200, 0, 128]];
  const data = Buffer.alloc(40 * 20 * 4);
  for (let y = 0; y < 20; y++)
    for (let x = 0; x < 40; x++)
      data.set(colors[(y < 10 ? 0 : 2) + (x < 20 ? 0 : 1)], (y * 40 + x) * 4);
  return encodePNG({ width: 40, height: 20, data });
}

/** Of a node's box: the share of pixels off by more than 16 of 255, the mean difference, and the largest. */
function apart(a, b, { x, y, width, height }) {
  let [off, sum, largest] = [0, 0, 0];
  const at = [x, y, width, height].map((v) => v * SCALE);
  for (let row = at[1]; row < at[1] + at[3]; row++)
    for (let column = at[0]; column < at[0] + at[2]; column++) {
      const i = (row * a.width + column) * 4;
      const most = Math.max(...[0, 1, 2].map((k) => Math.abs(a.data[i + k] - b.data[i + k])));
      if (most > 16) off++;
      sum += most;
      largest = Math.max(largest, most);
    }
  const pixels = at[2] * at[3];
  return { off: off / pixels, mean: sum / pixels, largest };
}

/**
 * `design(assetId)` gives the nodes of a white frame and its size, those in another node with its ID as
 * `parent`; nodes whose ID starts with `hover-` are pointed at one by one, and those with `press-` pressed.
 * One that draws out of its box has the `area` to look at. `codes` are the diagnostics of the SVG file;
 * `allowed(name, id)` is how much of a node may be `off`, its `mean` and, if it says so, its `largest`
 * difference. `inspect(page, scene)` looks at the preview.
 * `fonts` are imported first, as items of `import_assets`. `image` is a PNG, `photo` when left out.
 */
export async function comparePictures({ name, design, codes, allowed, inspect, fonts = [], image = photo() }) {
  const root = await mkdtemp(join(tmpdir(), `fagent-${name}-`));
  const server = await startServer(root);
  let browser;
  try {
    const mcp = await connectMcp(server.base);
    const call = async (tool, args) => {
      const answer = await mcp.call(tool, args);
      assert.equal(answer.error, undefined, JSON.stringify(answer));
      return answer;
    };
    const { projectId } = await call("create_project", { slug: name, name });
    const { asset } = await call("import_asset", {
      projectId, expectedRevision: 0, idempotencyKey: "photo", mediaType: "image/png",
      base64: image.toString("base64"),
    });
    for (const [i, item] of fonts.entries())
      await call("import_asset", { projectId, expectedRevision: 1 + i, idempotencyKey: `font-${i}`, ...item });
    const { nodes, size: [width, height] } = design(asset.id);
    const create = (id, kind, parentId, props) => ({ op: "create_node", id, kind, parentId, props });
    const operations = [
      create("page", "page", null, {}),
      create(FRAME, "frame", "page", { width, height, fill: "#ffffff", layout: { mode: "free" } }),
      ...nodes.map(({ id, kind, parent = FRAME, props }) => create(id, kind, parent, props)),
    ];
    let revision = 1 + fonts.length;
    // A batch has at most 500.
    for (let from = 0; from < operations.length; from += 500)
      ({ committedRevision: revision } = await call("apply_batch", {
        projectId, expectedRevision: revision, idempotencyKey: `design-${from}`,
        operations: operations.slice(from, from + 500),
      }));
    // A busy machine may take longer than one call waits.
    const exported = await waitFor(async () => {
      const { exports: [item] } = await call("export_nodes", {
        projectId, nodeIds: [FRAME], settings: [{ scale: SCALE }, { format: "svg" }],
      });
      return item.status !== "pending" && item;
    }, "the export");
    assert.equal(exported.status, "ready", JSON.stringify(exported));
    assert.deepEqual(exported.files.map((file) => file.diagnostics), [undefined, codes]);
    const [png, svg] = await Promise.all(
      exported.files.map(async (file) => Buffer.from(await (await fetch(file.url)).arrayBuffer())),
    );
    const inState = {};
    const own = nodes.filter((node) => !node.parent);
    for (const [state, prefix] of Object.entries(STATES)) {
      const list = own.filter(({ id }) => id.startsWith(prefix));
      if (!list.length) continue;
      const { jobId } = await call("render_frame", {
        projectId, revision, frameId: FRAME, state, scale: SCALE, viewport: { width, height },
      });
      const { scene } = await waitFor(async () => {
        const now = await json(server.base, `/api/v1/jobs/${jobId}`);
        assert.notEqual(now.status, "failed", JSON.stringify(now.error));
        return now.status === "ready" && now;
      }, `the ${state} picture`);
      const image = await fetch(new URL(`/api/v1/jobs/${jobId}/image`, server.base));
      inState[state] = { list, scene, png: Buffer.from(await image.arrayBuffer()) };
    }
    const drawn = JSON.stringify(nodes).includes(asset.id) ? [asset.id] : [];
    for (const { scene } of Object.values(inState))
      assert.deepEqual(scene.assets.map(({ id }) => id), drawn);
    await mcp.close();

    browser = await chromium.launch();
    const page = await browser.newPage({
      viewport: { width: width + 200, height: height + 200 }, deviceScaleFactor: SCALE,
    });
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.setContent(
      `<body style="margin:0"><img src="data:image/svg+xml;base64,${svg.toString("base64")}"></body>`,
    );
    await page.waitForFunction(() => document.images[0].complete && document.images[0].naturalWidth > 0);
    const clip = { x: 0, y: 0, width, height };
    const pictures = { svg: await page.screenshot({ clip }) };
    await page.goto(`${server.base}/preview?project=${projectId}&frame=${FRAME}`);
    const frame = page.locator(".oc-scene");
    await frame.waitFor();
    // At a whole pixel, whatever the size of the stage.
    await page.addStyleTag({
      content: ".pv-host { position: fixed; z-index: 9; transform: none !important }",
    });
    // Chromium keeps SVG masks where they were, half a pixel off, unless their elements are new.
    await page.evaluate(() => {
      const host = document.querySelector(".pv-host");
      host.style.display = "none";
      host.getBoundingClientRect();
      host.style.display = "";
    });
    await page.evaluate(() => Promise.all([...document.images].map((image) => image.decode())));
    await page.mouse.move(0, 0);
    pictures.preview = await page.screenshot({ clip });
    await inspect?.(page, Object.values(inState)[0]?.scene);
    const folder = process.env.KEEP;
    if (folder) {
      for (const [kind, picture] of Object.entries({ ...pictures, vello: png }))
        await writeFile(join(folder, `${name}-${kind}.png`), picture);
      for (const [state, { scene, png }] of Object.entries(inState)) {
        await writeFile(join(folder, `${name}-${state}.png`), png);
        await writeFile(join(folder, `${name}-${state}.json`), JSON.stringify(scene));
      }
    }

    const failures = [];
    const check = (picture, found, wanted, list) => {
      for (const { id, props, area = props } of list) {
        const { off, mean, largest } = apart(found, wanted, area);
        console.log(`${picture.padEnd(8)}${id.padEnd(24)}${(off * 100).toFixed(2)} %  ${mean.toFixed(2)}  ${largest}`);
        const most = allowed(picture, id);
        if (off > most.off || mean > most.mean || largest > (most.largest ?? 255)) failures.push(`${picture} ${id}`);
      }
    };
    const vello = decodePNG(png);
    for (const [kind, picture] of Object.entries(pictures)) check(kind, decodePNG(picture), vello, own);
    for (const [state, { list, png }] of Object.entries(inState)) {
      for (const node of list) {
        const { x, y, width, height } = node.props;
        await page.mouse.move(x + width / 2, y + height / 2);
        if (state === "pressed") await page.mouse.down();
        const shown = decodePNG(await page.screenshot({ clip }));
        check(state, shown, decodePNG(png), [node]);
        if (state === "pressed") await page.mouse.up();
      }
    }
    assert.deepEqual(failures, []);
    assert.deepEqual(errors, []);
  } finally {
    await browser?.close();
    await server.stop();
    await rm(root, { recursive: true, force: true });
  }
}
