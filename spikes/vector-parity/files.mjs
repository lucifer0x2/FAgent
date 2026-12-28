// SVG files (Task 61, phase 4, AC 1): files in the inbox of a project on a real `vello` server become
// vectors with `svg=<file>`, and their PNG and SVG exports are compared with the original file, which
// Chromium draws. See README.md. Usage: node spikes/vector-parity/files.mjs [--keep]
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { connectMcp } from "../e2e/protocol.mjs";
import { startServer, workspace } from "../e2e/server.mjs";
import { decodePNG } from "../native-paint-parity/png.mjs";
import { fadedFiles, ownFiles, refusedFiles, standard } from "./own-files.mjs";
import { INK_LIMIT, OFF_LIMIT, SAMPLES, averaged, compare } from "./pictures.mjs";

process.env.RENDER_BACKEND = "vello";
process.env.PLAYWRIGHT_BROWSERS_PATH ??= join(workspace, ".runtime/browsers");
const FIXTURES = join(workspace, "crates/server/src/vector/fixtures");
const SIZE = 24, SCALES = [1, 2], EXPORTED_AT_ONCE = 8;
const AREA = [0, 0, SIZE, SIZE];

/** Why a file is over a limit, as found on 2026-12-28. It still counts, and the run says when it no
 * longer is. */
const SEAM = "shapes that share an edge are blended one after the other, which leaves too little on it";
const TWICE = "where edges cross inside one pixel, Vello counts what both sides cover twice";
const CORNER = `the outline of a stroke overlaps itself inside a corner; ${TWICE}`;
const KNOWN = {
  "home-twotone": SEAM, "palette-twotone": SEAM, "savings-twotone": SEAM,
  "opacity-fill-and-stroke": CORNER, "opacity-of-each-paint": CORNER, "stroke-defaults": CORNER, "star-evenodd": TWICE,
  "dash-round": "the lines that a cap of 1 px becomes cover 1.1 % less than it",
};

/** `{name, markup, paint}`: `paint` is what the line says beside `svg`. */
async function read() {
  const names = (await readdir(FIXTURES)).filter((name) => name.endsWith(".svg")).sort();
  assert.equal(names.length, 14);
  const icons = names.map(async (name) => ({
    name: name.slice(0, -4),
    markup: await readFile(join(FIXTURES, name), "utf8"),
    // They give no color. A browser draws them black, a vector in the color of text.
    paint: " fill=#000000",
  }));
  const own = Object.entries(ownFiles).map(([name, markup]) => ({ name, markup, paint: "" }));
  return [...(await Promise.all(icons)), ...own];
}

/** Draws `files` with one batch and adds what the server exports: `svg` and one of `pngs` per scale. */
async function draw(files, folder) {
  const server = await startServer(join(folder, "data"));
  try {
    const mcp = await connectMcp(server.base);
    const { projectId, inboxDir } = await mcp.call("create_project", { slug: "files", name: "Files" });
    await mkdir(inboxDir, { recursive: true });
    for (const { name, markup } of files) await writeFile(join(inboxDir, `${name}.svg`), markup);
    const source = [
      "page#files",
      "  frame#board w=320 h=hug row wrap gap=8",
      ...files.map(({ name, paint }) => `    vector#${name} svg=${name}.svg${paint}`),
    ].join("\n");
    const made = await mcp.call("apply_batch", { projectId, idempotencyKey: "files", source });
    for (const [name, { markup, says }] of Object.entries(refusedFiles)) {
      await writeFile(join(inboxDir, `${name}.svg`), markup);
      const batch = { projectId, idempotencyKey: name, source: `@in board\n  vector#${name} svg=${name}.svg` };
      const { error } = await mcp.call("apply_batch", batch, "VALIDATION_FAILED");
      assert.equal(error.field, "props.svg", JSON.stringify(error));
      assert.ok(error.message.startsWith(says), error.message);
      console.log(`refused ${name}: ${error.message}`);
    }
    const settings = [{ format: "svg" }, ...SCALES.map((scale) => ({ scale }))];
    for (let at = 0; at < files.length; at += EXPORTED_AT_ONCE) {
      const some = files.slice(at, at + EXPORTED_AT_ONCE);
      const nodeIds = some.map(({ name }) => name);
      const request = { projectId, revision: made.committedRevision, nodeIds, settings, waitMs: 10_000 };
      const { exports } = await mcp.call("export_nodes", request);
      for (const [index, file] of some.entries()) {
        assert.equal(exports[index].status, "ready", JSON.stringify(exports[index]));
        const get = async ({ url }) => Buffer.from(await (await fetch(url)).arrayBuffer());
        const [svg, ...pngs] = await Promise.all(exports[index].files.map(get));
        await writeFile(join(folder, `${file.name}.svg`), svg);
        for (const [i, png] of pngs.entries()) await writeFile(join(folder, `${file.name}@${SCALES[i]}.png`), png);
        Object.assign(file, { svg: svg.toString(), pngs: pngs.map((png) => decodePNG(png)) });
      }
    }
    await mcp.close();
  } finally {
    await server.stop();
  }
}

const percent = (share) => `${(100 * share).toFixed(1)} %`;
const say = ({ off, ink }) => `${percent(off)}, ink ${percent(ink)}`;
const isOver = ({ off, ink }) => off > OFF_LIMIT || !(Math.abs(ink) <= INK_LIMIT);

/** Prints a line per file and scale and returns how many of them are over a limit. */
async function check(files, browser) {
  let failed = 0;
  const gone = new Set(Object.keys(KNOWN));
  for (const [index, scale] of SCALES.entries()) {
    const open = (deviceScaleFactor) =>
      browser.newPage({ deviceScaleFactor, viewport: { width: SIZE, height: SIZE } });
    const [page, fine] = [await open(scale), await open(scale * SAMPLES)];
    const shoot = async (on, svg) => {
      await on.setContent(`<style>body{margin:0;background:#fff}body>svg{display:block}</style>${svg}`);
      return decodePNG(await on.screenshot());
    };
    /** Exact coverage of the file as it is meant. */
    const meant = async (name, markup) => {
      const opacity = fadedFiles[name];
      if (!opacity) return averaged(await shoot(fine, standard[name] ?? markup));
      const picture = averaged(await shoot(fine, markup.replace(` opacity="${opacity}"`, "")));
      picture.data.forEach((v, i) => { if (i % 4 < 3) picture.data[i] = 255 - (255 - v) * opacity; });
      return picture;
    };
    for (const { name, markup, svg, pngs } of files) {
      const original = averaged(await shoot(fine, markup));
      const exact = await meant(name, markup);
      const png = compare(pngs[index], exact, AREA, scale);
      const chromium = compare(await shoot(page, markup), exact, AREA, scale);
      // Both exact: what the exported file says, however it is drawn.
      const exported = compare(averaged(await shoot(fine, svg)), original, AREA, scale);
      const over = [
        isOver(png) && "PNG",
        png.off > chromium.off && "PNG worse than Chromium",
        isOver(exported) && "SVG",
      ].filter(Boolean);
      const parts = [`PNG ${say(png)}`, `Chromium ${say(chromium)}`, `exported SVG ${say(exported)}`];
      if (over.length) {
        failed++;
        gone.delete(name);
        parts.push(`OVER: ${over.join(", ")} (${KNOWN[name] ?? "NEW"})`);
      }
      console.log(`${scale}x ${name}: ${parts.join("; ")}`);
    }
    await page.close();
    await fine.close();
  }
  if (gone.size) console.log(`No longer over a limit, take out of KNOWN: ${[...gone].join(", ")}`);
  return failed;
}

const folder = await mkdtemp(join(tmpdir(), "vector-files-"));
try {
  const files = await read();
  await draw(files, folder);
  const { chromium } = await import("playwright");
  const browser = await chromium.launch({ headless: true, args: ["--force-color-profile=srgb"] });
  try {
    console.log(`Chromium ${browser.version()}`);
    console.log("Share of the box that is off by more than 8/255 from exact coverage of the original file, and ink:");
    const failed = await check(files, browser);
    console.log(failed ? `${failed} pictures are over the limits` : `All ${files.length} files are within the limits`);
    process.exitCode = failed ? 2 : 0;
  } finally {
    await browser.close();
  }
} finally {
  if (process.argv.includes("--keep")) console.log(`Files: ${folder}`);
  else await rm(folder, { recursive: true });
}
