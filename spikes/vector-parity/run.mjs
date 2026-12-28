// Vectors (Task 61): the server's PNG and SVG exports against exact coverage and against headless
// Chromium, which draws the same path data as plain SVG. See README.md. Usage: node spikes/vector-parity/run.mjs [--keep]
import { execFile } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { decodePNG } from "../native-paint-parity/png.mjs";
import { INK_LIMIT, OFF_LIMIT, SAMPLES, averaged, compare } from "./pictures.mjs";

const run = promisify(execFile);
const root = fileURLToPath(new URL("../../", import.meta.url));
process.env.PLAYWRIGHT_BROWSERS_PATH ??= join(root, ".runtime/browsers");
const INK = "#17324d";
/** AC 7: Chromium draws the exported file and the original at other places, so it rounds otherwise. */
const SVG_LIMIT = { 1: 0.08, 2: 0.05 }, SVG_INK_LIMIT = 0.02;

const icons = JSON.parse(
  await readFile(join(root, "crates/vector/fixtures/icons.json"), "utf8"),
);
const round = (color, width) => ({ color, width, cap: "round", join: "round" });
const node = (id, parentId, kind, [x, y, width, height], extra = {}) => ({
  id, parentId, kind, bounds: { x, y, width, height }, lines: [], fontId: null, fontSize: 16,
  lineHeight: 24, fill: "transparent", assetId: null, fit: "contain", opacity: 1, clip: false,
  radius: 0, crop: null, ...extra,
});
const scene = (nodes, width, height) => ({
  schemaVersion: 1, coordinateSpace: "frame-local", nodes, fonts: [], assets: [], diagnostics: [],
  provenance: { projectId: "p", revision: 1, frameId: nodes[0].id, viewport: { width, height },
    theme: "default", state: "default", sceneVersion: "scene-3", rendererVersion: "web-4",
    sourceSceneKey: "key", fontManifestHash: "fonts", assetManifestHash: "assets" },
});

const partsOf = ({ parts, d, fillRule }) => parts ?? [{ d, ...(fillRule && { fillRule }) }];
const vectorOf = (icon) => ({
  viewBox: icon.viewBox,
  parts: partsOf(icon),
  ...(icon.strokeWidth ? { stroke: round(INK, icon.strokeWidth) } : { fill: INK }),
});
/** The icon as its package draws it, written here and not by the server. */
const plain = (icon, place) =>
  `<svg xmlns="http://www.w3.org/2000/svg" ${place} viewBox="${icon.viewBox.join(" ")}">${partsOf(icon)
    .map(({ d, fill, opacity = 1, fillRule = "nonzero" }) =>
      icon.strokeWidth
        ? `<path d="${d}" fill="none" stroke="${INK}" stroke-width="${icon.strokeWidth}" stroke-linecap="round" stroke-linejoin="round"/>`
        : `<path d="${d}" fill="${fill ?? INK}" fill-opacity="${opacity}" fill-rule="${fillRule}"/>`)
    .join("")}</svg>`;

/** `areas` are compared one by one; `reference` is Chromium's own picture, when there is one. */
const pictures = [];
{
  const at = icons.map((_, i) => [4 + 32 * i, 4, 24, 24]);
  const size = [32 * icons.length, 32];
  pictures.push({
    name: "icons",
    scene: scene([node("frame", null, "frame", [0, 0, ...size]),
      ...icons.map((icon, i) => node(icon.name, "frame", "vector", at[i], { vector: vectorOf(icon) }))], ...size),
    areas: icons.map((icon, i) => ({ name: icon.name, at: at[i] })),
    reference: `<svg xmlns="http://www.w3.org/2000/svg" width="${size[0]}" height="${size[1]}">${icons
      .map((icon, i) => plain(icon, `x="${at[i][0]}" y="${at[i][1]}" width="24" height="24"`)).join("")}</svg>`,
  });
}
for (const icon of icons)
  pictures.push({
    name: `alone-${icon.name}`,
    scene: scene([node(icon.name, null, "vector", [0, 0, 24, 24], { vector: vectorOf(icon) })], 24, 24),
    areas: [{ name: icon.name, at: [0, 0, 24, 24] }],
    reference: plain(icon, `width="24" height="24"`),
  });
{
  // One rule each. The reference is the exported SVG: what is compared is the two exports.
  const RING = "M2 2h20v20H2zM7 7h10v10H7z", DISC = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20";
  const stops = [[0, "#ff8800"], [1, "#0044ff40"]];
  const box = [0, 0, 24, 24];
  const rules = {
    evenodd: [{ viewBox: box, fill: INK, parts: [{ d: RING, fillRule: "evenodd" }, { d: "M9 9h6v6H9z", fill: "#f59e0b", opacity: 0.5 }] }],
    wide: [{ viewBox: box, stroke: round(INK, 2), parts: [{ d: icons[4].d }] }, [96, 48]],
    origin: [{ viewBox: [0, -960, 960, 960], fill: INK, parts: [{ d: "M480-120 120-480l360-360 360 360z" }] }],
    corners: [{ viewBox: box, stroke: { ...round(INK, 3), cap: "butt", join: "miter" }, parts: [{ d: "M4 5h15l-15 5 16 8" }] }],
    bevel: [{ viewBox: box, stroke: { ...round(INK, 4), cap: "square", join: "bevel" }, parts: [{ d: "M5 19V6h13v12" }] }],
    dashes: [{ viewBox: box, stroke: { ...round(INK, 2), cap: "butt", dash: [3, 2] }, parts: [{ d: DISC }] }],
    dots: [{ viewBox: box, stroke: { ...round(INK, 3), dash: [0.01, 5] }, parts: [{ d: "M3 6h19M12 13h0M12 19z" }] }],
    group: [{ viewBox: box, fill: "#ff0000", stroke: round("#0000ff", 6), parts: [{ d: "M5 5h14v14H5z" }] }, [48, 48], 0.5],
    linear: [{ viewBox: box, fill: { type: "linear", angle: 135, stops }, parts: [{ d: DISC }] }, [96, 48]],
    radial: [{ viewBox: box, fill: { type: "radial", center: [0.25, 0.5], radius: [60, 30], stops }, parts: [{ d: DISC }] }, [96, 48]],
  };
  const at = Object.values(rules).map(([, size = [48, 48]], i) => [4 + 104 * (i % 5), 4 + 56 * Math.floor(i / 5), ...size]);
  pictures.push({
    name: "rules",
    scene: scene([node("frame", null, "frame", [0, 0, 524, 116], { fill: "#ffffff" }),
      ...Object.entries(rules).map(([name, [vector, , opacity = 1]], i) => node(name, "frame", "vector", at[i], { vector, opacity }))], 524, 116),
    areas: Object.keys(rules).map((name, i) => ({ name, at: at[i] })),
  });
}

const out = await mkdtemp(join(tmpdir(), "vector-parity-"));
await mkdir(join(out, "resources"));
let failed = 0;
try {
  const cargo = (args, env = {}) => run("cargo", args, { cwd: root, env: { ...process.env, ...env }, maxBuffer: 8 << 20 });
  for (const { name, scene } of pictures) await writeFile(join(out, `${name}.scene.json`), JSON.stringify(scene));
  await cargo(["build", "-q", "-p", "fagent-paint-vello", "--features", "cli", "--bin", "paint-vello-export"]);
  await cargo(["test", "-q", "-p", "fagent-server", "--lib", "svg::vector_tests::writes_the_files_of_the_parity_run", "--", "--ignored"],
    { VECTOR_PARITY: out });
  const { chromium } = await import("playwright");
  const browser = await chromium.launch({ headless: true, args: ["--force-color-profile=srgb"] });
  console.log(`Chromium ${browser.version()}`);
  try {
    for (const scale of [1, 2]) {
      const page = await browser.newPage({ deviceScaleFactor: scale });
      const fine = await browser.newPage({ deviceScaleFactor: scale * SAMPLES });
      const show = async ({ scene }, svg, on) => {
        await on.setViewportSize(scene.provenance.viewport);
        await on.setContent(`<style>body{margin:0;background:#fff}body>svg{display:block}</style>${svg}`);
      };
      const shoot = async (picture, svg) => {
        await show(picture, svg, page);
        return decodePNG(await page.screenshot());
      };
      // Area by area: the whole of a sheet would be a very large picture.
      const exactly = async (picture, svg) => {
        await show(picture, svg, fine);
        const areas = [];
        for (const { at: [x, y, width, height] } of picture.areas)
          areas.push(averaged(decodePNG(await fine.screenshot({ clip: { x, y, width, height } }))));
        return areas;
      };
      for (const picture of pictures) {
        const { name, areas, reference } = picture;
        const request = join(out, `${name}@${scale}.json`), png = join(out, `${name}@${scale}.png`);
        await writeFile(request, JSON.stringify({ scene: picture.scene, scale }));
        const { stdout } = await run(join(root, "target/debug/paint-vello-export"), [out, request, png]);
        if (!JSON.parse(stdout).ok) throw Error(`${name}: ${stdout}`);
        const drawn = decodePNG(await readFile(png));
        const file = await readFile(join(out, `${name}.svg`), "utf8");
        const exported = await shoot(picture, file);
        // The PNG shows what the exported SVG says.
        const exact = await exactly(picture, file);
        const original = reference && { shown: await shoot(picture, reference), exact: await exactly(picture, reference) };
        for (const [index, { name: icon, at }] of areas.entries()) {
          const say = ({ off, ink }) => `${(100 * off).toFixed(1)} % off, ink ${(100 * ink).toFixed(1)} %`;
          const check = (what, side, whole, bad) => {
            const result = compare(side, whole, at, scale);
            const over = bad(result);
            failed += over;
            return `${what} ${say(result)}${over ? " OVER" : ""}`;
          };
          // Two empty pictures have an ink of NaN, which is over as well.
          const close = ({ off, ink }) => off > OFF_LIMIT || !(Math.abs(ink) <= INK_LIMIT);
          const lines = [check("PNG to the exported SVG", drawn, exact[index], close)];
          if (original) {
            const chromium = compare(original.shown, original.exact[index], at, scale);
            lines.unshift(
              check("PNG to exact", drawn, original.exact[index], (own) => close(own) || own.off > chromium.off),
              `Chromium to exact ${say(chromium)}`,
            );
            lines.push(check("exported SVG to the original in Chromium", exported, original.shown,
              ({ off, ink }) => off > SVG_LIMIT[scale] || !(Math.abs(ink) <= SVG_INK_LIMIT)));
          }
          console.log(`${scale}x ${name.startsWith("alone") ? "alone" : name} ${icon}: ${lines.join("; ")}`);
        }
      }
      await page.close();
      await fine.close();
    }
  } finally {
    await browser.close();
  }
} finally {
  if (process.argv.includes("--keep")) console.log(`Files: ${out}`);
  else await rm(out, { recursive: true });
}
console.log(failed ? `${failed} areas are over the limits` : "All areas are within the limits");
process.exitCode = failed ? 2 : 0;
