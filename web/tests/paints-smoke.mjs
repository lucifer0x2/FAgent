// Every kind of paint (Task 65, P1) in all three pictures, for boxes and icons: the server's PNG,
// drawn by Vello, against its SVG file and the HTML preview in a real Chromium, at rest and hovered.
// Requires target/debug/fagent-server and web/dist. `KEEP=<folder>` writes the pictures there.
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

const FRAME = "paints";
const SCALE = 2;
const [COLUMNS, WIDTH, HEIGHT, GAP] = [5, 120, 84, 12];

/** Quarters of 20 × 10 pixels: red, green, blue, and yellow at half its alpha. */
function photo() {
  const colors = [[255, 0, 0, 255], [0, 200, 0, 255], [0, 0, 255, 255], [255, 200, 0, 128]];
  const data = Buffer.alloc(40 * 20 * 4);
  for (let y = 0; y < 20; y++)
    for (let x = 0; x < 40; x++)
      data.set(colors[(y < 10 ? 0 : 2) + (x < 20 ? 0 : 1)], (y * 40 + x) * 4);
  return encodePNG({ width: 40, height: 20, data });
}

const two = [[0, "#ffffff"], [0.5, "#ff2d55"], [1, "#13182a"]];
const fade = [[0, "#7a2ad0"], [1, "#7a2ad000"]];
const palette = [[0, "#ff2d55"], [0.33, "#ffcc00"], [0.66, "#34c759"], [1, "#ff2d55"]];
const crop = { x: 0.25, y: 0.25, width: 0.5, height: 0.5 };
const paints = (assetId) => {
  const image = (more) => ({ type: "image", assetId, ...more });
  return {
    linear: { type: "linear", angle: 30, stops: two },
    handles: { type: "linear", from: [0.2, 0.1], to: [0.7, 0.9], stops: two },
    radial: { type: "radial", radius: [60, 20], angle: 35, stops: two },
    conic: { type: "conic", stops: palette },
    "conic-fade": { type: "conic", angle: -60, center: [0.3, 0.8], stops: fade },
    diamond: { type: "diamond", stops: two },
    "diamond-turned": { type: "diamond", center: [0.3, 0.35], radius: [60, 40], angle: 25, stops: two },
    "diamond-fade": { type: "diamond", stops: fade },
    cover: image({}),
    contain: image({ fit: "contain" }),
    fit: image({ fit: "fit" }),
    crop: image({ crop }),
    "crop-fit": image({ fit: "fit", crop }),
    tile: image({ fit: "tile" }),
    "tile-small": image({ fit: "tile", scale: 0.77 }),
  };
};
/** A ring over most of a 24 × 24 view box, and a square with a color of its own. */
const ICON = {
  viewBox: [24, 24],
  path: [
    { d: "M12 1a11 11 0 1 0 0 22a11 11 0 1 0 0-22zM12 7a5 5 0 1 1 0 10a5 5 0 1 1 0-10z", fillRule: "evenodd" },
    { d: "M10 10h4v4h-4z", fill: "#13182a" },
  ],
};

function design(assetId) {
  const all = Object.entries(paints(assetId));
  const nodes = [
    ...all.map(([id, fill]) => ({ id, kind: "rectangle", props: { fill, radius: [16, 16, 4, 16] } })),
    ...all.map(([id, fill]) => ({ id: `icon-${id}`, kind: "vector", props: { ...ICON, fill } })),
    // At rest a color; what the pointer brings is nowhere else in the frame.
    ...["conic", "tile"].flatMap((id) => {
      const states = { hover: { fill: paints(assetId)[id] } };
      return [
        { id: `hover-${id}`, kind: "rectangle", props: { fill: "#cbd5e1", states } },
        { id: `hover-icon-${id}`, kind: "vector", props: { ...ICON, fill: "#cbd5e1", states } },
      ];
    }),
  ].map((node, i) => {
    const x = GAP + (i % COLUMNS) * (WIDTH + GAP);
    const y = GAP + Math.floor(i / COLUMNS) * (HEIGHT + GAP);
    return { ...node, props: { ...node.props, x, y, width: WIDTH, height: HEIGHT } };
  });
  const rows = Math.ceil(nodes.length / COLUMNS);
  const size = [GAP + COLUMNS * (WIDTH + GAP), GAP + rows * (HEIGHT + GAP)];
  return { nodes, size };
}

/** Of a node's box: the share of pixels off by more than 16 of 255, and the mean difference. */
function apart(a, b, { x, y, width, height }) {
  let [off, sum] = [0, 0];
  const at = [x, y, width, height].map((v) => v * SCALE);
  for (let row = at[1]; row < at[1] + at[3]; row++)
    for (let column = at[0]; column < at[0] + at[2]; column++) {
      const i = (row * a.width + column) * 4;
      const most = Math.max(...[0, 1, 2].map((k) => Math.abs(a.data[i + k] - b.data[i + k])));
      if (most > 16) off++;
      sum += most;
    }
  const pixels = at[2] * at[3];
  return { off: off / pixels, mean: sum / pixels };
}

const root = await mkdtemp(join(tmpdir(), "fagent-paints-"));
const server = await startServer(root);
let browser;
try {
  const mcp = await connectMcp(server.base);
  const call = async (name, args) => {
    const answer = await mcp.call(name, args);
    assert.equal(answer.error, undefined, JSON.stringify(answer));
    return answer;
  };
  const { projectId } = await call("create_project", { slug: "paints", name: "Paints" });
  const { asset } = await call("import_asset", {
    projectId, expectedRevision: 0, idempotencyKey: "photo", mediaType: "image/png",
    base64: photo().toString("base64"),
  });
  const { nodes, size: [width, height] } = design(asset.id);
  const create = (id, kind, parentId, props) => ({ op: "create_node", id, kind, parentId, props });
  const { committedRevision: revision } = await call("apply_batch", {
    projectId, expectedRevision: 1, idempotencyKey: "design",
    operations: [
      create("page", "page", null, {}),
      create(FRAME, "frame", "page", { width, height, fill: "#ffffff", layout: { mode: "free" } }),
      ...nodes.map(({ id, kind, props }) => create(id, kind, FRAME, props)),
    ],
  });
  const { exports: [exported] } = await call("export_nodes", {
    projectId, nodeIds: [FRAME], settings: [{ scale: SCALE }, { format: "svg" }],
  });
  assert.equal(exported.status, "ready", JSON.stringify(exported));
  assert.deepEqual(exported.files.map((file) => file.diagnostics), [undefined, ["SVG_PAINT_APPROXIMATED"]]);
  const [png, svg] = await Promise.all(
    exported.files.map(async (file) => Buffer.from(await (await fetch(file.url)).arrayBuffer())),
  );
  const { jobId } = await call("render_frame", {
    projectId, revision, frameId: FRAME, state: "hover", scale: SCALE, viewport: { width, height },
  });
  const job = await waitFor(async () => {
    const now = await json(server.base, `/api/v1/jobs/${jobId}`);
    assert.notEqual(now.status, "failed", JSON.stringify(now.error));
    return now.status === "ready" && now;
  }, "the hovered picture");
  const hover = Buffer.from(
    await (await fetch(new URL(`/api/v1/jobs/${jobId}/image`, server.base))).arrayBuffer(),
  );
  assert.deepEqual(job.scene.assets.map(({ id }) => id), [asset.id]);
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
  await page.evaluate(() => Promise.all([...document.images].map((image) => image.decode())));
  await page.mouse.move(0, 0);
  pictures.preview = await page.screenshot({ clip });
  const folder = process.env.KEEP;
  if (folder)
    for (const [name, picture] of Object.entries({ ...pictures, vello: png, hover }))
      await writeFile(join(folder, `paints-${name}.png`), picture);

  const failures = [];
  const check = (name, found, wanted, list) => {
    for (const { id, props } of list) {
      const { off, mean } = apart(found, wanted, props);
      console.log(`${name.padEnd(8)}${id.padEnd(24)}${(off * 100).toFixed(2)} %  ${mean.toFixed(2)}`);
      // Vello blends the first and the last pixels of neighboring tiles, a browser ends each one.
      const seams = id.includes("tile");
      if (off > (seams ? 0.1 : 0.02) || mean > (seams ? 6 : 3)) failures.push(`${name} ${id}`);
    }
  };
  const vello = decodePNG(png);
  for (const [name, picture] of Object.entries(pictures)) check(name, decodePNG(picture), vello, nodes);
  const hovered = decodePNG(hover);
  for (const node of nodes.filter((node) => node.id.startsWith("hover-"))) {
    const { x, y } = node.props;
    await page.mouse.move(x + WIDTH / 2, y + HEIGHT / 2);
    const shown = decodePNG(await page.screenshot({ clip }));
    check("hover", shown, hovered, [node]);
  }
  assert.deepEqual(failures, []);
  assert.deepEqual(errors, []);
  console.log("ok - every paint looks alike in the PNG, the SVG file and the preview");
} finally {
  await browser?.close();
  await server.stop();
  await rm(root, { recursive: true, force: true });
}
