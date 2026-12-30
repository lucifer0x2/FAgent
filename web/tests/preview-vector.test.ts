// The paint rules of a vector in the HTML preview, without a browser: `test:vector` draws them.
import assert from "node:assert/strict";
import test from "node:test";
import type {
  Paint,
  Scene,
  SceneNode,
  ScenePaint,
  SceneVector,
} from "../../renderer/types.ts";
import { buildAnimation, type Rest } from "../src/preview/keyframes.ts";
import { wireMotion } from "../src/preview/motion.ts";
import type { SceneDom } from "../src/preview/sceneDom.ts";
import { stateStyles } from "../src/preview/stateStyles.ts";
import { tokenTable } from "../src/preview/tokens.ts";
import { appendVector } from "../src/preview/vectorContent.ts";
import {
  fillServers,
  gradientMarkup,
  hexColor,
  restingFill,
  vectorDeclarations,
} from "../src/preview/vectorPaint.ts";
import { serverMarkup } from "../src/preview/vectorServer.ts";

/** No image is there. */
const none = () => undefined;
const D = "M4 4h16v16H4z";
const RED = "#ff0000";
const vector = (patch: Partial<SceneVector> = {}): SceneVector => ({
  viewBox: [0, 0, 24, 24],
  parts: [{ d: D }],
  ...patch,
});
const stroke = (color: string, width = 2) =>
  ({ color, width, cap: "round", join: "round" }) as const;
const node = (value: SceneVector, id = "icon", patch: object = {}) =>
  ({
    id,
    parentId: null,
    kind: "vector",
    bounds: { x: 0, y: 0, width: 48, height: 48 },
    fill: "transparent",
    opacity: 1,
    radius: 0,
    vector: value,
    ...patch,
  }) as unknown as SceneNode;
const scene = (...nodes: SceneNode[]) => ({ nodes }) as unknown as Scene;
/** `[<svg> fill, then per part "fill / stroke"]` */
const paints = (value: SceneVector) => {
  const { svg, parts } = vectorDeclarations(value);
  return [svg.fill, ...parts.map((part) => `${part.fill} / ${part.stroke}`)];
};

test("a part takes the node's paints, its own win, and none paints nothing", () => {
  assert.deepEqual(paints(vector({ fill: RED })), [RED, "inherit / none"]);
  assert.deepEqual(paints(vector({ stroke: stroke(RED) })), [
    "transparent",
    `inherit / ${RED}`,
  ]);
  assert.deepEqual(
    paints(
      vector({
        fill: RED,
        stroke: stroke("#00f"),
        parts: [
          { d: D },
          { d: D, fill: "#0f0" },
          { d: D, fill: "none" },
          { d: D, stroke: "none" },
          { d: D, fill: "none", stroke: { color: "#abc" } },
        ],
      }),
    ),
    [
      RED,
      "inherit / #00f",
      "#0f0 / #00f",
      "none / #00f",
      "inherit / none",
      "none / #abc",
    ],
  );
});

test("a part that nobody gave a paint is filled like text; its strokes-only sibling is not", () => {
  assert.deepEqual(paints(vector()), ["#182230", "inherit / none"]);
  assert.deepEqual(
    paints(vector({ parts: [{ d: D }, { d: D, stroke: stroke(RED) }] })),
    ["#182230", "inherit / none", `none / ${RED}`],
  );
  // A stated "none" is a paint: nothing falls back to the default.
  assert.deepEqual(paints(vector({ fill: "none" })), [
    "transparent",
    "inherit / none",
  ]);
  assert.deepEqual(paints(vector({ parts: [{ d: D, stroke: "none" }] })), [
    "transparent",
    "inherit / none",
  ]);
});

test("a part's stroke merges key by key over the node's; defaults fill the rest", () => {
  const { parts } = vectorDeclarations(
    vector({
      stroke: { ...stroke(RED, 1.5), cap: "butt", dash: [4, 2] },
      parts: [
        { d: D },
        { d: D, stroke: { color: "#00f" } },
        { d: D, stroke: { width: 3, join: "bevel", dash: [1, 1] } },
      ],
    }),
  );
  const pick = (k: number) =>
    ["", "-width", "-linecap", "-linejoin", "-miterlimit", "-dasharray"].map(
      (key) => parts[k][`stroke${key}`],
    );
  assert.deepEqual(pick(0), [RED, "1.5px", "butt", "round", "4", "4px 2px"]);
  assert.deepEqual(pick(1), ["#00f", "1.5px", "butt", "round", "4", "4px 2px"]);
  assert.deepEqual(pick(2), [RED, "3px", "butt", "bevel", "4", "1px 1px"]);
  const lone = vectorDeclarations(
    vector({ parts: [{ d: D, stroke: { color: RED } }] }),
  ).parts[0];
  assert.deepEqual(
    [lone["stroke-width"], lone["stroke-linecap"], lone["stroke-linejoin"]],
    ["1px", "round", "round"],
  );
  assert.equal(lone["stroke-dasharray"], "none");
});

test("a part's opacity multiplies the alpha of both paints and leaves the element alone", () => {
  const [part] = vectorDeclarations(
    vector({ fill: "#ff000080", parts: [{ d: D, opacity: 0.5 }] }),
  ).parts;
  assert.equal(part["fill-opacity"], "0.5");
  assert.equal(part["stroke-opacity"], "0.5");
  assert.equal("opacity" in part, false);
  assert.equal(
    vectorDeclarations(vector({ parts: [{ d: D, fillRule: "evenodd" }] }))
      .parts[0]["fill-rule"],
    "evenodd",
  );
});

test("only literal hex colors pass, so no color carries a URL or another CSS rule", () => {
  const hostile = [
    "url(https://example.invalid/x#y)",
    "#fff;background:url(https://example.invalid)",
    "red}*{display:none",
    "#ff",
    "#fffff",
    "#ffffff\n",
    "currentColor",
    7,
    null,
  ];
  for (const color of hostile) assert.equal(hexColor(color), undefined);
  for (const color of ["#fff", "#FFF8", "#a1b2c3", "#A1B2C3d4"])
    assert.equal(hexColor(color), color);
  const bad = hostile[1] as string;
  assert.deepEqual(
    paints(
      vector({
        fill: bad,
        stroke: stroke(bad),
        parts: [{ d: D }, { d: D, fill: bad, stroke: { color: bad } }],
      }),
    ),
    ["transparent", "inherit / none", "none / none"],
  );
  const css = stateStyles(scene(node(vector({ fill: RED }))), {
    hover: scene(node(vector({ fill: hostile[2] as string }))),
  }, none).css;
  assert.equal(
    css,
    '[data-oc-id="icon"]:hover>.oc-box>.oc-vector{fill:transparent !important}',
  );
});

test("a gradient spans the node's box, not the view box or the path", () => {
  const stops: [number, string][] = [
    [0, "#ff0000"],
    [1, "#0000ff"],
  ];
  // 24 units contained in 96x48: scale 2, 24 px free on the left, so the box is -12..36 wide.
  const bounds = { x: 500, y: 70, width: 96, height: 48 };
  const linear = { type: "linear", angle: 90, stops } as const;
  const right = gradientMarkup(linear, bounds, [0, 0, 24, 24])!;
  assert.equal(right.tag, "linearGradient");
  const { x1, y1, x2, y2 } = right.attributes as Record<string, number>;
  [x1 + 12, y1 - 12, x2 - 36, y2 - 12].forEach((off) =>
    assert.ok(Math.abs(off) < 1e-9, `${x1} ${y1} ${x2} ${y2}`),
  );
  const circle = gradientMarkup(
    { type: "radial", center: [0.25, 0.5], radius: 24, stops },
    bounds,
    [100, -960, 24, 24],
  )!;
  assert.equal(circle.tag, "radialGradient");
  assert.equal(
    circle.attributes.gradientTransform,
    "matrix(12 0 0 12 100 -948)",
  );
  assert.equal(
    gradientMarkup(linear, { ...bounds, width: 0 }, [0, 0, 24, 24]),
    undefined,
  );
});

test("a vector takes every paint of a box, placed in that box", () => {
  const stops: [number, string][] = [[0, RED], [1, "#0000ff00"]];
  // 24 units contained in 96x48, as above: 2 px each, with 24 px free on the left.
  const bounds = { x: 500, y: 70, width: 96, height: 48 };
  const units = "translate(0 0) scale(0.5) translate(-24 0)";
  const photo = (id: string) =>
    id === "photo" ? { url: "/photo", width: 40, height: 20 } : undefined;
  const of = (paint: Exclude<ScenePaint, string>) =>
    serverMarkup({ id: "s", paint }, bounds, [0, 0, 24, 24], photo)!;

  const line = of({ type: "linear", from: [0, 0.5], to: [0.5, 0.5], stops });
  assert.deepEqual(line.attributes, {
    id: "s", gradientUnits: "userSpaceOnUse", gradientTransform: units,
    x1: 0, y1: 24, x2: 48, y2: 24,
  });
  assert.deepEqual(line.children!.map((stop) => stop.attributes.offset), [0, 1, 1]);
  const ring = of({ type: "radial", center: [0.5, 0.5], radius: [30, 10], angle: 45, stops });
  assert.equal(
    ring.attributes.gradientTransform,
    `${units} translate(48 24) rotate(45) scale(30 10)`,
  );

  for (const paint of [
    { type: "conic", angle: 90, center: [0.5, 0.5], stops },
    { type: "diamond", center: [0.5, 0.5], radius: null, stops },
  ] as const) {
    const { tag, attributes, children } = of(paint as never);
    assert.equal(tag, "pattern");
    assert.equal(attributes.patternTransform, units);
    // It goes on around the box, where a path may.
    const cell = { x: -96, y: -48, width: 288, height: 144 };
    const { href, ...place } = children![0].attributes;
    assert.deepEqual(place, cell);
    assert.equal(attributes.viewBox, "-96 -48 288 144", "so its content is where it says");
    const picture = decodeURIComponent(String(href));
    assert.match(picture, /viewBox="-96 -48 288 144"/);
    assert.match(picture, paint.type === "conic" ? /M48 24L/ : /translate\(48 24\) rotate\(0\)/);
  }

  const image = (more: object) =>
    of({ type: "image", assetId: "photo", fit: "cover", ...more } as never);
  const tile = image({ fit: "tile", scale: 0.5 });
  assert.equal(tile.attributes.width, 20);
  assert.equal(tile.children![0].attributes.height, 10);
  const cover = image({}).children![0].attributes;
  assert.deepEqual([cover.href, cover.preserveAspectRatio, cover.width], ["/photo", "xMidYMid slice", 96]);
  const part = image({ fit: "fit", crop: { x: 0.5, y: 0, width: 0.5, height: 1 } }).children![0];
  assert.deepEqual([part.tag, part.attributes.viewBox], ["svg", "20 0 20 20"]);
  assert.equal(part.attributes.preserveAspectRatio, "none");
  assert.equal(image({ assetId: "gone" }).children![0].attributes.fill, "#ffe4e6");
});

test("an image or a mesh on a stroke is stretched over all of it", () => {
  const photo = { type: "image", assetId: "photo", fit: "cover" } as const;
  const find = () => ({ url: "/photo", width: 40, height: 20 });
  const place = (node: SceneNode, k: number) => {
    const server = fillServers({ nodes: [node] } as unknown as Scene).get(node.id)![k];
    const { bounds, vector } = node;
    const markup = serverMarkup(server, bounds, vector?.viewBox ?? [0, 0, bounds.width, bounds.height], find as never)!;
    const { x, y, width, height } = markup.children![0].attributes;
    return [x, y, width, height];
  };
  const node = (more: object) =>
    ({ id: "a", kind: "rectangle", parentId: null, bounds: { x: 9, y: 9, width: 96, height: 48 }, lines: [], ...more }) as unknown as SceneNode;
  // Two px for each unit of the view box.
  const vector = { viewBox: [0, 0, 48, 24], fill: photo, stroke: { color: photo, width: 6, cap: "butt", join: "miter" }, parts: [{ d: "M0 0h9" }] };
  assert.deepEqual([0, 1].map((k) => place(node({ kind: "vector", vector }), k)), [[0, 0, 96, 48], [-6, -6, 108, 60]]);
  const stroke = (align: string) => ({ align, width: [2, 4, 6, 8], color: [], paint: photo });
  assert.deepEqual(place(node({ stroke: stroke("outside") }), 0), [-8, -2, 108, 56]);
  assert.deepEqual(place(node({ stroke: stroke("center") }), 0), [-4, -1, 102, 52]);
  assert.deepEqual(place(node({ stroke: stroke("inside") }), 0), [0, 0, 96, 48]);
  const outline = (align: string) => node({ kind: "text", fill: photo, textStroke: { align, width: 3, paint: photo } });
  assert.deepEqual(place(outline("outside"), 1), [-3, -3, 102, 54]);
  assert.equal(fillServers({ nodes: [outline("inside")] } as unknown as Scene).get("a")!.length, 1);
  // Tiles begin at the corner of the box whatever they are on.
  assert.deepEqual(place(node({ stroke: { ...stroke("outside"), paint: { ...photo, fit: "tile", scale: 1 } } }), 0), [0, 0, 40, 20]);
});

test("a turn is wedges that end where its stops do", () => {
  const stops: [number, string][] = [[0, RED], [0.3001, RED], [0.3001, "#00f"], [1, "#00f0"]];
  const paint = { type: "conic", angle: 0, center: [0.5, 0.5], stops } as const;
  const bounds = { x: 0, y: 0, width: 24, height: 24 };
  const made = serverMarkup({ id: "s", paint: paint as never }, bounds, [0, 0, 24, 24], none)!;
  const fills = [...decodeURIComponent(String(made.children![0].attributes.href)).matchAll(/fill="([^"]+)"/g)]
    .map((match) => match[1]);
  assert.equal(fills.length, 361, "one of 360 is cut in two");
  // 108 whole degrees and a part of the next.
  assert.equal(fills.filter((fill) => fill === "rgba(255,0,0,1)").length, 109);
  // It fades without turning gray.
  assert.ok(fills.slice(109).every((fill) => fill.startsWith("rgba(0,0,255,")));
});

test("states change only the declarations that differ, on the svg or on one path", () => {
  const resting = vector({
    fill: RED,
    stroke: stroke("#111111"),
    parts: [{ d: D }, { d: D, stroke: { color: "#222222" } }],
  });
  const css = (patch: Partial<SceneVector>) =>
    stateStyles(scene(node(resting)), {
      hover: scene(node({ ...resting, ...patch })),
    }, none).css;
  const svg = '[data-oc-id="icon"]:hover>.oc-box>.oc-vector';
  assert.equal(css({}), "");
  assert.equal(css({ fill: "#00ff00" }), `${svg}{fill:#00ff00 !important}`);
  // The part with a color of its own keeps it; the width reaches both.
  assert.equal(
    css({ stroke: stroke("#333333", 3) }),
    [
      `${svg}>.oc-part-0{stroke:#333333 !important;stroke-width:3px !important}`,
      `${svg}>.oc-part-1{stroke-width:3px !important}`,
    ].join("\n"),
  );
  // A first stroke takes the default fill away.
  assert.match(
    stateStyles(scene(node(vector())), {
      focus: scene(node(vector({ stroke: stroke(RED) }))),
    }, none).css,
    /:focus-visible>\.oc-box>\.oc-vector\{fill:transparent !important\}\n.*stroke:#ff0000/,
  );
});

test("each distinct gradient of a vector gets one element, shared by the states that show it", () => {
  const paint = (color: string): Paint => ({
    type: "linear",
    angle: 180,
    stops: [
      [0, color],
      [1, "#000000"],
    ],
  });
  const base = scene(
    node(vector({ fill: RED }), "solid"),
    node(vector({ fill: paint(RED) })),
  );
  const states = {
    hover: scene(node(vector({ fill: paint("#00ff00") }))),
    focus: scene(node(vector({ fill: paint(RED) }))),
    pressed: scene(node(vector({ fill: paint(RED) }), "solid")),
  };
  const { servers, css } = stateStyles(base, states, none);
  assert.deepEqual(
    [...servers].map(([id, list]) => [id, list.map((server) => server.id)]),
    [
      ["icon", ["oc-fill-1-0", "oc-fill-1-1"]],
      ["solid", ["oc-fill-0-0"]],
    ],
  );
  assert.deepEqual(css.split("\n"), [
    '[data-oc-id="icon"]:hover>.oc-box>.oc-vector{fill:url("#oc-fill-1-1") !important}',
    '[data-oc-id="solid"]:active>.oc-box>.oc-vector{fill:url("#oc-fill-0-0") !important}',
  ]);
});

test("fill animates the svg's fill between the resting fill and a checked color", () => {
  const build = (fill: unknown, rest: Partial<Rest> = {}) =>
    buildAnimation(
      { name: "a", duration: 300, keyframes: [{ fill: fill as string }] },
      { opacity: 1, fill: RED, text: false, vector: true, ...rest },
      tokenTable([{ id: "ink", type: "color", value: "#00ff00" }]),
    );
  assert.deepEqual(
    build({ tokenId: "ink" }).animation!.paint.map((frame) => frame.fill),
    [RED, "#00ff00"],
  );
  const hostile = build("url(https://example.invalid/x#y)");
  assert.equal(hostile.animation, undefined);
  assert.match(hostile.warnings[0], /fill skipped: unsupported color/);
  assert.match(build("#fff", { gradient: true }).warnings[0], /gradient/);
  assert.equal(restingFill(vector({ stroke: stroke(RED) })), "transparent");
  assert.equal(restingFill(vector()), "#182230");
});

/** Just enough DOM to see which elements and attributes are created; it parses nothing. */
class FakeElement {
  attributes: Record<string, string> = {};
  children: FakeElement[] = [];
  style = { setProperty: (key: string, value: string) => (this.css[key] = value) };
  css: Record<string, string> = {};
  constructor(readonly tag: string) {}
  setAttribute(name: string, value: string) {
    this.attributes[name] = value;
  }
  append(...children: FakeElement[]) {
    this.children.push(...children);
  }
  /** The fills of every animation that was started on it. */
  played: unknown[][] = [];
  animate(frames: Keyframe[]) {
    this.played.push(frames.map((frame) => frame.fill));
    return { cancel() {}, play() {} };
  }
  set innerHTML(_: string) {
    assert.fail("markup must not be parsed");
  }
}

/** Runs `build` with a document that makes fake elements. */
function withDocument(build: () => void) {
  const previous = globalThis.document;
  globalThis.document = {
    createElementNS: (_: string, tag: string) => new FakeElement(tag),
  } as unknown as Document;
  try {
    build();
  } finally {
    globalThis.document = previous;
  }
}

test("a fill animation reaches every entry without a fill of its own, as a state's fill does", () => {
  const red = { stroke: stroke(RED) };
  const parts = [{ d: D }, { d: D, ...red }, { d: D, fill: "#0000ff" }, { d: D, fill: "none", ...red }];
  const played = (value: SceneVector) => {
    const icon = node(value);
    const box = new FakeElement("div");
    withDocument(() => {
      const vector = appendVector(box as unknown as HTMLElement, icon, [], none)!;
      const elements = new Map([["icon", { node: box, box, ...vector }]]);
      const animations = [{ name: "a", duration: 300, keyframes: [{ fill: "#00ff00" }] }];
      wireMotion(
        { root: box, elements } as unknown as SceneDom,
        { nodes: [icon], provenance: { theme: "default" } } as unknown as Scene,
        new Map([["icon", { animations, links: [] }]]),
        tokenTable([]),
        { reducedMotion: false, onLink: () => {} },
      );
    });
    const [svg] = box.children;
    return [svg, ...svg.children].map((element) => element.played);
  };
  // The first entry shows the default fill, which the second does not take.
  assert.deepEqual(played(vector({ parts })), [
    [["#182230", "#00ff00"]],
    [],
    [["transparent", "#00ff00"]],
    [],
    [],
  ]);
  // Without that all of them inherit from the `<svg>`.
  const plain = played(vector({ ...red, parts }));
  assert.deepEqual(plain, [[["transparent", "#00ff00"]], [], [], [], []]);
});

test("a hostile path stays the value of one attribute", () => {
  const d = 'M0 0"/><image href="https://example.invalid/x"/><script>alert(1)</script>';
  const box = new FakeElement("div");
  withDocument(() => {
    const gradient = {
      type: "linear",
      angle: 0,
      stops: [
        [0, "url(https://example.invalid)"],
        [1, RED],
      ],
    } as Paint;
    const icon = node(vector({ fill: gradient, parts: [{ d }] }));
    appendVector(
      box as unknown as HTMLElement,
      icon,
      fillServers(scene(icon)).get("icon")!,
      none,
    );
    // A node of another kind, or a vector without its data, appends nothing.
    appendVector(box as unknown as HTMLElement, node(undefined as never), [], none);
  });
  assert.equal(box.children.length, 1);
  const [svg] = box.children;
  assert.deepEqual(
    [svg, ...svg.children].map((element) => element.tag),
    ["svg", "linearGradient", "path"],
  );
  const [server, path] = svg.children;
  assert.deepEqual(path.attributes, { class: "oc-part-0", d });
  assert.equal(svg.css.fill, `url("#${server.attributes.id}")`);
  assert.equal(JSON.stringify(server).includes("example.invalid"), false);
  assert.equal(svg.attributes.viewBox, "0 0 24 24");
  assert.equal(svg.attributes.preserveAspectRatio, "xMidYMid meet");
});
