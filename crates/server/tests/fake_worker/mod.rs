//! A deterministic protocol process in place of Chromium, so every outcome of the `chromium`
//! backend can be produced at will. The frame ID picks it: `slow…` computes for a second,
//! `brief…` for a quarter of one, `hang…` never answers, `broken…` fails to compute and `unpaintable…` computes but fails to
//! paint. Any other frame computes from authored x/y/width/height, each character of a text
//! 10 px wide on one line, whatever its features, and paints as one color.
const SCRIPT: &str = r#"
import { createInterface } from 'node:readline';
import { crc32, deflateSync } from 'node:zlib';
const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
};
const png = (width, height) => {
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 6, 0, 0, 0], 8);
  const row = Buffer.alloc(1 + width * 4, 200);
  row[0] = 0;
  for (let x = 0; x < width; x++) row[4 + x * 4] = 255;
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', head),
    chunk('IDAT', deflateSync(Buffer.concat(Array(height).fill(row)))),
    chunk('IEND', Buffer.alloc(0)),
  ]).toString('base64');
};
const node = (n, origin) => {
  const p = n.props;
  const x = n.parentId ? origin.x + (p.x ?? 0) : 0;
  const y = n.parentId ? origin.y + (p.y ?? 0) : 0;
  const placed = { id: n.id, parentId: n.parentId, kind: n.kind, effectiveTheme: 'default',
    fill: 'transparent',
    opacity: p.opacity ?? 1, clip: p.clip ?? n.kind === 'frame', clipAuthored: p.clip === true };
  if (p.visible === false) {
    return { ...placed, bounds: { ...origin, width: 0, height: 0 }, lines: [], hidden: true };
  }
  const lines = p.text === undefined ? []
    : [{ text: p.text, x: 0, y: p.fontSize, width: p.text.length * 10 }];
  const four = (value) => [value, value, value, value];
  return { ...placed, bounds: { x, y, width: p.width, height: p.height }, lines,
    fontId: p.fontId, fontSize: p.fontSize,
    ...(p.textPath && { textPath: { ...p.textPath, offset: 0, bounds: { x: 0, y: 0, width: 9, height: 9 } } }),
    radius: p.radius ?? 0, ...(p.cornerSmoothing && { cornerSmoothing: p.cornerSmoothing }),
    ...(p.stroke && { stroke: { ...p.stroke, color: four(p.stroke.color), width: four(p.stroke.width) } }) };
};
const compute = (input) => {
  const at = new Map();
  const nodes = input.nodes.map((n) => {
    const placed = node(n, at.get(n.parentId));
    at.set(n.id, placed.bounds);
    return placed;
  });
  const { projectId, revision, frameId, viewport, theme, state } = input;
  return { scene: { schemaVersion: 1, nodes, fonts: input.fonts, assets: [], diagnostics: [],
    provenance: { projectId, revision, frameId, viewport, theme, state } }, readiness: [] };
};
const answer = async (r) => {
  const frame = r.op === 'compute' ? r.input.frameId : r.scene.nodes[0].id;
  if (frame.startsWith('hang')) await new Promise(() => setInterval(() => {}, 1000));
  if (r.op === 'compute') {
    const time = frame.startsWith('slow') ? 1000 : frame.startsWith('brief') ? 250 : 0;
    if (time) await new Promise((resolve) => setTimeout(resolve, time));
    if (frame.startsWith('broken')) return { status: 'failed', code: 'LAYOUT_WORKER_FAILED', message: 'No layout' };
    return { status: 'ready', ...compute(r.input) };
  }
  if (frame.startsWith('unpaintable')) return { status: 'failed', code: 'RESOURCE_NOT_READY', message: 'Font is not ready' };
  const { width, height } = r.scene.provenance.viewport;
  const [w, h] = [Math.ceil(width * r.scale), Math.ceil(height * r.scale)];
  return { status: 'ready', base64: png(w, h), width: w, height: h,
    provenance: { browserVersion: 'fake', runtimeVersion: process.version } };
};
for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  console.log(JSON.stringify({ id: request.id, ...(await answer(request)) }));
}
"#;

/// A workspace whose `worker/cli.mjs` is the fake: set it as `Config::workspace`.
pub fn workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("worker")).unwrap();
    std::fs::write(dir.path().join("worker/cli.mjs"), SCRIPT).unwrap();
    dir
}
