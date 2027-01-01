# Integration contract v1

`PLAN.md` remains the source of requirements. This contract aligns independently owned modules; changes require updating consumers and evidence.

## HTTP viewer surface

The default listener remains loopback-only. An optional separate public viewer
listener exposes the read/export surface with the same shared state, while
excluding MCP, POST project creation and POST font import for every Host. Its
SSE (live updates) is off unless the server enables it.
It accepts only GET/HEAD and POST to the exact login and exports paths. Encoded/ambiguous paths
and other mutation methods are denied. `GET /api/v1/viewer` returns
`{readOnly:false,liveUpdates:true,overscan:<ratio>,server:{name:"FAgent",version}}` locally and
`{readOnly:true,liveUpdates:<bool>,overscan:<ratio>,server:{name:"FAgent",version}}` publicly,
before sign-in. `server` names the server and its `fagent-server` crate version, so a client
(for example the desktop app's port test) can tell a FAgent listener from another process; an
older server omits it and is recognized by the boolean `readOnly`. `overscan` is
the Vello engine's overscan ratio per side (`FAGENT_VIEWER_OVERSCAN` / 100, 0 to 0.5, default
0); a missing or out-of-range value (older server) means 0. `readOnly` lets the font UI hide imports while retaining
downloads. `liveUpdates:false` tells the viewer not to open an `EventSource`: it
shows the revision current when the page loaded, and a reload shows newer work. A
missing `liveUpdates` (older server) means `true`. The server enforces both
independently of UI: with live updates off, public `GET /api/v1/events` and
`GET /api/v1/projects/:projectId/events` return 403 `PUBLIC_LIVE_DISABLED`
(`retryable:false`), after the sign-in and project-visibility checks, so a locked
viewer still gets 401 and a private or unknown project still gets 404.
Public scene/job/export/font responses project generated resource URLs onto the
configured HTTPS origin; cached jobs, worker callbacks, local responses and
authored strings keep their original values. See [public sharing](SERVER.md#public-viewer-through-tailscale-funnel)
for configuration and the scope of shared access.

`GET /api/v1/viewer/auth` returns `{authenticated,required}`. Local access
and public access with the password disabled report `{authenticated:true,required:false}`.
Public `POST /api/v1/viewer/auth` takes `{password}` with the configured
Origin. Success issues the session cookie and reports
`{authenticated:true,required:true}`. An incorrect password returns 401 and
throttling returns 429. With password protection enabled, public data routes,
downloads, export, and event streams require a valid session cookie.
Public project reads are further restricted to projects with
`privacy_status: "public"`. Private projects are omitted before pagination.
Direct URLs, resources and jobs owned by private projects return 404.

Font inventory/import and exact-byte download routes are specified in
[Project fonts](FONTS.md). MCP `list_fonts` preserves pagination and adds
`mediaType`, `byteSize`, `source` and `downloadUrl`. Font `family` remains authored
metadata; shared rendering uses an internal hash/weight/style CSS family.

Base `/api/v1`, localhost. Success returns the described JSON value; failures return `{ "error": { "code", "message", "retryable", "currentRevision"? } }` with an appropriate HTTP status. No filesystem paths.

- `GET /projects` → `{ projects: ProjectRef[], nextCursor?: string|null }`. ProjectRef: `{ projectId, slug, name, revision, schemaVersion?, privacy_status: "public"|"private" }`.
- `GET /projects/:projectId` → ProjectRef. The URL accepts a project ID or slug.
- `POST /projects` with `{slug,name}` → ProjectRef with `privacy_status: "private"`. Local only.
- `PATCH /projects/:projectId` with `{privacy_status}` → updated ProjectRef. Local only. The authored revision stays the same. The equivalent MCP tool is `update_project` with `{projectId,privacy_status}`.
- `GET /projects/:projectId/snapshot` → HTTP snapshot with `schemaVersion`, `projectId`, `slug`, `name`, `revision`, `privacy_status`, `nodes`, `tokens`, `styles`, `assets`, `fonts`, `notes`, `retention`, `truncated:false`. Notes: `{id,nodeId,virtualPath?,text,author?,resolved?,replies?}` (see `docs/SERVER.md` "Notes"); `virtualPath` is set when the note was written on a virtual ID (`card/title` is stored as `nodeId:"card"`, `virtualPath:"title"`). Nodes: `{id,parentId,sortKey,kind,props}`; `sortKey` is a number (integer sibling index), not a string. Authored data is not replaced by computed data.
  - `?nodeFormat=rows` opts into `nodeFormat:"rows-v1"` with `nodeColumns:["id","parentId","sortKey","kind","props","extra"]`. Each node becomes an array in that order. `parentId` remains nullable. The trailing `extra` object, when present, contains additional top-level node fields. All other snapshot fields use the default representation.
  - Both formats return a strong, format-specific `ETag` on GET and HEAD. Visibility changes the ETag even if the authored revision stays the same. Cache control is `private, no-cache` locally and `no-store` on the public listener. A matching `If-None-Match` returns a bodyless `304 Not Modified` after authoritative project lookup and access checks. IDs and slugs for the same project select the same representation. See [HTTP snapshot cache](MOKA-SNAPSHOT-CACHE.md#http-snapshot-response-cache).
- `GET /projects/:projectId/events?cursor=<projectId>:<revision>` → SSE. Durable `commit` event data `{projectId,revision,changedIds}`, SSE id `<projectId>:<revision>`. `reset_required` data `{projectId,currentRevision,reason}`. `scene_ready` includes `{projectId,revision,sceneKey,jobId}`. Heartbeats are comments. Last-Event-ID also accepted. Register before snapshot/read durable log to avoid a gap; replay after cursor.
  The same stream carries **non-durable workspace hints** without an SSE `id`: `project_created` `{projectId,slug,name,revision}` after a successful `create_project` (MCP or `POST /projects`), and `project_activity` `{projectId,revision}` when **another** project commits. Clients refetch `GET /projects` on reconnect or `reset_required`.
- Both SSE routes return 403 `PUBLIC_LIVE_DISABLED` on a public listener whose live updates are off (see above); the local listener always serves them.
- `GET /events` → SSE workspace hints and heartbeat comments every 10 s. No cursor, replay or query parameters (`INVALID_REQUEST` otherwise). A broadcast overflow sends `reset_required` `{reason:"buffer_overflow"}` and ends the stream.
- Project and workspace SSE send `project_visibility_changed` with `{}` and
  no cursor ID when the visible list may change. The public listener suppresses
  private project hints and ends streams whose project becomes private.
- `GET /projects/:projectId/scene?frameId=...&revision=...&width=...&height=...&theme=default&state=default` → RenderJob below. This is a read request for a computed representation and may enqueue bounded work. Scene revision must exactly match requested revision. Another revision returns `REVISION_UNAVAILABLE` with `currentRevision`: this route and `POST /projects/:projectId/exports` serve the latest revision only. MCP `render_frame` and explicit-revision reads rebuild an earlier revision within a bounded window (Task 39; `SERVER.md`); outside it the error also carries `oldestRevision`.
- `POST /projects/:projectId/exports` → `{projectId,revision,exports:[{nodeId,jobId,status,files?,error?}]}`. Body is the `export_nodes` MCP arguments without `projectId` and `preview`: `nodeIds` (1–8), optional `settings` (1–8), `theme`, `revision`, `waitMs` (0–10000). The exact MCP runtime schema, cross-field validation, pixel/queue budgets and pipeline apply. `projectId` or `preview` (MCP only) in the body and unknown fields are rejected. Same Host/Origin guard as other routes. This requests computed files and never changes the authored revision. Poll pending jobs with `GET /jobs/:jobId`, then download the returned file URL.
- `GET /jobs/:jobId` → RenderJob.
- `GET /jobs/:jobId/image` → PNG when ready, otherwise structured readiness error.
- `GET /jobs/:jobId/pictures` → `{paints:[{paint,uri,area}],nodes:[{nodeId,uri,area}],outlines:[{nodeId,parts}]}`: what of the scene the HTML preview cannot make itself, drawn when it is first asked for and kept with the job. `paint` is a noise, pattern or mesh as the scene has it, without its `blendMode`; `nodes` are those with a `halftone` or a `dither`. `uri` is a PNG as a data URI at 2 pixels per px, or fewer where the files would be more than 22 MB together, `area` `[x,y,width,height]` in px: of a tile from the corner of the box, `[0,0,1,1]` for a mesh, in the scene for a node. `outlines` are those of the strokes of vectors with a `taper`: path data in view box units, or null, for each part. `IMAGE_NOT_READY` while the job has no scene.
- `GET /jobs/:jobId/files/:index` → one file of a ready export job (`export_nodes`) with its MIME type and an attachment `Content-Disposition`; `FILE_NOT_FOUND` 404 for a wrong index or a render job, `IMAGE_NOT_READY` 409 while pending/failed.
- `GET /projects/:projectId/assets/:assetId` → verified project asset bytes and correct MIME type.
- Bundled font endpoint `/api/v1/fonts/font_bundled` serves the exact licensed fixture font.

RenderJob: `{ jobId, status: "pending"|"ready"|"failed", projectId, revision, frameId, sceneKey?, scene?, provenance?, readiness?, diagnostics?, error?, imageUrl? }`. Ready `scene` conforms to `renderer/types.ts`; scene nodes may carry `clipAuthored: true` (the author set `clip: true`; text diagnostics only, painting reads `clip`), `stroke {color[4], width[4], align, dash?}` (sides [top, right, bottom, left], present only when a side is wider than 0; `scene-2`/`web-2`; `dash` `[on, off]` px only when authored (never for a solid `dash: []`), with one width and color on every side; Task 65, only with a `dash`: `dashes`, all 4, 6 or 8 lengths of a longer pattern, `dashOffset` when not 0 and `cap` `round` or `square`, which Canvas2D reports as `CANVAS_NOT_DRAWN`; `paint`, Task 65, what every side is painted with, `color` then being its mean), `textStroke` and `textShadow` (Task 65: see [Outlines and shadows of text](#outlines-and-shadows-of-text)), `fontFeatures`, `fontVariations`, the `style` and `color` of a `decoration` and the `gaps` of a line (Task 65: see [Setting and underlines of text](#setting-and-underlines-of-text)), `extraFills` (Task 65: at most 7 fills painted over `fill`, in order, omitted when empty; a box whose fill Canvas2D cannot draw has it here, over a `transparent` `fill`: see [Paints](#paints); drawn by the Vello engine, the `vello` export, SVG and the HTML preview, other renderers draw `fill` alone and their scenes carry a `CANVAS_NOT_DRAWN {property, count, nodeIds}` diagnostic), `cornerSmoothing` (Task 65: 0..1 on boxes, only when above 0 and with a `radius`; drawn by the Vello engine, the `vello` export, SVG and the HTML preview, other renderers draw round corners and report `CANVAS_NOT_DRAWN`), `extraStrokes` (Task 55: the painted entries of an authored stroke list after the first, in order, bottom first; never without `stroke`, at most 3, omitted when empty; drawn only by the Vello engine, the `vello` export and the HTML preview, other renderers draw `stroke` alone), `effects` (Task 65: `[{type: "blur"|"backdrop-blur", radius}]`, at most one of each type, radius 0..250 px as the standard deviation of CSS `blur()`, resolved, omitted when none shows; `backdrop-blur` never on text and vectors; drawn by the Vello engine, the `vello` export and the HTML preview, SVG draws `blur` alone, other renderers report `CANVAS_NOT_DRAWN`; a frame draws 32 backdrop effects, and the scene names those after them in an `EFFECT_LIMIT {limit, count, nodeIds}` diagnostic) `mask`, `isMask` and `adjust` (Task 65: see [Masks](#masks) and [Adjusted images](#adjusted-images)), and `hidden: true` (`visible:false` on the node or an ancestor below the scene root: zero bounds at the parent's origin, no lines, never painted or hit; omitted otherwise); its provenance source revision is authoritative. Failure never returns success for strict PNG. Scene can be present with missing-resource diagnostics for labeled non-strict viewer placeholders, while strict export fails.

ExportJob (same routes and job table): `{ jobId, kind: "export", nodeId, status, projectId, revision, frameId (the root frame), sceneKey, provenance?, readiness?, files?: [{ url, fileName, format, mimeType, scale, width, height, bytes }], error? }`; never `scene` or `imageUrl`. A failed export (for example `EMPTY_BOUNDS`, `PIXEL_BUDGET`, `EXPORT_SCALE_RANGE`) has `status: "failed"`; a `PIXEL_BUDGET` error (render or export) carries `maxPixels`, `requestedPixels` and `maxScale` (or `maxHeight` for a hug root over budget at scale 1). Details: `docs/SERVER.md`, "Exporting node images".

`sceneKey` equals `scene.provenance.sourceSceneKey`. Successful PNG metadata also
includes MIME, dimensions, scale and runtime identity. Chromium jobs keep
their actual `browserVersion`/`runtimeVersion`. Native (`vello`) jobs instead carry
`engine: "native"`, `engineVersion: "fagent-paint-vello-0.1.2/vello_cpu-0.4.0"`
and `runtimeVersion: "rust-native"`, with no invented `browserVersion`.
Native and Chromium pipeline fingerprints/cache identities are separate. Cache keys
bind immutable input, revision, concrete design theme/state, scale and a startup
pipeline/runtime fingerprint. Restart after replacing runtime or pipeline files.
Failed jobs remain inspectable by ID; a new enqueue can retry the same request.
A queued commit prerender that a newer one replaces is dropped without a record;
retention evicts unrequested prerenders before requested jobs. `QUEUE_FULL`
carries `retryAfterMs` (estimated time for the jobs ahead) and `hint`; prerenders
never cause it for requested renders.
Old completed jobs never overwrite another job or the viewer's chosen revision.

## Browser integration

Frontend package in `web/`, built to `web/dist`. Its dev server proxies `/api` to backend, default backend `http://127.0.0.1:3847`. Production backend serves built viewer and SPA entry.

Viewer imports shared renderer source from `renderer/`, calls resource loading + `drawScene` on an offscreen canvas, and mounts it in Konva for pan/zoom/selection overlays. No frontend layout engine or text rewrap. Source manifest URLs are controlled HTTP URLs. Scene rendering uses strict=false for labeled resource placeholders; status exposes diagnostics.

Layers ordered by `sortKey` within parent. Page/frame selection derives from authored nodes; frame scene includes only descendants. Local selection/pan/zoom/viewport do not mutate design or revision.

### Responsive layout

Child `width` and `height` accept literal decimal strings from `"0%"` to
`"100%"`. The corresponding parent axis must be numeric or follow a fill or
percentage chain to a numeric size. The selected frame uses the render viewport
as its root size, except that a `height:"hug"` root (row/column layout only)
takes its content height; the scene viewport reports it and children cannot
fill or take a percentage of it. Percentages use the parent's content box in a stack and its
padding box under free positioning. Pixel min/max bounds still apply.

Containers may set `layout.breakpoints` to up to eight `{maxWidth, layout}`
objects with unique, strictly increasing integer thresholds from 1 to 100000.
The first rule with `viewport.width <= maxWidth` supplies the complete layout.
Above all thresholds, the base layout applies. Every rule is validated in all
themes and follows the same wrap guards. Render, preview and `inspect_layout`
share the computed scene for the same revision, viewport, theme and state.

Every node except pages may set `responsive` (Task 58) to up to eight
`{maxWidth, props}` entries with the same thresholds and selection rule: at the
selected frame's render viewport width, the first entry with `viewport.width <=
maxWidth` patches the node's `visible`, `x`, `y`, `width`, `height`, `minWidth`,
`maxWidth`, `minHeight` and `maxHeight` (same values and token refs as the base
keys; other keys stay base). It is a media query, not a container query. Scene
input preparation (`fagent_scene_input::frame_input`) applies it once and drops
the key, so the layout crate, every renderer and export see plain props; the
scene root ignores its own list when it is a page child (its box is the viewport);
a nested frame rendered alone applies it. A non-empty list on a
non-component root frame is rejected (`[]` passes); component roots and page-level
instances (scene roots when rendered alone) may carry one, but page-level component root
entries never set `x`/`y` (each instance places itself), nor do a page-level
instance's. Storage runs the size checks (definite axes for percentages, fill
inside hug, min/max, wrap minima) at every width interval defined by the node's
and its ancestors' thresholds, naming the width in the message; like render, it
never applies the list of a page child (a scene root), while an instance placed
inside a frame is checked with its root list applied. Reads keep the authored
list in `props` and the resolved base plus list in `resolvedProps`; viewport
reads show the effect in computed bounds.

Viewer addresses use `/?project=<projectId>&page=<pageId>&frame=<frameId>[&node=<nodeId>]`.
All query values are percent-encoded stable IDs, including virtual IDs with `/`.
The three required scope keys open without a selected node; `frame=:all:` denotes
all frames on the page. The optional `node` selects an element and is omitted on
deselection. Partial addresses are completed after authoritative reads. The URL
owns selection; localStorage does not participate. Browser Back/Forward restores
scope without reload. Explicit navigation pushes history; defaults/fallback and
revision cleanup replace it, preserving unrelated query/hash and `history.state`.
Canonical copied links omit unrelated query/hash, viewport and cached job IDs.
All addresses load the latest revision. Removed or moved
nodes use the viewer's visible missing-selection notice and scope fallback. AI
clients URL-decode the query once, confirm `find_nodes {projectId,ids:[nodeId]}`,
then read `get_design_context {projectId,frameId}` and verify ancestry. Use
`get_subtree {projectId,nodeId}` for a smaller authored read. An AI
must report missing/moved IDs rather than silently substituting a different node.

## MCP/domain

MCP Streamable HTTP `/mcp`, versioned typed schemas and bounded results. Public storage/layout types remain authoritative for exact Rust signatures. Domain operations are ordered: `create_node`, `update_node`, `reparent_node`, `reorder_node`, `delete_subtree`, `duplicate_subtree`, `upsert_token`, `upsert_style`. Resource imports use bounded bytes, never arbitrary filesystem paths. Mutation result shapes (commit fields and the optional `deletedNoteIds` and `idMap`) are defined in [`SERVER.md`](SERVER.md) and [`SERVER-OPERATIONS.md`](SERVER-OPERATIONS.md). See worker reports for validation and limits.

`apply_batch` / `apply_batch_file` commit in writer order with last-writer-wins per
top-level props key and `(parentId, position)` (Task28 I3): `expectedRevision` is
optional, a stale one commits and the result lists `concurrent` overwrites
(`docs/SERVER.md`). With `strict:true` they optionally accept `pageIds` (1–100
distinct existing pages): `expectedRevision` is the revision of the actual
authored read, the backend derives page and transitive shared-resource guards
and permits unrelated newer commits; without `pageIds` strict global revision
matching applies. Scoped success adds `editGuard {projectId,expectedRevision,
pageIds,strict}` (`strict:false` means the page guards were not enforced); `get_edit_context {projectId,pageIds}` returns guard metadata and up to
100 dependency keys from one snapshot, without design data or internal paths.
Never replace an older design read's revision with a newer metadata-only guard.
Project revision remains the identity for snapshots/SSE/jobs/cache. Unsupported
scoped operations fail explicitly; shared writes, notes, page/global navigation
structure and first-root creation use strict mode after rereading. Complete
coverage, persistence, conflict recovery and limits: [page concurrency](PAGE-CONCURRENCY.md).

Tool arguments are checked against the published bounded schema at runtime.
Tree/context/resource reads return one authored revision, `truncated` and
`nextCursor`. Cursors bind project, revision, tool and query scope/filters/bounds;
changing scope or advancing revision requires restarting pagination. A response
budget never silently discards a complete item. An item exceeding the byte
budget returns `CONTEXT_ITEM_TOO_LARGE` with `error.field` (the response array, or
the largest metadata field when metadata alone does not fit), `itemId` when the
item has one, `bytes` and `budget`; the message suggests only actions that can
help (a property filter, `get_subtree` for one master, fewer viewports), and a
larger budget only while the request is below the 65,536 maximum.
Each page is capped at 200 tree entries and 64 KiB, with at most 100 items per
resource kind. `depth` (0–8) filters nodes by distance from the scope root (depth 0);
deeper nodes are never listed, and a node whose children were cut carries
`omittedChildren`. Without `depth` the whole scope is listed (`limits.depth: null`).
Resource-only continuation pages are valid.

Design context keeps authored `props` and adds `resolvedProps`, plus authored
token/style values and `resolvedValue` for the requested concrete design theme.
The node `props` field is never computed geometry. Theme aliases and fallback
rules are specified in `RESOLUTION.md`. Interaction state supports default, hover,
pressed, focus and disabled, with paint-only flat overrides after layout; see
[Interaction states](INTERACTION-STATES.md) for context, rendering and diagnostics.
Navigation links (`props.links`, `flowStart`) are authored data; `get_design_context.navigation` summarizes them.
The viewer currently requests the default design theme; its light UI theme is
independent. Snapshot database `schemaVersion:4` is separate from scene/API
representation schema 1.

Components are authored `frame` nodes with `props.component:{name}`. An authored
`instance` has `componentId`, optional sizing/position/name/visibility,
root paint and `layout` keys (`INSTANCE_KEYS`, including `states` and `clip`) and
`overrides` keyed by master descendant ID or `<nestedInstanceId>/<descendantId>`,
limited to `OVERRIDE_KEYS` (paint, text, visibility, `states`, `clip`, text paint,
sizing and `layout` keys; no font keys or position). The lists are in [Components and instances](COMPONENTS.md). Storage expands these references before resolution/layout; the engine
and renderer receive ordinary frames and stable virtual children
`<instanceId>/<masterChildId>`. Virtual children are read-only. Snapshot and bundle
data always retain authored references, never the expanded tree.

Slots (Task 59): a master descendant frame with `slot:true` (empty in the master) is a
slot. The authored children of an instance are its slot content: each carries
`slotId` naming a slot of that instance's master and keeps its authored ID. Two parents
apply. Authored reads (snapshot, outline, subtree, reference context) report the
authored `parentId`, the instance. The expansion (scenes, the engine input,
`instances:"expand"` context, `inspect_layout`, `find_nodes`) reports the placed parent
`<instanceId>/<slotId>`, which is read-only like every virtual node; create slot
content with `parentId` set to the instance. Instance `childCount` and
`computed.children` count virtual nodes only. An instance inside a master cannot have
children yet (`VALIDATION_FAILED`, `parentId`).

`get_design_context` defaults to `instances:"reference"`: scoped instances remain
leaves, `components` lists each needed master definition once as a cursor entry
`{name, rootId, nodes}` (root ID order, before the frame's nodes, at most 100 per
page; a page without definitions has no `components` key), and optional instance
`computed.children` maps virtual IDs to bounds and lines. Needed masters are those
of instances listed within `depth` (all instances without `depth`) plus every
master nested inside them; so `depth:0` lists none. `instances:"expand"` returns the virtual tree and its computed bounds.
The mode is part of cursor identity. Compact resources include dependencies of both
master definitions and placed overrides. Outline/subtree expose instances with
`componentId`, the virtual `childCount` and their slot content as authored children;
virtual IDs can be read directly.
`find_nodes` retains authored instance kinds. It also takes `instances` (default
`"reference"`): reference searches authored nodes and reports matches it skipped inside
instances as `skippedInstanceMatches`; virtual nodes still match when a `nodeId` scope
is on or inside the instance or `ids`/`parentId` name them. `"expand"` searches
effective child text in every instance. The mode is part of cursor identity.
Cycles, nesting beyond 8 levels and an expanded project above 1,000,000 nodes fail
before commit. `COMPONENT_IN_USE` returns `count` and at most 20 `instanceIds`;
virtual mutations return `INSTANCE_CHILD_READONLY`. Component subtrees cannot use
links, flow starts or animations. Master updates invalidate scenes at the new revision.
Notes may name virtual IDs; they are stored on the authored instance with `virtualPath`.
Expansion retains master-root and descendant interaction states; an instance and its
overrides merge `states` per state. Opt-in `resolvedStates` also applies
to reference component definitions. See [Components and instances](COMPONENTS.md).

### Vectors

A `vector` (Task 61) is a leaf that draws SVG path data: an icon or a shape. It stands in a frame
or group, never directly under a page (`parentId`), since a page shows only frames.

| Key | Value | Default |
| --- | --- | --- |
| `path` (required) | SVG path data, or a list of 1–64 `{d, fill?, stroke?, fillRule?, opacity?, op?}`, bottom first | |
| `viewBox` | `[width, height]` or `[x, y, width, height]`, literal numbers | `[24, 24]` |
| `fillRule` | `nonzero` or `evenodd` | `nonzero` |
| `fill` | As on boxes (gradients and images are placed in the node's box), or `"none"` | `#182230` when neither the node nor the entry has a paint |
| `stroke` | One `{color, width?, cap?, join?, miterLimit?, dash?, dashOffset?, taper?}`, centered on the path, lengths in view box units; `color` a solid or a paint over the node's box; `cap` `round`, `butt` or `square`; `join` `round`, `miter` or `bevel`; `miterLimit` 1..100; `dash` [as on boxes](#dashes) | none; width 1, round, miter limit 4 |
| `shadow` | 0..4 layers `{x?, y?, blur?, color, blendMode?}` in px, no `spread`, `inset` or `showBehind` (Task 65) | none |

`create_node` also takes `svg`, markup or the name of a file in the project's inbox, in the place of
`path`, `viewBox` and `fillRule`. It is converted before the batch is stored, so no read, history or
operation of `get_changes` has it, and `update_node` refuses it. The size of the file becomes `width`
and `height`, and an opacity around all of it `opacity`, unless the operation gives them. The batch
result lists the icons by the key that recolors them, `svg:{stroke:[…],fill:[…],count?}`
([rules, limits and codes](SERVER.md#svg-markup-and-files-as-vectors)).

An entry takes the node's paint where it leaves its own out, a stroke key by key; its `fill` and
its stroke are solid, and `"none"` paints nothing. A stroke that gets a color from nowhere is refused. Entries
are objects: a list in the place of one is refused, although layout would read it by position.
`radius`, `cornerSmoothing`, `clip`, `layout`, `theme`, text and image keys fail with `allowedKeys`.

A `shadow` is cast by all that the vector paints, fills and strokes as one shape, and is as strong as its
color, however much they let through; it shows under them too. In a scene it is `vector.shadow`, never the
`shadow` of a box, and `vector.stroke` has the paint in `color`. SVG files draw both, a shadow as a
`<filter>` over a black copy of the paths.

**`op`** (Task 65) on an entry makes all entries one shape: each is put together with what those before it
cover, `union` (what an entry without it does), `subtract`, `intersect` or `exclude`, by its own `fillRule`. The
vector's `fill`, any paint or a list, paints the shape, and its `shadow` follows it. The first entry takes only
`union`. No entry has a `fill`, `stroke` or `opacity` then, and neither the vector nor a state of it a
`stroke`: nothing here has the outline of the result, so the outline to stroke is a path without `op`. Where a
fill rule covers the same, as for a hole in a disc, an SVG file has one path, else a `<mask>`, whose ID is made
of its content so that several files can be in one page; one with `exclude` uses `mix-blend-mode`. Where edges
of two shapes lie on one another, antialiasing can leave a faint line.

**`taper`** (Task 65) of a stroke is `[start, end]`, the shares 0..1 of `width` that it has where a subpath
begins and where it ends, in a straight line by length between; not both 0. `cap` is for each end in its width,
`join` for the corners of the path. A closed subpath has its caps where it begins. `[1, 1]` is even, so that an
entry, a state or an instance can take a taper away. It has no `dash`. An SVG file has the outline as a path.

The view box is drawn whole and centered in the node's box. An unset or `hug` side is that of the
view box, or keeps its ratio beside the other side; a parent does not stretch it.

Limits: 16 KiB and 4,096 commands of path data per node, 1 MiB per frame (`LAYOUT_INVALID` when it
is drawn), numbers within ±100,000. Errors are `VALIDATION_FAILED` at the whole field, for example
`props.path[2].stroke.color`, and quote at most 40 characters of a path.

Tree reads (`get_design_context`, `get_outline`, `get_subtree`) leave `path` out of `props` and
`resolvedProps`, also in component definitions, and give its size: `pathBytes`, and `pathParts` for
a list, beside `props`; `// path=614B/6` in OCD. `properties` with `path` returns it, as do
`find_nodes` with `properties:["path"]` and `get_changes` with `includeOperations`. To copy a vector
use `duplicate_subtree`; to use one in code export it as an SVG file.

With `component:{name}` a vector is a component of its own. An instance of it is one scene node of
kind `vector` under the instance's ID, without a frame around it, and takes the instance keys that
apply to a vector ([Icons](COMPONENTS.md#icons)). It may not stand directly under a page either.

What draws it: every Vello backend, SVG export and the HTML preview. A PNG of a `chromium` server
and the viewer's Canvas2D fallback leave it out and say so (`VECTOR_NOT_DRAWN`).

### Paints

The `fill` of a box, a text or a `vector`, a fill style, the `fill` of a text style, the `color` of a
stroke, and their states and overrides take a solid (hex, `{"tokenId"}`,
`{"styleId"}`) or an object with a `type` (Task 65). Shadows, one side of a stroke and entries of a
vector's `path` take solids.

| `type` | Keys |
| --- | --- |
| `linear` | `angle?` (180), or `from` and `to`; `stops` |
| `radial`, `diamond` | `center?` ([0.5, 0.5]), `radius?` px or [rx, ry] (to the farthest corner), `angle?` (0, turns it), `stops` |
| `conic` | `angle?` (0, up), `center?`, `stops` |
| `solid` | `color`, in a fill style no other style; only needed for an `opacity` or a `blendMode` |
| `image` | `assetId`; `fit?` `cover` (default), `contain`, `fit` or `tile`; `crop?` (not for tiles); `scale?` 0.01..100 (tiles, px per image pixel); `adjust?` as on [image nodes](#adjusted-images) |
| `noise` | `size?` 0.5..100 (1, px of a grain), `density?` 0..1 (0.5, places that have one), `colors?` 1..3 (black), `seed?` 0..4294967295 (0) |
| `pattern` | `nodeId`, `scale?` 0.01..100 (1), `gap?` 0..10000 px (0), `offset?` `row` or `column` |
| `mesh` | `points`: 3..16 `[x, y, color]`, x and y 0..1, parts of the box |

- `from`, `to` and `center` are parts of the box, -10..10; angles are degrees clockwise. `stops` are
  2..16 `[position, color]`, blended premultiplied as in CSS. Colors take color tokens, `scale` and
  `density` number tokens, `size` and `gap` dimension tokens, all in the node's theme.
- Each takes `opacity?` 0..1. In a scene it is in the alpha of the colors, and only an `image` and a
  `pattern` have the field.
- An `assetId` in a paint counts as a reference like an image node's: a missing one is refused, the
  asset is in the scene's `assets`, in the page's guards and in the scope of an export, and a file that
  cannot be read fails strict exports. Boards show `#ffe4e6` in the shape until it is there.
- **`noise`** is square grains over what is below: a tile that repeats from the box's top left corner, the same
  bytes for the same keys on every platform. Grains below half a device px are drawn as their mean color.
- **`pattern`** repeats the box of another node from the top left corner on, cut at that box and without the
  node's own `opacity`: with 0 it is seen in its patterns alone. `offset` moves every other row (column) by half a
  tile. `nodeId` counts as a reference (`node:<id>`): an authored node of the same root frame, in a component one
  of that component, not the node itself or one around it, and no chain of patterns that needs itself or has more
  than 8 links. That is checked on the result of a batch, so a node cannot be deleted or moved away while a
  pattern needs it. In an instance the ID means the instance's own copy if there is one; a scene has that one's
  ID. A copy of a subtree (`duplicate_subtree`) repeats the copies in it. A style with a pattern serves one root
  frame. A repeated node with `visible:false` takes no space, so there is nothing to repeat: `PATTERN_EMPTY`.
- **`mesh`** melts colors into one another: at a place each counts `1 / (d² + 0.04)²`, where `d` is its distance
  in parts of the box; the sum of the premultiplied colors is divided by that of the weights.
- In a scene, a box has the paints that Canvas2D knows (solids, `linear` by angle, `radial` without a
  turn) in `fill` and the others in `extraFills`; a vector has its own in `vector.fill`.
- `fill` of a box or a vector is also a list of 0..8 paints and colors, bottom first (`[]` is transparent), in
  which each may have a `blendMode`. A fill style, a state and an override may be a list as well and replace
  the whole `fill`; no list is in another. A text has one paint, and a `fill` animation needs one color. A scene
  has the first in `fill` if Canvas2D knows it and it has no mode, and the others in `extraFills` (up to 8);
  a color with a mode is `{type:"solid",color,blendMode}` there. A vector has them in `vector.extraFills`.
- SVG files have no conic gradient and draw it in 64 steps (`SVG_PAINT_APPROXIMATED`). A PNG of a
  `chromium` server leaves out what is in `extraFills`; its file says `CANVAS_NOT_DRAWN node=…`.
- A painted stroke is one for all sides, placed in the node's box also where the stroke lies outside of
  it. An `image` but for tiles and a `mesh` are stretched over all of a stroke instead: over the box as far as the stroke
  goes out of it, on a vector half the `width` of its `stroke`, on a text by its `align`. A gradient without a length, such as a
  vertical one on a box without a height, is its last stop. The scene `stroke` has the `paint` and, for Canvas2D, the mean of it in `color`.

### Dashes

`stroke.dash` is 2, 4, 6 or 8 literal lengths, dashes and gaps in turn, each above 0 and at most 10,000;
`[]` is solid. `dashOffset` (-100,000..100,000, 0) is how far into them the stroke begins. On a box they are
px, clockwise from the end of the top left corner, and `cap` `butt` (default), `round` or `square` ends each
dash within the stroke; that needs one width and one color or paint. On a `vector` they are view box units,
from the start of each subpath, and `cap` is that of the whole stroke. `[0.01, 6]` with round caps is dots.
Glyphs have no dashes. Canvas2D and Chromium exports draw any dash as a solid line, and say so
(`CANVAS_NOT_DRAWN`) where it is more than one pair, or has a cap or an offset. SVG files leave out the
strokes of boxes and draw those of vectors.

### Blend modes and `showBehind`

`blendMode` (Task 65) of any node but a page, of a paint in a list and of a shadow: the names of CSS
`mix-blend-mode`, `normal` to `luminosity`, and `plus-lighter`. Other spellings, and what only Figma has, are
refused with the name that is meant.

- A node is put as one picture on what its **group** painted before it. Groups are the root frame, on which a
  mode has no effect, nodes with a mode of their own, a `mask`, `opacity` below 1 or an effect on the layer, turned and
  repeated ones, and what is seen through a sibling. A frame that only
  clips is none, whatever its fill. `normal` is the same as no mode.
- A paint or a shadow meets everything below it: what is behind the node as well, where the fills below let
  that through.
- An outer shadow is cut under its box, as in CSS. `showBehind: true` leaves that out, so that it shows through
  a translucent fill. Under a `backdrop-blur` or `glass` it has no effect: what those show is painted over it. It is refused with `inset` and on text and vectors, whose shadows are never cut.
- Scenes have `blendMode` and `showBehind` only where they do something, and never a `blendMode` on the root.
  SVG files have the modes of nodes, of fills and of the shadows of vectors. Canvas2D draws everything as `normal`, the bottom fill alone, and
  says `CANVAS_NOT_DRAWN`.

### Effects

`effects` of any node but a page is a list with at most one of each `type` (Task 65):

| `type` | Keys | What it does |
| --- | --- | --- |
| `blur` | `radius` 0..250 or `[start, end]`, `angle?` | Blurs the node with all in it; `radius` is the standard deviation, as in CSS `blur()` |
| `backdrop-blur` | as `blur` | Blurs what is behind a box |
| `glass` | all optional: `radius` 0..250 (3), `refraction` 0..1 (0.8), `depth` 0..200 px (20), `dispersion` 0..1 (0.3), `lightIntensity` 0..1 (0.8), `lightAngle` (-45), `splay` 0..1 (0.2) | Shows what is behind a box through a pane of glass with a round edge |
| `texture` | `size` 0.5..100, `radius` 0..50 | Moves every point of the node by up to `radius` px, as noise with bumps of `size` px says |
| `halftone` | `size` 0.5..100, `colors?` 1..2 | Dots on a grid turned by 45°, `size` px apart, that cover as much as the node is dark there; `colors` are that of the dots and that between them, else their own on nothing |
| `dither` | `size` 0.5..100, `colors?` 2..8 | Squares of `size` px, each of one of `colors` (from dark to light), mixed in Bayer's 8 × 8 order; without them each channel is 0 or full |

- Lengths take dimension tokens, colors color tokens and solid fill styles. A state's and an override's list
  replaces the resting one.
- Those on the node are applied in the order of the list, like a CSS `filter`; `backdrop-blur` and `glass` are not of
  them, and a box has one of these two at most.
- A blur with `[start, end]` grows evenly from one to the other along a line at `angle` (-360..360, 180: down) across the box
  of the node, which is that of a `linear` gradient; beyond the box it stays. Both ends alike are one radius, also in a scene, whose
  growing blurs always have an `angle`. Where a backdrop has a radius of 0 it is what is behind it, at any zoom.
- `glass`: the edge reaches `depth` px into the box, at most to its middle. At a part t of the way in, a point shows what is
  `depth` × `refraction` × (1 - t)³ px further inside, blurred by `radius`; `dispersion` of 1 bends red a fifth less and blue a
  fifth more. Light comes from `lightAngle` (0: the top, clockwise) and makes the outline white where that faces it, 0.6 times as much
  on the opposite side, and a little darker elsewhere; `splay` lets it fall all around and shine into the box. Fills are over the glass.
  With `radius`, `lightIntensity` and `refraction` or `depth` at 0 it is what is behind it. A scene has every key of it. The names
  are Figma's, whose frost is twice `radius` and whose formulas are not published.
  `halftone` and `dither` keep the shape of the node, its alpha, and only change its colors.
- `texture` is `feTurbulence` (`fractalNoise`, `baseFrequency` 0.5 / `size`, 3 octaves, seed 0) and
  `feDisplacementMap` (`scale` 2 × `radius`, channels R and G) from the node's top left corner on.
- All but even blurs are drawn at 2 pixels per px, so they get softer beyond 200 %, and coarser where a node is larger than 1
  Mpx at that size. Where the effects, noises, meshes and patterns of a frame would have more than 32 Mpx, the largest get coarser.
- SVG files have an even `blur` and `texture`, and say `SVG_EFFECT_NOT_EXPORTED` for the others. Canvas2D draws none
  (`CANVAS_NOT_DRAWN`).

### Masks

`mask` and `isMask` (Task 65) on any node but a page, also as overrides; interaction states take neither.

- **`mask`**: one paint, a color, gradient or image. The node with everything in it, its shadows and its layer effects,
  is seen through the alpha of that paint, placed in its box and cut at the corners of that, as CSS `mask-image` does.
  Outside of the box nothing is seen. `"none"` takes away the mask of a component. `opacity` and `blendMode` come after it.
- **`isMask`**: `true` or `"alpha"`, or `"luminance"`; `false` is as good as none. The node is not drawn. Its later
  siblings, up to the next mask or the last, are one group seen through its alpha, or through its luminance times its
  alpha: 0.2126 R + 0.7152 G + 0.0722 B of the stored values, as in CSS and SVG. It may be anything: a text, an icon, a
  frame with children, blurred, faded, or with a `mask` of its own. Its `blendMode` has nothing to work on.
- A mask that is hidden is none, for its siblings and for those of the mask before it, and one with `opacity` 0 hides
  all of them. One without its image masks as the box of its placeholder. One with nothing after it shows nothing.
- It is laid out like any node. In a row or column that is a place beside what it masks, which `get_design_context`
  says (`MASK_IN_LAYOUT`): masks are for `free` layouts.
- Hit tests keep to boxes: the mask is found where no later sibling is, and what is masked also beside the mask.
- Scenes have `mask` as a paint and `isMask` as `"alpha"` or `"luminance"`, only where they do something and never `isMask` on the
  root. SVG files have both as `<mask>`. Canvas2D draws the mask like any node and all of its siblings, and says
  `CANVAS_NOT_DRAWN`.

### Turns and copies

`rotate`, `flip` and `repeat` (Task 65) on any node but a page and what stands on one, also on instances and as overrides;
interaction states take none of them. All three are paint alone: layout, `bounds`, `hug`, `fill` and what is beside the
node are those of the upright node, once.

- **`rotate`**: -360..360 degrees clockwise about the middle of the box, or a number token. **`flip`**: `"x"` (left and right
  change places), `"y"`, `"xy"`; `"none"` takes away that of a component. A node is mirrored first and then turned, as by
  CSS `scale` and `rotate`, with everything in it: children, clip, shadows, mask and effects. A keyframe's `rotate` adds to it.
- **`repeat`** of a frame or group: `{type:"linear", count, offset:[x,y]}` paints it `count` times (2..100, itself
  included), each `offset` px (-10000..10000, or dimension tokens) further than the one before; `{type:"radial", count,
  center?, angle?}` turns each by `angle` degrees more (number token; 360 / `count` without it) about `center`, in parts of the box
  (`[0.5,0.5]`). It is one value: an override and a merge write replace it, `"none"` takes it away. All copies are one
  picture for the `rotate`, `mask`, `effects`, `opacity` and `blendMode` of the node. They are no nodes: they have no IDs,
  take no space and are not hit.
- **Limits.** The repeats of a root frame, components and overrides included, paint at most 2,000 nodes more than it has: each node in
  a repeated one counts, times the repeats around it. A commit that would paint more is refused at `repeat`, and so is one
  with an effect on what is behind a box (`backdrop-blur`) in a repeated node: there is something else behind every copy.
- **Groups.** What blends in a turned or repeated node ends there, as in CSS. A `backdrop-blur` in or on a turned
  node still shows what is behind that, wherever its root frame has it.
- A pattern repeats the upright node, and an export of a node has it upright and once: whoever places it turns it.
- Scenes have the three only where they do something, and never on the root. `bounds` in a scene, also of what is in a
  turned node, are those of layout; the engine's `NodeBounds` has the corners as they are seen (`quad`) beside them. SVG files have them as `transform` and
  `<use>`. Canvas2D draws every node upright and once, hits it there and says `CANVAS_NOT_DRAWN`.

### Adjusted images

`adjust` (Task 65) on image nodes and in `image` paints: any of `exposure`, `contrast`, `saturation`, `temperature`, `tint`,
`highlights` and `shadows`, each a number -1..1 or a number token. Merge writes and overrides change single sliders of a
node; in a paint, which is one value, the whole object. 0 leaves the pixels as they are, to the bit, and a scene has only
the sliders that are moved. An image that a frame shows with several sets of sliders has all of its pixels for the first, and there are
64 Mpx for the others together: past that the largest are drawn coarser. Figma has the same seven and documents them in words alone, so the look is close, not equal.
SVG files and the preview have the original image behind a filter with the painters' numbers. Canvas2D draws it as it is
(`CANVAS_NOT_DRAWN`).

### Outlines and shadows of text

On a text, `stroke` and `shadow` are those of its glyphs (Task 65); states, overrides and `[]` work as on
boxes.

- `stroke`: one `{color, width?, align?}`, `color` a solid or a paint, `width` one number (1), `align`
  `outside` (default, under the glyphs), `center` or `inside` (over them). No `dash`, no list of several,
  no color or width per side. It takes no layout space and runs around what the glyphs of a line cover
  together, corners mitered to 4 times its width. An underline has none.
- `shadow`: 0..4 layers of `{x?, y?, blur?, color, blendMode?}`, no `spread`, `inset` or `showBehind`. They follow the glyphs, the
  outline and the underline, whatever the alpha of the fill. Under a fill that is seen through they show,
  an outside outline does not.
- A scene has them as `textStroke {paint, width, align}` and `textShadow`, never as `stroke` and `shadow`,
  which are those of a box for every renderer. SVG files leave out the shadows (`SVG_SHADOW_NOT_EXPORTED`).
  Canvas2D draws neither, nor a text whose fill is a paint, and says `CANVAS_NOT_DRAWN`.

### Text along a path

`textPath` of a text node (Task 65) is `{path, viewBox?, start?}`; not in styles, states, breakpoints or overrides.

- `path`: SVG path data with a length, at most 2,048 bytes, in px from the top left of the node's box, or placed in it
  as a vector's when there is a `viewBox`, of which it may be a million times the size. A merge write changes single
  keys.
- The text is one line on it, as SVG `<textPath>` has it: each letter, with its marks, is turned about the middle of its
  baseline, to which the `letterSpacing` after it belongs, and not drawn when that is before the path or beyond it. The end of a subpath leads on to the next one.
- `start` (0..1, 0) is the share of the path that stays free before the text; `textAlign` places it on the rest. One
  that is longer says so: `TEXT_PATH_TOO_SHORT node=…`. It loses its end where there is a `start`, else what its alignment
  leaves out.
- It needs a `width` and a `height` that are not `hug`, also in `responsive`: neither the text nor the path takes space, and layout, bounds and
  hit tests are those of the box. In one without an area a path with a `viewBox` has no place, and the text no `lines`. Line breaks, `maxLines`, `textOverflow` and `textDecoration` are refused, `textWrap` does nothing.
  Paints, outline, shadows, features, axes, spacing and case are as on a straight line; paints lie over the box.
- Scene: `textPath {path, viewBox?, offset, bounds}`, `offset` px along the path to where the line begins, `bounds` around the
  path in px of the box. The one entry of `lines` has the place it would have without a path, which is where Canvas2D
  draws it (`CANVAS_NOT_DRAWN`); measured reads (`inspect_layout`) add `offset` and `bounds` to it.

### Setting and underlines of text

On text nodes and in text styles, and as overrides (Task 65); not in states, breakpoints or animations.

- `fontFeatures`: up to 16 OpenType features, `{tag: 0..255}` (a shaper keeps eight bits of a value). One wins
  over the ligatures that `letterSpacing` switches off; a ligature that it makes is spaced as one letter. What the font does not have changes nothing, and the
  scene says so: `FONT_FEATURE_MISSING node=… font=…`, once for each font and feature, with the number of texts and
  the first of them, behind all that is wrong.
- `fontVariations`: up to 8 axes of the font within their range, without `wght`, `ital` (`fontWeight`,
  `fontStyle`) and `opsz` (follows the size). A commit refuses an axis that the font lacks
  (`FONT_AXIS_MISSING`) and a value beyond its ends (`VALIDATION_FAILED`), naming those it has. Imports record
  them as `axes` of the font; fonts imported before that get them when the project is read.
- Both change widths, so the request to a measurer has them and its answer says `typed: true`. One that does not
  (Chromium) leaves the text as it is without them: `TEXT_FEATURES_UNAVAILABLE node=…`, once for all texts, and the scene has no features
  or axes for it, so an SVG file and the preview set the glyphs that were measured. Each exported file says it, too. Without them requests,
  their keys and scenes are as before.
- `textDecoration`: `none`, `underline`, `line-through`, or `{line, style?, thickness?, offset?, color?,
  skipInk?}`. `style` is `solid`, `double`, `dotted`, `dashed` or `wavy`; `thickness` 0..1000 px or a dimension
  token; `offset` -1000..1000 px or a number token, from the baseline to the top of an underline; `color` a solid
  hex, color token or solid fill style. A strike-through takes neither `offset` nor `skipInk: true`. As an override
  and in a merge patch (`merge: true`, OCD `@set`), one with a `line`, or a line alone, replaces the look that is there,
  and one without changes that look key by key. One from a text style can only be replaced.
- Scene: `decoration {line, offset, thickness, style?, color?}`, without `style` when solid and without `color` when
  it is painted like the text. With `skipInk` each line has `gaps`, `[from, to]` px from its origin in order,
  which the measurer finds, and its answer says `gaps: true`; one that does not (Chromium, the Canvas2D scene module)
  leaves the line whole: `TEXT_FEATURES_UNAVAILABLE`, for `skipInk` alone. A line with a color of its own is behind the glyphs when it is under them, and over
  them when it goes through, as in CSS.
- Styles look as in Chromium (`crates/paint-vello/src/decoration.rs` has the numbers), but a thickness is not
  rounded to whole px, and the ends of a wave are cut across it, not upright. A line longer than 4,096 times twice
  its thickness is solid, and so is one of a text that would have more than 1,048,576 dots or dashes in all, of which each
  line has an equal share; a wave counts as eight, a dot or dash thinner than half a px as sixteen. Pictures, SVG
  files and the preview agree in that. Canvas2D draws a solid line in the
  color of the text and says `CANVAS_NOT_DRAWN`.

### Hover animation sources

An authored `props.animations` entry may carry a literal `triggerNodeId` on
`on:"hover"`. It identifies an authored group or frame ancestor in the
same root frame. The keyframe and timing belong to the animated node.
Without a source ID the animated node supplies its own hover region.
`get_design_context.animated` includes an explicit source ID alongside
`ref` and `on`. See [Declared animations](SERVER-OPERATIONS.md#declared-animations-propsanimations)
for summary budgets and complete discovery.

### Multi-viewport context (additive)

Only `get_design_context` adds optional `viewports: [{width,height}, ...]`.
Accept 1–4 entries, positive dimensions ≤100,000 and summed area ≤16M logical
pixels. It is mutually exclusive with legacy `viewport`. Single `viewport` and
no-viewport calls preserve the authored-only response and viewport echo.

Multi-viewport context reuses immutable render jobs at scale 1/default state and
the requested concrete theme. Without `waitMs` the read does not wait for them; `waitMs`
(0–10,000, only with `viewports`) waits for all of them under one deadline. The additive
fields are:

```json
{
  "computed": {
    "status": "ready",
    "coordinateSpace": "frame-local",
    "comparisonScope": "all-descendants-excluding-root",
    "comparedNodes": 1,
    "viewports": [
      {"viewport":{"width":320,"height":200},"status":"ready","jobId":"job_example1","sceneKey":"scene1"},
      {"viewport":{"width":160,"height":200},"status":"ready","jobId":"job_example2","sceneKey":"scene2"}
    ]
  },
  "reflow": true,
  "nodes": [
    {"id":"child","computedBounds":[{"x":0,"y":0,"width":320,"height":28},{"x":0,"y":0,"width":160,"height":56}]}
  ],
  "truncated": false,
  "nextCursor": null
}
```

This example omits unchanged context and authored/resolved node fields.
`computedBounds` has one slot per requested viewport. Pending/failed slots are
null. Each viewport item may include a structured `error`; a queue rejection has
null job/scene IDs. Overall status is failed if any viewport fails, otherwise
pending if any is pending, otherwise ready. Strict PNG errors count as failed,
even if a non-strict scene exists. Missing/incomplete bounds cannot produce a
successful comparison. `reflow` remains null until ≥2 viewports succeed.

Reflow compares exact x/y/width/height across the entire descendant scope at one
revision, excluding the root resized by the viewport. Depth, properties, limit
and byte-budget filters never reduce this comparison. False returns the existing
`NO_REFLOW_INFORMATION` diagnostic; scopes with stacks use reason
`UNCHANGED_BOUNDS` and describe observed equality, not all-free authoring.
`authoredSize` always preserves authored dimensions. True suppresses that code
for the successful measured comparison. No breakpoint semantics are inferred.

While pending, poll the jobs or pass `waitMs`, and repeat the same read from page one
until ready before consuming continuations. Complete node bounds are indivisible
pagination items; the normal 64 KiB/200-entry/depth-8 limits, explicit truncated/nextCursor and
`CONTEXT_ITEM_TOO_LARGE` errors apply, including to fixed metadata, except that
measured overflow advisories (`TEXT_CONTENT_OUTSIDE_BOX` and `TEXT_CLIPPED_BY_ANCESTOR` items and their per-job
`TEXT_OVERFLOW_SUMMARY`) never cause it on their own: they get at most a quarter
of the byte budget and are compacted in fixed steps (drop per-job provenance, drop
item evidence, drop items round-robin with info before warnings, one read-wide
summary), identically on every page of a read, with `compaction {step, droppedNodes, retrieve}` and updated
`reportedNodes`/`omittedNodes` on the summary. Items reference the job by
`sourceSceneKey`; the full provenance travels once per job on its summary. Viewport count
and total pixel violations return `INVALID_REQUEST`, with no partial page.
Cursors bind ordered viewports and theme/query/revision. If jobs are evicted and
a continuation becomes pending, restart the ready read from page one.

Context retains cached job errors for readback; use explicit `render_frame`
retry with the same revision/viewport/theme to replace a failure, then repeat
context. Queue rejection can be retried directly. Existing scene cache,
render pixel/node limits, queue and active-job/worker deadlines apply. Cold
requests currently pay for PNG generation as well as layout/measurement.

Commit/idempotency retention is currently lifetime, with no pruning or GC. Commits also keep
per-commit before-images (database schema 6, Task 39) for the project lifetime; past
revisions are readable only within the rewind window (1,000 commits, 64 MiB).
SSE detects malformed/foreign/ahead cursors, replay gaps and broadcast overflow
and requests an authoritative snapshot reset. Backup/import/restore are Rust
storage APIs documented in `BACKUP.md`; no corresponding MCP tool is advertised.
