// Vectors in a real Chromium (Task 61): the HTML preview against plain SVG of the same paths,
// states, fill animations and hostile input, and the notice of the Canvas2D viewer. Scenes are
// hand-built and served by a fixture API, so no Rust server or WASM module is needed.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";
import {
  PROJECT,
  REVISION,
  SHOWN,
  areas,
  reference,
  startApi,
} from "./vector-fixture.mjs";
import { settle } from "./preview-settle.mjs";

process.env.PLAYWRIGHT_BROWSERS_PATH ??= fileURLToPath(
  new URL("../../.runtime/browsers", import.meta.url),
);
const { chromium } = await import("playwright");
const api = await startApi();
process.env.FAGENT_API_URL = api.baseURL;
const step = (name) => console.log(`ok - ${name}`);
const vite = await createServer({
  root: fileURLToPath(new URL("../", import.meta.url)),
  server: { host: "127.0.0.1", port: 0 },
  logLevel: "error",
});
let browser;

/** Share of each area's pixels off by more than 8/255, and the difference of its ink. */
async function compare(page, shot, wanted, list) {
  return page.evaluate(
    async ([shot, wanted, list]) => {
      const decode = async (base64) => {
        const image = new Image();
        image.src = `data:image/png;base64,${base64}`;
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.width = image.naturalWidth;
        canvas.height = image.naturalHeight;
        const context = canvas.getContext("2d");
        context.drawImage(image, 0, 0);
        return context;
      };
      const [a, b] = [await decode(shot), await decode(wanted)];
      if (a.canvas.width !== b.canvas.width || a.canvas.height !== b.canvas.height)
        throw new Error("The pictures differ in size");
      return list.map(({ id, x, y, width, height, inner, scale }) => {
        const at = [x, y, width, height].map((value) => value * scale);
        const [p, q] = [a, b].map((c) => c.getImageData(...at).data);
        let off = 0;
        const ink = [0, 0];
        for (let i = 0; i < p.length; i += 4) {
          const delta = [0, 1, 2].map((k) => Math.abs(p[i + k] - q[i + k]));
          if (Math.max(...delta) > 8) off++;
          for (const k of [0, 1, 2]) {
            ink[0] += 255 - p[i + k];
            ink[1] += 255 - q[i + k];
          }
        }
        return { id, off: off / (inner * scale ** 2), ink: ink[0] / ink[1] - 1 };
      });
    },
    [shot, wanted, list],
  );
}

async function open(scale = 1) {
  const page = await browser.newPage({
    viewport: { width: 1000, height: 700 },
    deviceScaleFactor: scale,
  });
  const errors = [];
  const foreign = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("request", (request) => {
    const { hostname, protocol } = new URL(request.url());
    if (/^http/.test(protocol) && hostname !== "127.0.0.1") foreign.push(request.url());
  });
  // Built modules in this checkout must not change which renderer the viewer ends up with.
  await page.route(/\/(engine|scene)-wasm\//, (route) => route.abort());
  return { page, errors, foreign };
}

try {
  await vite.listen();
  const base = vite.resolvedUrls.local[0];
  browser = await chromium.launch({ headless: true });

  for (const scale of [1, 2]) {
    const { page, errors } = await open(scale);
    const plain = await browser.newPage({
      viewport: { width: 1000, height: 700 },
      deviceScaleFactor: scale,
    });
    for (const frame of ["icons", "cases"]) {
      await page.goto(`${base}preview?project=${PROJECT}&frame=${frame}`);
      await page.waitForSelector(".oc-vector");
      assert.equal(await page.locator(".pv-host").getAttribute("data-scale"), "1");
      // The stage centers the frame; an odd height left over would put it on half a pixel.
      const { y } = await page.locator(".oc-scene").boundingBox();
      if (y % 1) await page.setViewportSize({ width: 1000, height: 701 });
      // Same place on the page: how Chromium rounds an edge depends on where the path lies.
      await plain.setContent(reference(frame, await page.locator(".oc-scene").boundingBox()));
      const shots = await Promise.all(
        [page.locator(".oc-scene"), plain.locator("#frame")].map((area) => area.screenshot()),
      );
      const list = areas(frame).map((area) => ({ ...area, scale }));
      const result = await compare(plain, ...shots.map((shot) => shot.toString("base64")), list);
      for (const { id, off, ink } of result) {
        const text = `${id} at ${scale}x: ${(off * 100).toFixed(2)}% off, ink ${(ink * 100).toFixed(2)}%`;
        if (process.env.VERBOSE) console.log(text);
        assert.ok(off <= 0.01 && Math.abs(ink) <= 0.005, text);
      }
      const worst = Math.max(...result.map((entry) => entry.off));
      step(`${frame} at ${scale}x match plain SVG (worst area ${(worst * 100).toFixed(2)}% off)`);
    }
    assert.deepEqual(errors, []);
    await Promise.all([page.close(), plain.close()]);
  }

  const { page, errors, foreign } = await open();
  await page.goto(`${base}preview?project=${PROJECT}&frame=live`);
  await page.waitForSelector(".oc-vector");
  const paint = (id, k, key = "fill") =>
    page.$eval(
      `[data-oc-id="${id}"] .oc-part-${k}`,
      (path, key) => getComputedStyle(path).getPropertyValue(key),
      key,
    );
  const center = (id) =>
    page.$eval(`[data-oc-id="${id}"]`, (node) => {
      const { x, y, width, height } = node.getBoundingClientRect();
      return [x + width / 2, y + height / 2];
    });
  assert.equal(await page.locator(".pv-notes").count(), 0, "the note about the server's PNG is dropped");

  assert.deepEqual(
    [await paint("outline", 0), await paint("outline", 0, "stroke"), await paint("outline", 1, "stroke")],
    ["rgba(0, 0, 0, 0)", "rgb(17, 24, 39)", "rgb(22, 163, 74)"],
  );
  await page.mouse.move(...(await center("outline")));
  assert.deepEqual(
    [await paint("outline", 0), await paint("outline", 0, "stroke"), await paint("outline", 1, "stroke")],
    ["rgb(253, 224, 71)", "rgb(220, 38, 38)", "rgb(22, 163, 74)"],
  );
  await page.mouse.move(...(await center("shade")));
  assert.equal(await paint("outline", 0, "stroke"), "rgb(17, 24, 39)");
  assert.equal(await paint("shade", 0), "rgb(255, 0, 0)");
  await page.mouse.down();
  const server = (await paint("shade", 0)).match(/^url\("#(.+)"\)$/)?.[1];
  assert.equal(await page.locator(`linearGradient#${server} > stop`).count(), 2);
  await page.mouse.up();
  step("hover and pressed recolor the parts that take the node's paint, also with a gradient");

  // Resting colors come resolved per theme; an animated token resolves at the node's theme.
  assert.equal(await paint("night", 0), "rgb(147, 197, 253)");
  const animation = (id) => `document.getAnimations().find((a) => a.id === "${id}")`;
  const middle = (id) =>
    page.evaluate(`(() => { const a = ${animation(id)}; a.pause(); a.currentTime = 200; })()`);
  await page.mouse.click(...(await center("tint")));
  await middle("tint:tint:fill");
  assert.deepEqual([await paint("tint", 0), await paint("tint", 1)], ["rgb(128, 128, 0)", "rgb(0, 0, 255)"]);
  await page.evaluate(`${animation("tint:tint:fill")}.play()`);
  await settle(page, "fill animation", `${animation("tint:tint:fill")}.finished`);
  assert.deepEqual([await paint("tint", 0), await paint("tint", 1)], ["rgb(0, 255, 0)", "rgb(0, 0, 255)"]);
  await page.mouse.click(...(await center("night")));
  await settle(page, "themed animation", `${animation("night:ink:fill")}.finished`);
  assert.equal(await paint("night", 0), "rgb(255, 255, 255)");
  step("a fill animation moves the node's fill, keeps a part's own, and follows the theme");

  const hostile = await page.evaluate(() => {
    const svg = document.querySelector('[data-oc-id="hostile"] svg');
    return {
      tags: [...svg.querySelectorAll("*")].map((element) => element.tagName),
      paints: [...svg.children].map((path) => {
        const { fill, stroke } = getComputedStyle(path);
        return [fill, stroke];
      }),
      body: getComputedStyle(document.body).display,
      pwned: window.pwned,
      ghost: getComputedStyle(document.querySelector('[data-oc-id="ghost"]')).display,
    };
  });
  assert.deepEqual(hostile, {
    tags: ["path", "path", "path"],
    paints: [
      ["rgba(0, 0, 0, 0)", "none"],
      ["none", "none"],
      ["rgb(0, 255, 0)", "none"],
    ],
    body: "block",
    pwned: undefined,
    ghost: "none",
  });
  assert.deepEqual(foreign, []);
  assert.deepEqual(errors, []);
  await page.close();
  step("hostile path data and colors add no element, rule or request");

  // The viewer: the bar is off by default, the notice shows all the same.
  const viewer = await open();
  const { page: board } = viewer;
  const total = SHOWN.icons + SHOWN.cases + SHOWN.live;
  const missing = (count) =>
    `VECTOR_NOT_DRAWN: ${count} icons and shapes are not drawn by the Canvas2D fallback`;
  const notice = async (query, count, text = "") => {
    await board.goto(`${base}?project=${PROJECT}&page=page&${query}`);
    const bar = board.locator(".notice-bar span");
    await bar.filter({ hasText: missing(count) }).waitFor();
    await board.getByText(`Scene r${REVISION}`, { exact: true }).waitFor();
    const shown = await bar.textContent();
    assert.ok(shown.startsWith(text) && shown.endsWith(missing(count)), shown);
    assert.equal(await board.getByRole("button", { name: "Show notice bar" }).count(), 1);
    return shown;
  };
  assert.equal(await notice("frame=icons&renderer=canvas2d&scene=server", 14), missing(14));
  assert.equal(await notice("frame=all&renderer=canvas2d&scene=server", total), missing(total));
  step("Canvas2D reports the vectors of a frame, and of a whole board once, with the bar off");
  await notice("frame=icons", 14, "Vello renderer unavailable; using Canvas2D: ");
  step("an engine that cannot start shows its notice and the vectors'");
  assert.deepEqual(viewer.errors, []);
} finally {
  await browser?.close();
  await vite.close();
  await api.close();
}
