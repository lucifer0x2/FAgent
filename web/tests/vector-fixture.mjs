// Hand-built scenes with vector nodes (tasks/61-vector-node.md, "Scene contract"), the API
// answers that carry them, and the same pictures as plain SVG and CSS to compare against.
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";

export const ICONS = JSON.parse(
  await readFile(
    new URL("../../crates/vector/fixtures/icons.json", import.meta.url),
    "utf8",
  ),
);
export const PROJECT = "vectors";
export const REVISION = 3;
/** What a Chromium server says about its PNG: true for that file, not for a page. */
export const PNG_NOTE =
  "VECTOR_NOT_DRAWN node=icon-0 14 vector nodes are missing from this PNG: this server draws with Chromium.";

const INK = "#182230";
const RING = "M2 2h20v20H2zM7 7h10v10H7z";
const DISC = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20";
const stroke = (color, width, more = {}) => ({
  color,
  width,
  cap: "round",
  join: "round",
  ...more,
});
const box = (x, y, width, height) => ({ x, y, width, height });
const sceneNode = (id, kind, parentId, bounds, extra = {}) => ({
  id,
  kind,
  parentId,
  bounds,
  fill: "transparent",
  lines: [],
  fontId: null,
  fontSize: 16,
  lineHeight: 24,
  assetId: null,
  fit: "fill",
  opacity: 1,
  clip: false,
  radius: 0,
  crop: null,
  ...extra,
});
const vector = (id, bounds, value, extra) => ({
  ...sceneNode(id, "vector", null, bounds, extra),
  vector: { viewBox: [0, 0, 24, 24], ...value },
});

/** The 14 icons at 48 px; an icon without a stroke takes the default fill. */
const icons = ICONS.map((icon, i) => {
  const at = box(24 + (i % 7) * 84, 24 + Math.floor(i / 7) * 84, 48, 48);
  const paint = icon.strokeWidth
    ? { stroke: stroke(INK, icon.strokeWidth) }
    : {};
  return vector(`icon-${i}`, at, {
    viewBox: icon.viewBox,
    parts: [{ d: icon.d }],
    ...paint,
  });
});
const iconsAsSvg = ICONS.map((icon, i) => {
  const { x, y } = icons[i].bounds;
  const paint = icon.strokeWidth
    ? `fill="none" stroke="${INK}" stroke-width="${icon.strokeWidth}" stroke-linecap="round" stroke-linejoin="round"`
    : `fill="${INK}"`;
  return `<svg x="${x}" y="${y}" width="48" height="48" viewBox="${icon.viewBox.join(" ")}"><path d="${icon.d}" ${paint}/></svg>`;
}).join("");

const ROCKET = ICONS.find((icon) => icon.name === "twemoji-rocket")
  .d.split(/(?<=z|a4 4 0 1 0-8 0)(?=M)/);
const ROCKET_FILLS = [
  "#a0041e",
  "#ffac33",
  "#ffcc4d",
  "#55acee",
  undefined,
  "#a0041e",
];
const LINEAR = {
  type: "linear",
  angle: 135,
  stops: [
    [0, "#ff0000"],
    [1, "#0000ff"],
  ],
};
const RADIAL = {
  type: "radial",
  center: [0.25, 0.5],
  radius: [60, 30],
  stops: [
    [0, "#ff8800"],
    [1, "#0044ff00"],
  ],
};

/** One rule of the contract each: the scene node, and its picture drawn without the preview. */
const CASES = [
  {
    // Twice the size, centered: 24 px free on both sides.
    node: vector("contain", box(24, 24, 96, 48), {
      stroke: stroke("#2563eb", 2),
      parts: [{ d: "m21 21-4.34-4.34M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0" }],
    }),
    svg: `<g transform="translate(48 24) scale(2)" fill="none" stroke="#2563eb" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21 21-4.34-4.34M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0"/></g>`,
  },
  {
    // An origin that is not 0,0, and ink outside the view box on both sides.
    node: vector("overflow", box(168, 24, 48, 48), {
      viewBox: [0, -960, 960, 960],
      fill: "#0f766e",
      parts: [{ d: "M-240-720h1440v480H-240z" }],
    }),
    svg: `<rect x="156" y="36" width="72" height="24" fill="#0f766e"/>`,
  },
  {
    node: vector("rules", box(264, 24, 48, 48), {
      fill: "#7c3aed",
      parts: [
        { d: RING, fillRule: "evenodd" },
        { d: "M9 9h6v6H9z", fill: "#f59e0b", opacity: 0.5 },
      ],
    }),
    svg: `<g transform="translate(264 24) scale(2)"><path d="${RING}" fill="#7c3aed" fill-rule="evenodd"/><path d="M9 9h6v6H9z" fill="#f59e0b" fill-opacity=".5"/></g>`,
  },
  {
    node: vector("rocket", box(360, 24, 72, 72), {
      viewBox: [0, 0, 36, 36],
      parts: ROCKET.map((d, k) => ({
        d,
        ...(ROCKET_FILLS[k] ? { fill: ROCKET_FILLS[k] } : {}),
      })),
    }),
    svg: `<g transform="translate(360 24) scale(2)">${ROCKET.map((d, k) => `<path d="${d}" fill="${ROCKET_FILLS[k] ?? INK}"/>`).join("")}</g>`,
  },
  {
    // A sharp corner past the miter limit of 4, and one part that merges its own width.
    node: vector("strokes", box(24, 120, 48, 48), {
      stroke: stroke("#be123c", 2, { cap: "butt", join: "miter", dash: [3, 2] }),
      parts: [
        { d: "M2 4h20M2 8h20" },
        { d: "M3 12l18 2-18 2", stroke: { dash: [40, 0] } },
        { d: "M4 21h16", stroke: { width: 4, cap: "square", dash: [40, 0] } },
      ],
    }),
    svg: `<g transform="translate(24 120) scale(2)" fill="none" stroke="#be123c" stroke-width="2"><path d="M2 4h20M2 8h20" stroke-dasharray="3 2"/><path d="M3 12l18 2-18 2"/><path d="M4 21h16" stroke-width="4" stroke-linecap="square"/></g>`,
  },
  {
    // The node's opacity is a group: the stroke hides the fill under it.
    node: vector(
      "group",
      box(120, 120, 48, 48),
      {
        fill: "#ef4444",
        stroke: stroke("#1d4ed8", 6),
        parts: [{ d: "M5 5h14v14H5z" }],
      },
      { opacity: 0.5 },
    ),
    svg: `<g transform="translate(120 120) scale(2)" opacity=".5"><path d="M5 5h14v14H5z" fill="#ef4444" stroke="#1d4ed8" stroke-width="6" stroke-linejoin="round"/></g>`,
  },
  {
    // The gradient is a CSS background of the whole box, cut to the disc.
    node: vector("linear", box(216, 120, 96, 48), {
      fill: LINEAR,
      parts: [{ d: DISC }],
    }),
    css: `left:216px;top:120px;width:96px;height:48px;background:linear-gradient(135deg,#ff0000,#0000ff);clip-path:path('M48 4a20 20 0 1 0 0 40 20 20 0 1 0 0-40')`,
  },
  {
    node: vector("radial", box(360, 120, 96, 48), {
      fill: RADIAL,
      parts: [{ d: DISC }],
    }),
    css: `left:360px;top:120px;width:96px;height:48px;background:radial-gradient(60px 30px at 25% 50%,#ff8800,#0044ff00);clip-path:path('M48 4a20 20 0 1 0 0 40 20 20 0 1 0 0-40')`,
  },
];

const HOSTILE = 'https://hostile.invalid/x"/><script>window.pwned=1</script>';
const live = [
  vector("outline", box(24, 24, 48, 48), {
    stroke: stroke("#111827", 2),
    parts: [{ d: DISC }, { d: "M8 12h8", stroke: { color: "#16a34a" } }],
  }),
  vector("tint", box(96, 24, 48, 48), {
    fill: "#ff0000",
    parts: [{ d: "M2 2h20v9H2z" }, { d: "M2 13h20v9H2z", fill: "#0000ff" }],
  }),
  vector("shade", box(168, 24, 48, 48), {
    fill: "#ff0000",
    parts: [{ d: DISC }],
  }),
  vector(
    "night",
    box(240, 24, 48, 48),
    { fill: "#93c5fd", parts: [{ d: DISC }] },
    { effectiveTheme: "dark" },
  ),
  vector("hostile", box(312, 24, 48, 48), {
    fill: `url(${HOSTILE})`,
    stroke: stroke("red}body{display:none", 2),
    parts: [
      { d: `M2 2h20v20H2z"/><image href="${HOSTILE}` },
      { d: "M2 2h9v9H2z", fill: `url(${HOSTILE})` },
      { d: "M2 2h9v9H2z", fill: "#00ff00" },
    ],
  }),
  vector(
    "ghost",
    box(24, 24, 0, 0),
    { fill: "#ff0000", parts: [{ d: DISC }] },
    { hidden: true },
  ),
];
const restyle = (id, patch) =>
  live.map((node) =>
    node.id === id ? { ...node, vector: { ...node.vector, ...patch } } : node,
  );
const LIVE_STATES = {
  hover: restyle("outline", {
    fill: "#fde047",
    stroke: stroke("#dc2626", 2),
  }),
  pressed: restyle("shade", { fill: LINEAR }),
};

const FRAMES = {
  icons: { size: [612, 192], nodes: icons },
  cases: { size: [480, 192], nodes: CASES.map((entry) => entry.node) },
  live: { size: [384, 96], nodes: live, states: LIVE_STATES },
};
/** Vectors people miss on Canvas2D: every shown one, never `ghost`. */
export const SHOWN = { icons: 14, cases: 8, live: 5 };

const fade = (name, on, fill) => ({
  name,
  on,
  duration: 400,
  easing: "linear",
  keyframes: [{ fill }],
});
const AUTHORED = {
  tint: { animations: [fade("tint", "click", "#00ff00")] },
  night: { animations: [fade("ink", "click", { tokenId: "ink" })] },
  outline: { states: { hover: { stroke: { color: "#dc2626" } } } },
  shade: { states: { pressed: { fill: LINEAR } } },
};
const snapshot = {
  schemaVersion: 1,
  projectId: PROJECT,
  slug: PROJECT,
  name: "Vector fixture",
  revision: REVISION,
  nodes: [
    { id: "page", parentId: null, sortKey: 0, kind: "page", props: {} },
    ...Object.entries(FRAMES).flatMap(([id, { size, nodes }], i) => [
      {
        id,
        parentId: "page",
        sortKey: i,
        kind: "frame",
        props: { name: id, width: size[0], height: size[1] },
      },
      ...nodes.map((node, k) => ({
        id: node.id,
        parentId: id,
        sortKey: k,
        kind: "vector",
        props: AUTHORED[node.id] ?? {},
      })),
    ]),
  ],
  tokens: [
    {
      id: "ink",
      name: "Ink",
      type: "color",
      value: { default: "#000000", themes: { dark: "#ffffff" } },
    },
  ],
  styles: [],
  fonts: [],
  assets: [],
  notes: [],
  truncated: false,
  retention: { oldestCommitRevision: 1, idempotencyPolicy: "retained" },
};

function job(frameId, state = "default") {
  const { size, nodes, states } = FRAMES[frameId];
  const [width, height] = size;
  const sourceSceneKey = `${frameId}-${state}`;
  const frame = sceneNode(frameId, "frame", null, box(0, 0, width, height), {
    fill: "#ffffff",
  });
  return {
    jobId: sourceSceneKey,
    projectId: PROJECT,
    revision: REVISION,
    frameId,
    status: "ready",
    sceneKey: sourceSceneKey,
    scene: {
      schemaVersion: 1,
      coordinateSpace: "frame",
      provenance: {
        projectId: PROJECT,
        revision: REVISION,
        frameId,
        viewport: { width, height },
        theme: "default",
        state,
        sceneVersion: "scene-3",
        rendererVersion: "web-4",
        sourceSceneKey,
        fontManifestHash: "",
        assetManifestHash: "",
      },
      nodes: [
        frame,
        ...(states?.[state] ?? nodes).map((node) => ({
          ...node,
          parentId: frameId,
        })),
      ],
      fonts: [],
      assets: [],
      diagnostics: [PNG_NOTE],
    },
  };
}

/** A frame whose scenes a server made, by state, with the nodes they were made of. */
function made({ scenes }, state) {
  const scene = scenes[state] ?? scenes.default;
  const { frameId, sourceSceneKey } = scene.provenance;
  const own = { projectId: PROJECT, revision: REVISION };
  return {
    jobId: `${sourceSceneKey}-${state}`,
    ...own,
    frameId,
    status: "ready",
    sceneKey: sourceSceneKey,
    scene: { ...scene, provenance: { ...scene.provenance, ...own } },
  };
}

/** The body of one GET, or undefined for a path the fixture does not have. */
function answer(url, more) {
  const { pathname, searchParams: query } = url;
  if (pathname.endsWith("/viewer/auth"))
    return { authenticated: true, required: false };
  if (pathname.endsWith("/viewer")) return { readOnly: false };
  if (pathname === "/api/v1/projects")
    return {
      projects: [
        {
          projectId: PROJECT,
          slug: PROJECT,
          name: "Vector fixture",
          revision: REVISION,
        },
      ],
    };
  if (pathname.endsWith("/snapshot")) {
    const nodes = Object.values(more).flatMap((frame) => frame.nodes);
    return { ...snapshot, nodes: [...snapshot.nodes, ...nodes] };
  }
  if (pathname.endsWith("/scene")) {
    const [frameId, state] = [query.get("frameId"), query.get("state") ?? "default"];
    return more[frameId] ? made(more[frameId], state) : job(frameId, state);
  }
  if (pathname.endsWith("/scenes"))
    return {
      projectId: PROJECT,
      revision: REVISION,
      pageId: "page",
      jobs: Object.keys(FRAMES).map((id) => job(id)),
      total: Object.keys(FRAMES).length,
      nextOffset: null,
    };
}

/**
 * The read-only API of the fixture project on a free port; its event stream stays silent. `more`
 * are frames by ID, each with its authored `nodes` and a `scenes` object by state.
 */
export async function startApi(more = {}) {
  const server = createServer((req, res) => {
    const url = new URL(req.url, "http://fixture");
    if (url.pathname.endsWith("/events")) {
      res.writeHead(200, { "content-type": "text/event-stream" });
      return void res.write(": connected\n\n");
    }
    const body = answer(url, more);
    res.writeHead(body ? 200 : 404, { "content-type": "application/json" });
    res.end(JSON.stringify(body ?? { error: { code: "NOT_FOUND" } }));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    baseURL: `http://127.0.0.1:${server.address().port}`,
    close() {
      server.closeAllConnections();
      return new Promise((resolve) => server.close(resolve));
    },
  };
}

/** The same frame at `at` without the preview: plain SVG, and CSS where a box matters. */
export function reference(frameId, at) {
  const [width, height] = FRAMES[frameId].size;
  const shapes =
    frameId === "icons"
      ? iconsAsSvg
      : CASES.map((entry) => entry.svg ?? "").join("");
  const boxes = frameId === "icons" ? [] : CASES.filter((entry) => entry.css);
  return `<!doctype html><style>body{margin:0;background:#fff}#frame{position:absolute;left:${at.x}px;top:${at.y}px;width:${width}px;height:${height}px}#frame>*{position:absolute}</style><div id="frame"><svg width="${width}" height="${height}">${shapes}</svg>${boxes.map((entry) => `<div style="${entry.css}"></div>`).join("")}</div>`;
}

/** Areas to compare one by one, grown where a case paints outside its box. */
export const areas = (frameId) =>
  FRAMES[frameId].nodes.map(({ id, bounds: b }) => ({
    id: ICONS[Number(id.split("-")[1])]?.name ?? id,
    ...box(b.x - 16, b.y - 16, b.width + 32, b.height + 32),
    inner: b.width * b.height,
  }));
