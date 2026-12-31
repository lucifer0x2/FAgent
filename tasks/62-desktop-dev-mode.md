# Task 62 — Desktop Dev Mode: measure, inspect, connect agents, compare

**Status:** Phase 1 is built on `feat/desktop-measure`, with a Dev Mode switch that the user asked for, phase 3 on `feat/desktop-agents` and step 4a on `feat/commit-time` (2026-12-31, results below each). Phase 2 is ready and waits until the user has tried phase 1. The questions of phase 4 are answered ("Decided by the user" there); 4b to 4d follow.
**Depends on:** the native app ([Task 47](47-native-desktop-app.md), PR #27) with its work of 2026-12-28: drawing on the screen's clock, the link to a component, and Copy link without a server.
**Order:** 1 → 2 → 3; one commit series per phase, each usable alone. Phase 3 shares no file with 1 and 2 except `ui.rs`, so it can run beside them. Step 4a is independent of everything and is best done first (see why there).
**Owned scope:** `crates/desktop`; phase 3b also `crates/server` (one optional tool); phase 4 also `crates/storage/src/{past.rs,postgres/*}` and read-only routes in `crates/server`. Not owned: `web/`, existing MCP tools and their texts, `vendor/`, renderers.
**Workspace:** one branch from `main` per part: `feat/desktop-measure` (phase 1), `feat/desktop-agents` (phase 3), `feat/commit-time` (step 4a).
**Authority:** code, tests and docs on the branch; temporary data roots, config folders and databases only. Never run an install or a removal against the real Claude Code or Codex config in a test. New dependencies only as named below. Commit and push when the user asks.

## Goal

Someone who builds from a design reads sizes, distances, spacing and code off the board without an
agent, connects an agent in one click, and sees what changed since an earlier version. Nothing here
edits a design.

## Decided by the user (2026-12-28)

- A selected node shows its size and dashed lines to the top and left edges of its frame, with the
  distances. (Reference: a selected text with a blue outline, a dashed line up and one to the left,
  and a blue badge `139 × 19` under it.)
- A hovered node gets the outline of a selected one in a lighter color, and no size.
- With a node selected, hovering another one shows the distances between the two.
- Comparing versions needs this plan before any code.

## Phase 1 — Measure on the board (M)

Today a click selects the topmost node, a double click also fits its frame, Escape clears. Bounds of
every node are known (`Tab::shape`, `Model::hit_test`), so nothing new is computed or loaded.

**Selected node**
- The outline stays as it is. The resize handles of the reference are not copied: the app is read-only.
- Two dashed lines in `theme::ACCENT`: from the middle of the node's top edge up to the frame's top
  edge, and from the middle of its left edge to the frame's left edge. "Frame" is the root frame, so
  the numbers equal X and Y in the inspector.
- Each line carries its distance in a small label at the middle of its visible part; a line shorter
  than its label has it beside it. No line for a distance under 0.5 px. A node that sticks out past
  the edge shows a negative number.
- A badge `W × H` (white on accent) is centered under the node. Where it would leave the board's free
  area (`free` in `ui/canvas.rs`) it goes above, then inside.
- A selected root frame has only the badge.
- Numbers are scene px, formatted as the inspector does (at most two decimals). Lines, dashes and
  labels keep their size on screen at every zoom and sit on whole pixels.

**Hovered node**
- An outline as wide as the selected one, in a new `theme::HOVER` (the accent, clearly lighter). None
  on the selected node itself, with the hand tool, over a card, while a menu is open, or while the
  board moves (`Tab::is_moving`, dragging).

**Distances: node A selected, pointer on node B**
- No key is held. The two dashed lines hide meanwhile; the badge stays.
- One contains the other: the distances between the four pairs of edges.
- Apart: the horizontal gap between the nearest vertical edges and the vertical gap between the
  nearest horizontal ones. If the boxes do not face each other, a thin dashed extension of B's edge
  shows where the line ends.
- Partly overlapping: the distances between equal edges. Zero is never drawn.
- B in another root frame: only its outline. Where frames stand on the board is the viewer's choice,
  so a distance between them means nothing.
- Lines and labels use a new `theme::MEASURE`, a red that is not `DANGER`, so that they cannot be
  taken for the lines to the frame.

**Padding and gap: pointer on the selected node, which lays out its children**
- The padding bands and the gaps between children are tinted, each with its number.
- Use the rule the layout used, not the authored props: `layout.breakpoints`, `responsive`, tokens and
  instance overrides change it (`Layout::at_width` with the root frame's width; it is private to `fagent-layout` today). A stroke inside the
  box adds to the inset; the band shows the padding alone. Gaps are the real spaces between
  neighbors, so `space-between` and wrapped rows are right.

**Keys and menu**
- Enter selects the first child, Shift + Enter the parent, only while no control has the focus. The
  Tab key keeps walking the controls (screen readers and keyboard users need it).
- A right click selects the node under the pointer and opens a menu: the layers under the pointer from
  top to bottom (at most 8), then Copy link, Copy ID, Export PNG, Export SVG. It reuses the actions
  of the inspector.

**Files:** new `src/ui/canvas/measure.rs` (pure geometry: boxes in, lines and labels out) and
`src/ui/canvas/overlay.rs` (paints them); `src/ui/canvas.rs` only calls them; `src/tab.rs` gets
`hit_at(x, y)` and `layers_at(x, y)`.

**AC**
1. Unit tests of `measure.rs`: inside, apart on one axis, apart on both, touching, partly overlapping, sticking out of the frame, a virtual child of an instance.
2. The two numbers equal X and Y of the inspector for the same node, at 10 %, 100 % and 800 % zoom.
3. Padding of a node with a breakpoint, a token and an instance override matches the scene's child bounds.
4. Hover and measuring load nothing, change no revision and draw nothing on the GPU board texture. With a pointer that rests, the app draws no frame (CPU 0 as today).
5. `pan_bench -- --window` and `delay_check` are no worse than before the phase. Hit testing on a 7k-node page is measured and stays under 0.5 ms.
6. A screenshot of each case from `shell_snapshot`, looked at by the implementer and shown to the user.

**Result (2026-12-30).** Built as described above; how it behaves is in `docs/DESKTOP.md`. AC 1 to 4 and
6 hold with tests and pictures (`shell_snapshot … hover between-inside spacing-wrap board-menu dev-mode`, 20 in all). Of
AC 5 the hit test on 7,000 nodes is an ignored test, like the lookup of the largest stack; their numbers,
`pan_bench` and `delay_check` need a quiet machine. What the text above did not say, or says otherwise:

- The hovered node also waits until the board has stood still for 0.1 s: a scroll is neither a drag nor
  `is_moving`, and between two steps of a trackpad the outline would flicker.
- The badge moves aside when a line between two nodes starts where it was, under the selected node.
- Boxes that face each other have their line in the middle of what both have in common, so that it needs
  no extension.
- The dashed lines to the frame stay while padding and gaps are shown: they are outside of the node.
- A turned row or column has its padding and gaps turned with it, with the numbers of its layout.
- The rule comes from the engine: `Model::stack` resolves the node as its frame was, and
  `fagent_layout::Props::stack` picks the rule. `responsive` cannot change a padding or a gap; that it
  hides or moves children shows in the computed boxes.
- `hit_at` and `layers_at` are in `src/tab/pick.rs`. A click on a node that exists no more in a frame
  that is behind now takes the next one under it, not the root frame at once.
- The menu also opens on the name of a frame, with that frame alone in it, and on macOS with Ctrl + click.
- A switch "Dev Mode" (`</>` after the hand tool, Shift + D) turns the numbers, lines and tints off, for the
  whole window and over a restart; the outlines, the menu and the keys stay. Asked for by the user on
  2026-12-30. The switch is in `session.json`, not in the settings.

## Phase 2 — Inspector for developers (M)

- **Box model:** a small drawing for a node that lays out children: size inside, padding, stroke. A
  click on a number copies it.
- **CSS:** a Properties / CSS switch. CSS shows size, layout as flexbox, padding, gap, fill, stroke,
  radius, shadow, opacity and text. A token is written `var(--name, value)`. One button copies all, a
  click copies one line. px by default, rem with a root size of 16 that can be changed; the choice is
  kept in the settings. Only properties FAgent has; what CSS cannot say is a comment, never a guess.
- **Token details:** a click on a token's name shows its value in every theme and the alias chain. The
  value still copies with a click on the value.
- **Copy PNG:** Cmd/Ctrl + Shift + C and a menu entry put the node's PNG, from the existing export, on
  the clipboard.

**Files:** new `src/ui/inspector/{box_model,css,token}.rs`; the CSS writer is a pure function over
`Document`. `arboard` is in `Cargo.lock` already; its `image-data` feature is the only addition.

**AC**
1. CSS of a fixture with every supported property is pinned by a test, in px and rem, with two themes.
2. The CSS of that fixture, put in a browser page at the frame's width, gives the node's size within 1 px (a manual check with numbers in the report).
3. Copy PNG pastes into another app at the exported size; a failed export says why.
4. Every new control has a name for screen readers and is reached with the keyboard.

## Phase 3 — Connect agents (M)

### 3a. Install from Settings

A card "Agents" under the MCP card, one row each for Claude Code and Codex: state, address, and
Install, Update or Remove.

| State | Meaning |
| --- | --- |
| Not installed | no `fagent` entry |
| Installed | `fagent` exists with this app's address (`localhost` = `127.0.0.1`, trailing `/` ignored) |
| Another address | `fagent` exists with another one, shown; offers Update |
| Turned off | Codex `enabled = false` |
| No command found | offers the command or the config text to copy |
| Config not readable | says which file |

- **Write with the agents' own commands, read the files for the state.** `~/.claude.json` also holds
  account data and is locked by the CLI while it writes. The CLIs' own status commands contact servers.
- Checked with Claude Code 2.1.358 and Codex 0.179.0 against temporary config folders:

| | Claude Code | Codex |
| --- | --- | --- |
| Add | `claude mcp add --transport http --scope user fagent <url>` | `codex mcp add fagent --url <url>` |
| Name exists | exit 1, "already exists": remove, then add; put the old entry back if that fails | exit 0, replaced |
| Remove | `claude mcp remove --scope user fagent` | `codex mcp remove fagent` |
| Name missing | exit 1 | exit 0 |
| State | `mcpServers.fagent` `{type, url}` in `.claude.json` | `[mcp_servers.fagent]` `url` in `config.toml`; comments and other entries stay |

- Codex drops extra keys of a replaced entry (`enabled_tools`, timeouts): if there are any, ask first.
  Its `add` also looks for a login at the address, so allow it 10 s.
- **Address:** External mode installs the external server's `/mcp`; Local mode this app's. With MCP
  off the button reads "Turn on MCP and install". Changing the port offers Update.
- **Finding the commands:** an app opened from Finder has a short `PATH`. Order: the path the user
  chose, the login shell's `command -v` (3 s limit), `~/.local/bin`, `/opt/homebrew/bin`,
  `/usr/local/bin`, npm's global folder. Pass the login shell's `PATH` to the child.
- **Config folder:** the default is `~`, else `CLAUDE_CONFIG_DIR` / `CODEX_HOME` of the login shell.
  "Other folder…" adds one more, kept in the settings: some people run Claude Code with another config
  folder, and an install in the default one never reaches those sessions. The row shows the folder.
- Arguments are passed as a list, never through a shell. The CLI's own message is shown when it fails.
  File contents are never logged.
- After a change: "Restart the agent's session to see FAgent". While the app is closed agents cannot
  connect; the card says so.

### 3b. What is selected

A tool `get_selection` with no input returns `{projectId, projectName, pageId, frameId, nodeId, name,
revision}` of the tab in front, or `nodeId: null`. An agent can then act on "build what I selected".
The app hands the server a provider when it builds its `AppState`; `fagent-server` has none, so its
tool list keeps every byte (Task 60).

**Files:** new `src/agents.rs`, `src/agents/{claude,codex,find,run}.rs`, `src/ui/settings_page/agents.rs`;
`toml` (in `Cargo.lock`) to read Codex's file; `crates/server`: the optional tool and its test.

**AC**
1. With fake `claude` and `codex` programs and temporary folders: install, update, remove, name exists, extra keys, no command, unreadable file, a program that hangs.
2. An ignored test runs the real CLIs against temporary folders and compares the files with the table above.
3. A real session of each agent, started after the install with a temporary config folder, lists FAgent's tools.
4. Without the provider `tools/list` is byte-identical; with it, `get_selection` follows a change of selection and of tab.
5. No test reads or writes the real config folders.

**Not now:** Claude Desktop (its connectors need an address on the internet; a local bridge would), a
stdio bridge `fagent mcp`, project-scoped installs.

**Result (2026-12-30, `feat/desktop-agents`): 3a and 3b are built.** Behavior: `docs/DESKTOP.md`
("Agents") and `docs/SERVER.md` (`get_selection`).

| AC | |
| --- | --- |
| 1 | Pass: `src/agents/tests.rs`, `src/agents/terminal_tests.rs` (a real zsh in a real terminal), `src/core/agents_tests.rs`, `src/ui/settings_page/agents_tests.rs`, `tests/agents.rs`, with stand-ins for shell, `claude`, `codex` and `npm`. |
| 2 | Pass with Claude Code 2.1.355 and Codex 0.179.0: `tests/real_agents.rs` (ignored). On macOS a sandbox keeps both programs from the user's folders and keychains. |
| 3 | Not checked: it needs a logged-in session of each. Shown instead: a plain MCP client works at the installed address, `claude mcp list` says "Connected", and `codex mcp list` has the entry. |
| 4 | Pass: `tools/list` of `fagent-server` is byte-identical to the one before the phase; `tests/selection_tool.rs`, and `crates/desktop/tests/selection.rs` for the changes of selection and tab. |
| 5 | Pass: without a `Machine` nothing is looked for, tests make their own, and no program inherits a config folder. |

What differs from the plan above:
- The login shell is asked as an interactive one first, then as a plain one: `zsh -l -c` does not read
  `.zshrc`, where most people export `CLAUDE_CONFIG_DIR` and extend `PATH`. Where only the plain one
  answers, the card says that the folder may be another one.
- Claude Code loses the other keys of a replaced entry too, so it asks as Codex does.
- An old entry goes back with `claude mcp add-json … -`, which reads standard input: its headers would be
  visible to other programs on a command line. Keys that Claude Code does not know are dropped by it, and the row names them.
- "Other folder…" can be used more than once. "Check again" and, without a command, "Choose program…" were added.
- A public viewer in External mode has no `/mcp`: nothing can be installed there, nor before the app is
  connected to the server and knows.
- A copied command for `~/.claude.json` begins with `env -u CLAUDE_CONFIG_DIR`: the terminal may have it set.
- More files: `src/agents/{work,state}.rs`, `src/core/agents.rs`, `src/ui/settings_page/agents/offer.rs`,
  `src/selected.rs`, and `crates/server/src/selection.rs`.

## Phase 4 — Compare versions (L)

### What the database has

- Every commit stores the previous row of each node, token, style, asset, font and note it wrote
  ([Task 39](39-render-past-revision.md), on `main` since 2026-12-01). Any revision within the last 1,000 commits and 64 MiB can be
  rebuilt exactly (`Storage::revision_snapshot`): about 45 ms for 200k nodes on SQLite, not measured on
  PostgreSQL.
- The window ends at a commit without these rows: older than that change, larger than 16 MiB, or
  restored from a bundle.
- **PostgreSQL did not store when a commit was made before 4a; SQLite does (`created_at`).** Nobody can tell
  afterwards. Commits do not say who made them either.
- Agents commit in small steps, often dozens in a few minutes. A plain list of revisions helps nobody.
- Past revisions are readable through MCP only. HTTP and `LocalViewer` serve the latest one.
- Old rows include deleted content and notes.

### Decided by the user (2026-12-30)

1. **PostgreSQL saves the time of commits from now on (4a)**, before the rest. Commits made until then stay without a time.
2. **The public viewer shows history too.** The user chose this over the advice to leave it out, knowing that old
   rows hold deleted content. What the public viewer never serves of the latest revision, it does not serve of an
   old one either.
3. **First version: a frame against its own past.** An instance against its component (4e), two arbitrary nodes and
   restoring an old version stay out.

### 4a. Commit time (S)

PostgreSQL: `ADD COLUMN IF NOT EXISTS created_at TIMESTAMPTZ`, then `SET DEFAULT now()` as a second
statement. One statement would stamp every old commit with the time of the upgrade. A server from
before the change names its columns when it inserts, so it keeps working and gets the default.
`Commit` keeps its shape; the time is read by the new query in 4b, so `get_changes`, events and
bundles keep their bytes. The first start of a new app or server on a
database adds the column.

AC: a database made by the previous binary gains the column with NULL for old commits and a time for
new ones; two servers of both versions can share it; bundle round trips are unchanged.

**Result (2026-12-30).** Built as above, with two differences. The default is `clock_timestamp()`, not
`now()`: `now()` is when the transaction began, so one that waited for the project row could carry an earlier
time than the revision before it. And a start alters a table only when a column is missing: `ALTER TABLE …
IF NOT EXISTS` waits for every open transaction even with nothing to do, and did so at each start. Checked with
the server of the version before and the new one on one database, both writing and both restarted. Bundles
hold SQLite databases only, so they do not have the column. For 4b: list by revision, not by time, since the
clock of a server can be set back, and times are NULL up to the first commit after the upgrade.

### 4b. History of one frame (M)

- Storage: `frame_history(project, frame, before, limit)` walks the before-images from the newest
  commit down and returns per commit `{revision, at?, added, changed, removed, shared}`. A node counts
  when it was in the frame's subtree before or after the commit. `shared` means a component the frame
  uses, or a token or style, was changed: the frame may look different without a change of its own.
- It reads at most the window of Task 39, stops after `limit` hits, keeps no cache (see
  `docs/REJECTED-APPROACHES.md`), and names the oldest usable revision.
- `Source` gets `history` and `snapshot_at(revision)`. In-process they call `LocalViewer`; External
  uses `GET /api/v1/projects/{project}/frames/{frame}/history` and
  `/api/v1/projects/{project}/revisions/{revision}/snapshot`, on the local router and in
  `viewer_routes`, behind the public viewer's password when it has one. An older server without them:
  "This server has no history".
- The app joins commits less than 10 minutes apart into one entry ("Today 14:05 – 14:32 · 23 changes").
  Commits without a time stand alone as "Revision 120".

AC: every write type of Task 39's tests shows in the right frame's history, among them a move from one
frame to another (in both), a deleted frame and a nested component; SQLite and PostgreSQL agree; the
public listener answers as the local one, without what it leaves out of the latest revision, and
`public_allowlist` pins both routes; time and bytes read are measured at 10,
100 and 1,000 commits on both databases.

### 4c. What changed, in words (M)

A pure function over two `Document`s and a frame: nodes added, removed, moved to another parent or
place, and edited with old and new value, in the words of `inspector/changes.rs`; then changed tokens,
styles and components the frame uses. Nodes are matched by ID, so one that was deleted and made again
is a removal and an addition. A node that only moved because its neighbor grew is not a change; it is
marked "shifted" on the board.

AC: tests for each kind; no change gives an empty list; a 7k-node project compares within 50 ms off
the UI thread.

### 4d. The view (L)

- "Compare" in the inspector of a frame opens the history. An entry opens the comparison in the same
  tab: old left, new right, same scale, one camera for both; a switch to Overlay with an opacity
  slider. Outlines: added, edited, removed. The inspector's place holds the list from 4c; a click on an
  entry selects the node on both sides and goes to it. Escape closes and brings the board back as it was.
- The old side is a second engine `Model` with only that frame computed, dropped on close. The new side
  follows live updates; the old one stays.
- An asset or font of the old version that is gone is named, not hidden.

AC: the old side differs from `render_frame` at that revision no more than the board does from it at the
latest one; memory during and after a comparison is measured at 7k and 50k nodes and returns to its
level before; panning both sides stays within one screen beat on the board of `pan_bench`.

### 4e. Instance against component (S, not in the first version)

The same view with the component left and the instance right. It needs no history, so it also works
where history does not. The list is what the inspector already shows as "Changed from the component".

## Verify

```
cargo test -p fagent-desktop
cargo clippy -p fagent-desktop --all-targets -- -D warnings
cargo fmt --all --check
cargo run --release -p fagent-desktop --example delay_check
cargo run --release -p fagent-desktop --example pan_bench -- --window
cargo run --release -p fagent-desktop --example shell_snapshot
# phase 3b
cargo test -p fagent-server --test tool_schemas --test tools_budget --test discovery_workflow
# phase 4
cargo test -p fagent-storage --test past_revisions --test migration --test bundle_roundtrip --test bundle_database -- --test-threads=2
cargo test -p fagent-server --test public_allowlist --test public_viewer --test changes
scripts/task19-check.sh cargo test -p fagent-storage --test postgres_past_revisions --test postgres_contract -- --ignored --test-threads=1
scripts/check-public-content.sh
```

Each phase updates `docs/DESKTOP.md`; phase 4 also `docs/SERVER.md`, `docs/CONTRACT.md` and
`docs/POSTGRES-BACKEND.md`. The user tries each phase with their own mouse and trackpad before the next.

## Out of scope

Annotations, "Ready for dev" and other states someone has to enter, Code Connect, editing, restoring an
old version, a component playground, SwiftUI or Android code, distances between frames, a hover from the
Layers list, the web viewer.

## Sources

Figma's behavior, read on 2026-12-28 through a tool that summarizes pages:
[Dev Mode](https://help.figma.com/hc/en-us/articles/15023124644247),
[inspecting](https://help.figma.com/hc/en-us/articles/22012921621015),
[measuring](https://help.figma.com/hc/en-us/articles/360039956974),
[code snippets](https://help.figma.com/hc/en-us/articles/15023202277399),
[comparing](https://help.figma.com/hc/en-us/articles/15023193382935),
[MCP tools](https://developers.figma.com/docs/figma-mcp-server/tools-and-prompts/).
Agents: [Claude Code MCP](https://code.claude.com/docs/en/mcp), [Codex MCP](https://developers.openai.com/codex/mcp).
