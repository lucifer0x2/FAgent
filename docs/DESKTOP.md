# Native desktop app (Task 47)

`fagent-desktop` (`crates/desktop`) is the FAgent viewer as a native app, with an optional MCP
server in the same process. **Only macOS is supported for now**: Windows and Linux are neither built
nor tested (see "Not done yet"). Status (2026-12-24): phases 0–4 are built and checked on macOS, with
a shell that follows the owner's design; phase 5 (memory comparison with the browser viewer) and
the items under "Not done yet" are open. Design, cases C0–C5 and acceptance criteria:
[`tasks/47-native-desktop-app.md`](../tasks/47-native-desktop-app.md).

## Run

```sh
cargo build --release -p fagent-desktop
target/release/fagent-desktop
```

Everything is on its settings page (the gear, or Cmd/Ctrl + comma). The only option is
`--hidden`: start in the menu bar or tray without a window, as the login item does. Two
environment variables:

- `FAGENT_DATA_ROOT`: the default SQLite data root (else `~/.fagent`, as `fagent-server`).
- `FAGENT_DESKTOP_CONFIG_DIR`: another directory for settings and session. Passwords are then
  kept in memory only, never in the system keychain, and launch at login and the agents' config
  files are off limits. Tests and measurements set both.

## Modes

| Case | Settings | What runs |
| --- | --- | --- |
| C0 first run | Local, SQLite, MCP off | One in-process `Storage`; no TCP port is open |
| C1 agents on this machine | Local, MCP on | The same `Storage` behind `127.0.0.1:<port>` (API and `/mcp`) |
| C2 another server | External server | HTTP and SSE to its URL; no storage and no port here |
| C4 PostgreSQL | Local, PostgreSQL | As C0/C1 over your database |
| C5 port taken | Local, another port | As C1 |

- **One process per SQLite root.** The app and `fagent-server` share `~/.fagent`, and SQLite's
  `.instance.lock` lets one of them open it. If a server has the root, the app says so and offers
  to connect to it; while the app has it, `fagent-server` fails with `DATA_ROOT_LOCKED`. The
  app's own MCP switch replaces running `fagent-server` on that root. A root that was moved while
  the app has it open can be chosen at its new place.
- **Changing MCP or its port** restarts the server part over the same storage: tabs stay open and
  continue from their last revision. **Changing the database or mode** closes the tabs, after a
  confirmation.
- **Apply** gets the new configuration ready beside the old one, saves the settings and the
  password, and only then switches. If any step fails, also a denied keychain or a settings file
  that cannot be written, the old connection, its tabs and the saved settings stay. An MCP port
  that does not change stays open during a switch. A launch that still waits for its server ends
  for an Apply, and begins again if that fails.
- **PostgreSQL is yours to manage.** Apply opens it as `fagent-server` does (it creates the
  runtime schema when missing); only "Test connection" is read-only. Commits made by other
  servers on the same database appear when a tab reloads, not live: a click on "Live" in the top
  bar does that.
- **External** servers answer only loopback hosts, so reach another machine through a port
  forward to a `127.0.0.1` URL or through its public viewer (with its password). Without live
  updates the top bar offers Reload, and the project list is read again whenever the library
  comes to the front. The app's own MCP address is refused, because External mode would close it.
  A server that takes the connection has 15 s to say what it is.
- **A server or database that cannot answer for a moment** (busy, restarting, also when a proxy
  answers in its place) loses nothing: tabs try again by themselves, and so do single fonts and
  images, three times within a few seconds.
- **Downloads** from an external server take as long as a slow link needs; one has failed after 60 s
  of silence. The app reads at most 256 MiB for a snapshot, 64 MiB for a font or an exported file,
  24 MiB for an image, 4 MiB for any other answer, and 100 pages of the project list.

## Agents

The "Agents" card of the settings page adds FAgent to Claude Code and Codex, for the user, as the
MCP server `fagent`. It has a row for each config folder with the state, the address and the file.

| State | Meaning | Buttons |
| --- | --- | --- |
| Not installed | no `fagent` entry | Install |
| Installed | the entry has the address of this app (`localhost` is `127.0.0.1`, a last `/` does not count) | Remove |
| Another address | it has another one, or starts a program; shown without password and query | Update, Remove |
| Turned off | Codex, `enabled = false` | Turn on, or Update if the address is another one; Remove |
| No command found | `claude` or `codex` is missing | Copy command (Claude Code) or Copy config text (Codex), Choose program… |
| Config not readable | the file, and why, with the line; never its text | none: it is left alone |

- **These buttons act at once**, on another program's file, and have nothing to do with Apply and
  Cancel; the card says so. They work with the settings that run, not with what is typed on the
  page. While the typed mode, port or URL differs, nothing can be installed: apply that first.
- **"Turn on MCP and install"** stands there while MCP is off. It turns MCP on like the switch in the tray,
  with the saved settings; everything typed on the page stays there, not applied. When MCP
  cannot be turned on (a port that is taken), nothing is installed and the row says why.
- **The address** is this app's `/mcp`, or in External mode the external server's. A public viewer has
  no MCP server, so there is nothing to install, nor before the app is connected to the external
  server, which alone can tell. After another port the row offers Update. Agents
  reach this app only while it runs, and see a new entry after their session was restarted.
- **The agents' own commands write**: `claude mcp add|remove --scope user` and `codex mcp add|remove`.
  The app only reads the files, keeps nothing of them but its own entry, and logs none of it. After every
  command it reads the file again: that decides what the row says, not what the command reported.
- **An update takes the entry's other settings away** (headers, timeouts, `enabled_tools`), so the
  row names them and asks first. Claude Code cannot replace an entry: the app removes and adds it,
  and when the new one is refused it puts the old one back with its other settings, through standard
  input and never on a command line. The row says so when a part or all of it could not be put back.
- **A change that has begun is finished before the app quits.** Each command has 10 s (Codex looks for a login at
  the address for up to 5) and is killed then, with all it started. An update of Claude Code can take three,
  so a quit can take 30 s longer; a launch meanwhile waits for it, up to 50 s in all.
- **Where the commands are**: an app that was opened from the Finder has a short `PATH`. In this order: the
  program the user chose, the login shell's `command -v`, that shell's `PATH`, `~/.local/bin`,
  `/opt/homebrew/bin`, `/usr/local/bin`, and npm's global folder.
- **The config folder** is the one a login shell names in `CLAUDE_CONFIG_DIR` or `CODEX_HOME`, else the
  agent's own (`~/.claude.json`, `~/.codex/config.toml`). "Other folder…" adds more, for people who
  run an agent with several (Cmd + Shift + . shows hidden folders in the dialog); the × takes one off the list and changes nothing in it. Folders and
  chosen programs are saved at once, in `desktop.json`.
- **The login shell** is asked once per launch, when the page is first opened, and again only by "Check
  again". It runs as an interactive one, because most people export these variables in `.zshrc`,
  which no other reads (bash reads `.bash_profile`, and `.bashrc` only if that names it). If it gives
  no answer within 3 s, a plain login shell is asked, and the card says that the sessions may use
  another folder. What an interactive one said before is kept then. Only the two commands, `PATH`
  and the two variables are asked for.
- **What is selected**: with MCP on, agents have a tool `get_selection` for the tab in front
  ([SERVER.md](SERVER.md)). While the settings page is open that is the tab below it.

## Window, tabs and tray

One tab per project, each with its own engine model, page, camera and selection. Drag or scroll
to pan, pinch or Cmd/Ctrl + scroll to zoom, click to select, double-click to zoom to a frame.
The hand tool (H, or while the space bar is held) pans without selecting; V goes back to the
select tool. `+` and `-` zoom, 0 fits the page, 1 is 100%, Escape clears the selection. Enter goes
from the selected node to its first child on show and Shift + Enter to its parent, while no control
has the focus. Shift + D switches Dev Mode. The zoom
percentage opens a menu with the zooms and the level of detail, which is saved at once.
Cmd/Ctrl + W closes the settings page, else the tab (or hides the window), Cmd/Ctrl + comma opens
settings.

The shell follows the owner's design of 2026-12-24; colors, type and card sizes are in
`src/ui/{theme,fonts,layout}.rs`. Text is a point smaller than in the design (owner, 2026-12-28):
13 pt, 14 for titles of cards and 12 for notes. It has a light theme only. On macOS the tab bar is the window's
title bar.

- **Cards** keep a size that follows the window, never their content: what does not fit scrolls
  inside the card and stops at its ends (egui's rubber-banding is off). The inspector can be put
  away.
- **Trackpad scrolling** follows the fingers step by step: `scroll` rearranges the events, because
  egui 0.37 drops the first and last steps of a gesture and pays steps out late after a rest, and
  a list that scrolled is laid out again in the same frame. Mouse wheels keep egui's smoothing.
  Shift turns a scroll at its next step; momentum keeps the direction the fingers left with.
- **A scroll belongs to the surface it began on**: a card, the board, the tab strip, a page or a
  popup. What is still owed of it, the rest of a wheel's step or the momentum, moves nothing else
  once the pointer is elsewhere; momentum goes on if the pointer comes back in time. A new gesture
  or step counts at once. `scroll::Latch` takes these steps out before egui, which only scrolls
  what is under the pointer; for the same reason the surface left behind stops instead of running
  out as in macOS. A new surface that scrolls has to be marked (`scroll::mark`; `card_ui` does it,
  and what has an egui layer of its own needs none).
- **Panning** draws only what comes into view, see "How it is built"; nothing is stretched or soft.
- **Tabs** keep their width and scroll sideways when they do not fit, with any scroll over the
  strip. The tab in front comes into view when it changes, and after a close the next tab's × is
  under the pointer. Only the bar's free space moves (drag) or zooms (double click) the window:
  `platform::keep_presses` stops AppKit from dragging it by the top 32 points.
- **Inspect** copies a property's value on a click, or with Enter or Space; the rows are one Tab
  stop and the arrow keys walk them. Every tab keeps its own scroll position and whether the card
  is put away. A token or style shows its name and copies its value: colors
  as `#RRGGBB` or `#RRGGBBAA`, gradients and images as text (`Image, tile at 50%: <asset>`), a paint of
  a kind it does not know as its JSON. A number with more than two decimals is
  shown rounded and copied whole. The name of an instance's component is a link that opens the
  component's page and selects it. What an instance changes is told in the words of the other
  sections, by node (`inspector/changes.rs`); what has no words says "Changed" and copies its JSON.
- **A vector** has a section of its own (`inspector/vector.rs`) with its view box, fill rule, stroke
  and path; its fill and shadow are under Layout as everywhere. Lengths there are in view box units, so they
  have no unit and are not rounded. A path shows its first 200 characters and its length, and copies
  whole. A list has a row for each entry with its own paint and opacity: a filled square is a fill, a
  ring a stroke. Such a row copies the path data, and its tooltip has the rest of the entry. An icon
  that is a component reads "Component", and its instances link to it inside its frame.
- **Masks and adjusted images**: a layer that masks its siblings has a mark of its own in the layer list, a square with
  a hole, whatever its kind. Under Layout are `Mask`, a paint like a fill, and `Masks siblings`, by alpha or by
  luminance; under Image a row for each slider that is moved.
- **Icons** are one bundled subset of Material Symbols Rounded (fill 1, weight 400, optical size
  24) with only the icons in `src/ui/icons.rs`; a new icon needs a new subset that keeps the `rclt`
  feature. Three are not in it: `src/ui/outlines.rs` draws the outlines of Font Awesome's
  `hand-paper`, of the `shapes` of Material Symbols, which stand for a vector in the layers and
  the inspector, and the one for masks. Sources and licenses: `crates/desktop/assets/icons/README.md`.
- **Layers** start closed and open one level at a time; closing a row forgets what was open below
  it. A selection on the board opens the rows around it and scrolls to it. A click on a row moves
  the camera there.
- **Turns and copies**: under Layout are `Rotation`, `Flip` and `Repeat` with its step. "Computed bounds" are those of layout, the
  upright box; a turned node has the place of the box around what is seen of it below them.
- **The selection outline** is a plain rectangle on the node's edge, as in the web viewer; that of a turned node, or of one in a
  turned node, is turned (`tab::Shape::quad`). A click finds a node where it is seen; copies of a repeated node are not hit.
- **Dev Mode** is the `</>` switch after the hand tool. On, as it is at first, the board has the sizes,
  distances, paddings and gaps described below. Off, only the outlines of the selected node and of the one
  under the pointer stay, and nothing else is looked up. It goes with either tool,
  and neither the menu of a right click nor the keys depend on it. It is one switch for all
  tabs, saved on Quit in `session.json`; without the restored session (settings) a launch begins with it on.
  In windows under 1016 points with the inspector open the pill has less room between its buttons.
- **Size and place of the selected node** are written on the board (`src/ui/canvas/overlay.rs`; the
  geometry is in `measure.rs`, the free places in `room.rs`): a badge `W × H`, and dashed lines to
  the top and left edges of its root frame with the distances. The numbers are X, Y, W and H of the
  inspector's "Computed bounds", measured from the root frame; for a turned node the lines go to the box around it, whose
  distances they have, while the badge has the size it was given. "Position" under "Layout" is what was
  authored: it counts from the parent, and a parent that stacks its children ignores it. A line
  under 0.5 px is left out, a node that sticks out has a negative number, and a root frame has only
  the badge. All labels stay between the cards and off each other and the frame names. A distance
  is on its line, or beside a short one; when that place is taken or on the node's edge, it moves to
  the nearest free one, first along the line away from the node, and into a node that has room for
  it. The badge is under the node, else above, inside or beside it, and is left out when all of that
  is taken. Nothing is written before the frame is computed.
- **The node under the pointer** has the outline of a selected one in a lighter color, and no size.
  There is none on the selected node itself, over a card or a frame's name, with the hand tool, while
  a menu is open, and while the board moves: it comes back a tenth of a second after the board has come to
  rest, so that it does not flicker between two steps of a trackpad.
- **The pointer counts only where the window is in front** (`src/pointer.rs`). Under Mission Control,
  App Exposé, or a window of another app the app has no pointer: no hover, distance or tooltip, and the
  plain cursor. The next move over the window brings it back. A drag that began in the window goes on.
- **Distances between two nodes** (`src/ui/canvas/between.rs`): with a node selected and the pointer on
  another one of the same root frame, red lines have the distances between their boxes. When one is in
  the other, or they overlap, these are the distances between equal edges; when they are apart, the
  gap on each axis on which they are. If they do not face each other, a line starts at the middle of
  the selected node's edge, and a dashed one prolongs the edge of the other node to its end. A distance under
  0.5 px is not drawn, so nodes that touch have none. The dashed lines to the frame are gone meanwhile;
  the badge stays, and moves aside when a line starts where it was. A node of another frame only has
  its outline: where frames are on the board is the viewer's choice.
- **Padding and gaps** (`spacing.rs`) are tinted, with their sizes, while the pointer is on the selected
  node itself and that lays out its children. The padding is that of the rule the frame was computed with
  (`Model::stack`): tokens, breakpoints and what instances change are in it, and a stroke inside the box
  is around it. A gap is the real space between two children, or between two lines of a wrapped row, so
  it can be larger than the authored one (`space-between`). A turned stack has them turned as it is;
  the numbers are those of its layout. A turned child counts with its upright box. A gap whose number
  finds its place taken has only its tint. Nothing is shown while the frame is behind the newest revision.
- **A right click** selects the node under the pointer and opens a menu (`src/ui/canvas/menu.rs`): up to
  eight layers there from the topmost down, each of which a click selects, and Copy link, Copy ID,
  Export PNG and Export SVG, which are the inspector's own actions. On the name of a frame the menu has that
  frame alone. Where there is no node, a right click clears the selection like any click, and opens nothing.
  On macOS a click with Ctrl held is a right click, on the board and on names; what counts is whether Ctrl
  was down when the button was pressed. Such a click never is the second one of a double click, and a drag
  with Ctrl pans as every drag does. Elsewhere Ctrl changes nothing.
- **A node that moved to another frame** can be in two for a moment, while the old one waits for a
  font or an image. Its numbers, outline, "Scene source" and the camera's aim then all come from the
  frame that the newest revision names, or from the old one until that is computed (`Tab::holder`).
- **Pages** show all their frames, in rows in the authored order. The web viewer's packing into
  free space is off, and there is no All pages view (owner's decisions, for now).
- **Text** is in the font browsers show for the web viewer's CSS: on macOS the system's San
  Francisco, with its own spacing and optical sizes, elsewhere the bundled Noto Sans. Designs on
  the board never use a system font.
- **Copy link**, or Cmd/Ctrl + C, gives the web viewer's address of the selected node: on the
  external server, or on this app's own port, whether or not MCP is on. The app serves no web
  viewer, so there the link only names the node for an agent.
- **PNG and SVG** export through the server's own export code; the backend is the one the build
  uses for exports.
- **The status bar** says what runs: mode, database and MCP, each of which opens its settings
  section, and at the right the RAM of all projects in node memory (`src/ui/memory.rs`). A click on
  it lists them, the largest first, with a square button that unloads one: at once, or after a
  question that names the tabs that close with it. Nothing below the question reacts until it is
  answered, Cmd/Ctrl + W included, and it goes away by itself when the project or its last tab does.
  Amounts are node memory's estimate in whole MB, 1 at least, and from 1024 MB on in GB with one
  decimal. The total is the sum of the amounts as shown (`src/memory.rs`), so the rows always add up
  to it; it can be off by half a MB for each project below 1 GB, a little more for tiny ones, by a
  twentieth of a GB for each larger one, and by as much again once it is in GB itself. With an
  external server the item is absent: the projects are in that server's memory.
- **An unloaded project stays out** until somebody asks for it: a tab, or an agent, whose next call
  loads it without a word. The library alone does not: the card shows the cover on disk, also an
  older one or none, until the project has a newer revision or is opened.
- **Check a project when it opens** (settings, "Startup and session"; Local mode, off by default)
  has every rule checked over a project once it is in memory, one project at a time, beside
  everything else. Turning it on needs no restart, closes no tab and also checks what is in memory
  already. It needs several times the memory of the project while it runs, so it ends early when the
  project changes or leaves memory: one an agent is working on may never be checked to the end.
  What it finds comes as a message with the rule, the code and "Show node"; the message goes with
  the tab, and is there again when the tab is opened again. A project so damaged that node memory
  refuses to load it is a finding as well, once for each try. Nothing depends on the check: a frame
  that cannot be drawn says so on its own, and a batch is judged on what it changes. The log gets
  the code and the IDs, never the message, which can hold text of the project.
- **A broken project stays in its tab.** A frame that is too deep (128 levels, as for a batch) or
  too large (2,048 nodes, hidden ones included) is refused before it is made, and says so in its
  place. So is a frame inside an instance of more than 20,000 nodes, however small it is itself:
  the instance is expanded whole. A project that makes the app panic leaves "This project cannot be
  shown" with "Try again" where its board was; the other tabs go on. A new revision is tried by
  itself, until the project has panicked three times within a minute: then only "Try again" does,
  and it counts from the start.
- **A project that ended the whole app**, or was being opened when it was killed, is held back: no
  launch opens it by itself, and the library shows only the cover it has on disk, if any. A message
  offers to open it as it was, page, camera and selection included. It comes with every launch on
  the same connection until the project is opened or the message is dismissed; after that the
  project still waits to be opened from the library.
- **The library** shows up to three frames of a project's first page. Pictures are made one at a
  time in the background; projects over 48 MB, or whose frames take over 5 s, keep a drawn cover.
  One that took too long, or lacks a font or image that could not be read, is not kept on disk: the
  next launch tries again. After a failure the app waits 15 s, then longer each time, up to 10
  minutes.

Closing the window hides it: the process, the MCP port and every tab stay. Changes that arrive
meanwhile are computed when the window is shown again, only for the frames that changed. Quit is
in the tray menu and the app menu; it stops the port, releases the storage and saves the open
tabs for the next launch. It gives an export that is still running 2 s, and an Apply as long for
each step: one that still waits then, for the keychain's answer for example, was not made. A
second launch brings the running window to the front, unless it is one with `--hidden`; while the
app quits, it waits for that and starts. An app that cannot start, for example because
`desktop.json` is damaged, says why in a dialog.

The FAgent mark, two hands that frame a view with two eyes, has three drawings: one for the Dock
and the app switcher (macOS; set while the app runs, and the icon of `FAgent.app`), one for the tab
bar and one for the menu bar or tray. The two small ones are drawn from their paths in the size that
is shown, with straight edges on whole pixels (`src/mark.rs`); files and sizes:
[`assets/app-icon`](../crates/desktop/assets/app-icon/README.md).

While the window is hidden the app has no tile in the Dock (macOS), and it gets a new one when the
window is shown. The Dock keeps the old tile for about 550 ms, and a picture that comes meanwhile
goes away with it: a program without a bundle then showed the system's "exec" icon until it was
hidden again. So the app gives its picture again 600 ms after the window was hidden, and 100 ms,
700 ms and 3 s after it was shown (`src/app/dock.rs`). If the window is opened again within that half
second, the Dock shows two tiles until the old one is gone, the new one with the "exec" icon; that is
the Dock's doing. `dock_check` reads in the Dock's log what became of the tile.

## Files and passwords

| Where | What |
| --- | --- |
| Config directory (`~/Library/Application Support/FAgent` on macOS) | `desktop.json` (settings, with the agents' folders and programs that were chosen), `session.json` (tabs), `recent.json` (when each project was last opened), `opening.json` (the projects that are being opened, until they are on screen, and those that are held back, until they are opened), `covers/` (pictures for the project library, at most 500 files and 64 MB; safe to delete), `instance.lock`, `focus.sock`; JSON files and covers are readable by the user only |
| System keychain, service "FAgent Desktop" | The PostgreSQL URL when it has a password, and one viewer password per server origin |
| `~/.claude.json`, `~/.codex/config.toml`, or in the folders shown | One entry, `fagent`, written by `claude` and `codex` when a button of the "Agents" card is pressed |
| Login items, only while "Launch FAgent at login" is on | macOS: `~/Library/LaunchAgents/org.fagent.desktop.plist`; Linux: `org.fagent.desktop.desktop` in the XDG autostart folder |

The settings file holds the PostgreSQL URL without its password. Percent-encode `#`, `/`, `?`,
`@` and `%` in a password: a URL that the PostgreSQL driver and the URL syntax read differently is
refused before it is opened or saved. An external URL with a password in it is never saved,
whichever mode is active. A stored password is used only
for the exact URL or origin it was saved with. A viewer password is sent only over HTTPS or to
this machine. Plain HTTP to a host outside private networks shows a warning.

## How it is built

- `source`: the `Source` trait. `LocalSource` calls `fagent_server::embed::LocalViewer` (no HTTP,
  one `NodeMemory` for MCP and viewer); `RemoteSource` speaks the documented HTTP API and SSE.
- One copy of a project: `board::Document` and the engine's `Model` read the same immutable
  `ReadView`. In local mode it is the one node memory publishes, so an open tab adds only its pages
  and drawn frames, and the next revision shares every node that did not change. With an external
  server the app builds one view from the JSON it gets. Neither the idle time nor the memory budget
  drops a project whose current view is held: that would free nothing, and the next MCP read would
  load a second copy. Its 60 minutes start when the last tab lets go, and are checked once a
  minute, with MCP on or off. An asset or font import, or unloading the project, still drops it;
  the tab then keeps its copy until it reads the next revision or closes. The loader lets the
  resolved nodes of a frame go once the frame is computed; its digest is kept for the revision.
- `service`: opens, restarts and switches configurations; `backend`: the tokio thread that owns it
  and follows open projects. The UI thread waits for no server, database or keychain. It does read
  and write small files of its own, and the settings page looks both data folders up on their disk
  when it is edited while tabs are open.
- `agents`: FAgent in Claude Code and Codex. `find` asks the login shell, `run` runs a program in a process
  session of its own (without this app's terminal, and killed as a whole), `claude` and `codex` are what differs, `work` looks and changes, and `state` is what the card
  shows. The app hands it the computer (`Machine`); without one, as in tests, the card is off, and tests make one with a home folder and
  stand-ins of their own.
- `selected`: the UI thread writes down what is selected after every pass, message and action, and `get_selection` reads it.
- **Panics** (`guard`): what a tab does with its project runs in `Tab::guard`, the drawing in
  `Gpu::draw` and the shell in `Core::pass`. After one the tab drops model, loader and document
  (`tab/broken.rs`), and what was in the middle of its work is made anew: the GPU half through
  `App::revive`, as for a lost GPU, and egui with it when the shell panicked (`app/recovery.rs`).
  Until that is done `app/revival.rs` says that nothing of the old half may be used, whether the
  window is hidden, shown or opened by a second launch meanwhile. It also keeps the second between
  two tries; only those for a lost GPU count toward the limit after which the app closes. The tab
  in front takes the blame once; without one, or when the next frame panics all the same, the app
  ends as it always did. Every caught panic is in the log with its place. The crate does not build
  with `panic = "abort"`.
- **`opening.json`** (`opening`, `core/opening.rs`) names a tab while the backend reads its project,
  and from the first work on its page until that page was complete on screen, or an error in its
  place; a server that is away is no such end. What the next launch still finds there moves to the
  `held` part of the file, with its tab and its connection, and is taken out of the session. Only
  opening the project removes it; a message that is dismissed leaves the ID, without the tab.
- **After a load** node memory works on a thread of its own (`crates/storage/src/memory/checks.rs`):
  it computes the sizes of the components, which the first batch needs, and then runs the check of
  projects if that is on. A batch that comes before the sizes are there waits for them. What the
  check finds stays with the load it is about; `source/local/findings.rs` hands it to the tabs.
- **Unloading** closes the tabs, ends what follows the project, and only then drops it from node
  memory (`Core::unload`, `Worker::unload`). Stopping a follower or a cover does not stop its read,
  which would load the project again: `source/local/reads.rs` counts the reads on their way, the
  unload waits for them and later ones wait for the unload. Opening the project meanwhile calls the
  unload off.
- **The amounts** come from `backend/memory.rs`: after an event that can change them (a snapshot, a
  commit, a cover, an export, an unload), every second while the list is open, else every 15 s, and
  never while the window is hidden. A message is sent only when what is on screen would look
  different, so an idle app stays idle.
- `tab`, `board`: one project without GPU or window types. The loader computes frames on the UI
  thread for at most 8 ms per redraw (4 ms while the board moves), reusing every frame whose
  content digest is unchanged. New frames and their images enter the model together, at most every
  100 ms while more are on their way, and the board is drawn whole when they do. In between the
  model is exactly what the board shows, so a pan can add strips to it. A reload, or a connection
  that comes back, asks again for images that failed, without computing anything. Adjusted ones are fetched again when others need
some of their room, and shown as they are until then. Images that the
  latest revision uses on no page are freed on the GPU; those of pages that were left stay, but for adjusted
  ones, which go with the last frame on the board that has them. The
  board layout fills rows (`Arrange::Rows`); `Arrange::Packed`, unused for now, is a port of
  `web/src/scene/frameLayout.ts`, checked against boards computed by it.
- `render`, `ui`, `core`, `app`: Vello into a texture, egui over it, the state behind both, and
  the winit window. `layers` holds the open rows of the layers card, `covers` and `recent` what the
  library shows, `login` the login item. `lod` ports the screen-based threshold of `web/src/engine/lodSetting.ts`
  (Task 52); a test compares the constants.
- **What is under the pointer** is looked up by `Tab::hit_at` (`tab/pick.rs`), again only when the pointer,
  the camera or the content of the board has changed; a click then takes the same answer. Only frames
  whose nodes reach the pointer are searched. The rule of a stack is resolved once for each revision,
  when the pointer is first on it (`tab/stack.rs`). A pointer that rests asks for no frame, and
  none of this draws the board's texture again.
- **Whether the window is in front** (`platform/front.rs`): macOS tells nobody that Mission Control is open, and may
  go on sending the pointer's moves, placed on the picture it shows of the window. AppKit's answer for
  the window at a point is no help there: it passes the Dock's own windows and names ours. So the window
  also has to be shown in its own place and size, which `CGWindowListCopyWindowInfo` tells without a permission: Mission
  Control scales every window, App Exposé even a single one, by some 4%.
- **That question is asked seldom** (`pointer.rs`), because the thread that draws waits for the window server: 1 to 2 ms
  as a rule, 5 to 6 at worst. An answer holds for 100 ms, and for all of a scroll or pinch with its momentum, and is
  asked for once more when it runs out. A hand that moves asks 10 times a second, a scroll or pinch at
  its start and after its end, a drag only when it is over. The first question of all takes longer, so it is asked while the
  window opens. A window on its way to its place is asked about for a second after the last move.
  With a question for every event, as at first, it was 120 a second, which took 7 to 16% of the thread's time.
- `render/sheet`, `render/board`: the board's texture is a little larger than the canvas and its
  edges meet. While the zoom stays, the window moves over it by whole device pixels, and new strips
  of at least 64 px are encoded into the part that left the view. A new zoom, size, tab, level of
  detail or content draws the whole view. The camera keeps to whole pixels while it only moves, so
  frame names, the selection outline and its measures stay exactly on the board. An egui callback
  (`render/picture`) paints the texture, because its place is known only after the pass has moved
  the camera. Blurred shadows may differ from a direct render by up to 5/255, as two direct renders
  at different camera positions do. The texture follows the device's size limit; what a larger
  canvas has beyond it stays empty. Images longer than that limit are averaged down before upload.
- **Effects** and the paints `noise`, `pattern` and `mesh` are pictures made on the CPU, once, and kept as textures
  ([ARCHITECTURE.md](ARCHITECTURE.md)). A thread makes them (`render/pictures.rs`), as one takes 4 ms on average and up to 50,
  and wakes the window when one is done. Every frame hands it what the view and the 68 px around it need, in place of what
  the frame before asked for, takes what is done, 8 MiB per frame at most but one at least, and never waits: until a
  picture is there the effect is left out, or a coarser one is drawn. What is made waits in its version of the frame on
  the board, and goes with that after a commit, with a closed tab or a project that is loaded anew; a new GPU gets
  what the old one had not taken yet. One that shows others is not made while one of those is missing (`made/ordered.rs`).
  If making one panics, the effect is left out until the next commit. A new picture is drawn where it
  shows, in patches; more than 8 of them, or half the board, is a whole draw. After a commit the old ones are drawn until the
  new ones are made; that of a glass or a backdrop blur moves with its box and is stretched to that (`made/last.rs`). The
  textures are freed with their frame, tab or project.
- **Fills over a glass are in its picture**, also those that blend with what is behind it, as every fill of a liquid
  glass does (`Prepared::for_board`): each would be a layer, a blend pass and a copy back, after all that lies before it in its
  frame, and that frame would keep its layers. That needs a frosted glass or a backdrop blur over a root frame with an opaque
  fill, outside of faded, masked and blending groups and of what a pattern repeats, and solid fills, over a plain blur not
  by `color-dodge` or `saturation`: then the picture has all that they meet. Along
  the outline one part covers a pixel where three did, which is up to 40 of 255 off. A glass that has neither its picture nor
  one of the revision before, because it is new or its picture was dropped, is drawn without the fills that blend: it is clear for a
  moment, and never a plate in their color. `render::glass_tests` counts the layers and, on Metal, the render passes of a
  whole page: 5 to 15 passes up to 200 %.
- **How fine those of glass are** follows the zoom, in steps of 2, from 1/64 to 2 pixels per px: 0.85 to 1.7 for each device px. So a page
  with 165 of them has all in 27 MiB and 0.2 s when it is looked at as a whole, instead of 217 MiB and 0.6 s, and the
  next step is ordered before the last one has to be stretched. Finer ones stay, so zooming out and back makes nothing. A
  glass in a picture that has the same pixels at every zoom (a layer effect, a backdrop blur, a tile, a mask) has 2 pixels per px at
  every zoom too, and one in another glass follows the zoom with that. When the view has all it
  needs, the frames around it get theirs, those of glass coarse ones, the nearest first, for the moment they are panned to.
- **Pictures take 256 MiB**, those of all tabs together, with those made ahead and those that wait to be shown. Only what is in
  view may take more; if that wants more than 40 Mpx, the largest are coarser. Beyond 256 MiB tabs that are
  not in front lose theirs, then the frames that were not in view for the longest, then those in view their finest sizes.
  What is made ahead ends where the most that a frame's pictures can take would not fit any more, so none is
  dropped for it, and a view at rest comes to rest (`engine-wasm/src/pictures.rs`). An image that is on the
  GPU already when an effect first needs its pixels is fetched again, and uploaded only once.
- **Fewer layers.** A clip or a blurred shadow normally makes Vello draw into a texture of its own:
  that part is cleared, drawn, and copied into what is under it. The board asks the encoder for
  `direct` drawing instead (`crates/paint-vello/src/direct.rs`): a clip cuts each part that reaches
  its edge, and a computed blurred rect stands in for the blur filter. The result is not
  byte-identical, so it is on only while the level of detail is; `Off` draws every layer. Exports,
  covers and the web viewer never use it.
- **Where a layer stays.** A `Plan` per zoom band (a factor of √2) decides for the whole scene, not
  for what is in view: a strip that a pan brings in has to look as it would in the whole. It bounds
  how far any pixel can be from the layered drawing and keeps the layer above 8 of 255. At the edge
  of a clip that is what all parts sharing a device pixel can differ by, whatever their colors; to
  it come the error of computed blurs (counted with 4 at most: see below), what clips further in are off
  by, and rounding: a step for each faint part, half of one for others, which is an estimate that
  the random designs below confirm. So a layer stays where a fill and a strong shadow, an image over
  its own fill, or a card with its photo end at or cross the same edge. Every blur of a box with a corner that is
  wider than high keeps its filter. A text whose letters or lines share a pixel at such an
  edge (tight letter spacing, connected scripts, lines closer than their ink), or that is underlined,
  is cut in a small layer of its own. Placeholders of missing fonts and images count, so there is
  another plan once those have arrived. A blend mode can make any difference larger, so what lies below
  a node, fill or shadow with one, and what is in such a node, is drawn exactly as with every layer. Only shadows
  there are computed like any other, unless the mode is steep: `multiply`, `screen`, `overlay`, `darken`,
  `lighten`, `hard-light` and fills by `luminosity` make at most about twice of what is off below them.
- **Computed blurs** are the Gaussian of the box to within 1.5 of 255, with another radius for each corner;
  of smoothed corners they know the area, middle and spread of what those lack of an arc
  ([fagent-vello](https://github.com/lucifer0x2/fagent-vello)). The filter is the one that is off: by up to 4 where it
  is wide, and along round corners, where it blurs whole pixels of chords in place of arcs, by about 20 over the
  deviation in device px, for black on white. A filter needs a layer three deviations larger than the box on
  every side, in every frame of a zoom, so shadows are computed where that shows little (`direct/blur.rs`). From
  a deviation of 12 px on, at the smallest scale of the band, one is computed whatever lies around it, unless
  smoothed corners put it off by more than 2. Those from 3 px on may be off by 8 together, wherever they lie on
  one another. A thinner one is a line that moves by a part of a pixel: it may be off by 40, or 80 inside of a pane of
  glass, for black on white. On designs that is half as much at most: 20, and 40 on the outline of a glass. Several
  of them in one place come to 1.5 times that together. Lines
  count along the side of the box that they are on. If that is too much, all shadows of the node that are not
  wide have their filter. Shadows of text and vectors still go through the filter up to 400 px.
- **What a plan costs**: 0.03 to 0.3 ms per frame, once per band, on the UI thread. All frames of a
  view of the bench's boards together take 1 to 9 ms. A plan has a budget (`direct/sweep.rs`), of
  which these use 8 % at most: 4,000 parts, shadows, clips or texts on one spot take up to 5 ms, and
  what is not found out by then keeps its layer, or its filter unless it is wide.
- **Depth.** A whole redraw has a depth texture as large as the board's: Vello then draws opaque
  parts first, front to back, and skips what they hide. It changes no pixel. Panned strips go
  without: clearing all of it costs more than it saves there. Where the GPU can (Apple's chips), it is
  a transient texture, which has no memory: its contents are gone when a render pass ends. So the
  opaque parts and the others are drawn in one pass, unless layers in between need several: filtered
  shadows, layers in layers, or more layers than fit into one layer texture. If there are opaque
  parts outside of the layers, the renderer then takes a depth texture of its own with 4 bytes per
  pixel (32 MiB at 4K) and frees it after 30 frames that did not need it, or with the window hidden.
  On other GPUs the depth texture always has that memory, and is released with the board's texture.
  At 4K, `pan_bench` with 60 screens peaks at 396 MB instead of 431 to 438 (M3 Pro, three runs each,
  2026-12-28). A pass with 8 million strips, 100 times those of the bench's boards, was drawn
  right on the M3 Pro; other chips were not tried.
- **Layer textures** may grow to 6144 px. Vello draws nothing at all when a layer is larger than its
  limit, and a filtered shadow needs one larger than the view: such a view is drawn in halves, down
  to 256 px, and a blur too wide even for that is computed, with layers as well as without. The label of a missing image is wider than
  the image, and counts for culling on the desktop, so that halves and strips have all of it. A draw that fails for another reason is
  not taken for the board; the next frame tries again. Layer textures of more than 128 MiB are freed
  after 30 frames that did not need them, and hiding the window frees all that scenes made the
  renderer allocate. Images stay.
- **Strips on several threads**: Vello turns every path into sparse strips on the CPU, which is most
  of the work of a whole redraw. Five threads (`render/threads`; fewer on machines with less than
  six cores) do it together with the UI thread, through a fork of `vello_gpu`
  ([fagent-vello](https://github.com/lucifer0x2/fagent-vello)). While the UI thread walks the tree, commands go into
  batches of about 50 µs of work. The threads and, once it is through, the UI thread take the batches
  and generate their strips; the UI thread joins them in recording order. The scene is the one a
  single thread would have made, strip by strip. A line of text is one command: whoever generates
  it also places its glyphs. The strips of a clip are generated by whoever first needs them, so
  clips neither end a batch nor cost the UI thread more than a copy of their path. Scenes of less
  than about half a millisecond, like most strips of a pan, wake no thread, and between scenes the
  threads sleep. They end with the renderer. If one panics, the UI thread does its batch again. On
  macOS they have the priority of the UI thread, which waits for them.
- **Boxes without strips.** A path becomes strips: rows of 4 px, each with at least three parts. The
  fork draws the straight part of a box with round corners as a rectangle, and a computed blur whose
  area is one as a whole (`vello_gpu/src/boxes.rs` there). A rectangle has one part, or five when
  its edges are not on whole pixels. Boxes with smoothed corners are strips as a whole. A 4K view of the bench's board with 60 screens has 32,000 strips
  instead of 105,000 at fit, 64,000 instead of 99,000 at 16 % and 28,000 instead of 52,000 at 50 %.
  Solid boxes keep their pixels, but for a rare one that is off by 1/255, and so do blurs. In a
  gradient a few pixels take the next color of its table, which at a hard stop is the other side of
  it: the shader looks colors up from the corners of larger parts. Turned boxes keep their strips,
  and so do those that a clip cuts without a layer: the encoder pushes each such clip as a path, even
  that of a frame without round corners. In the prototype a pinch frame took 4.2 ms instead of 5.0
  at fit, and 4.9 instead of 5.4 at 16 % (M5, frames without a beat, 2026-12-28).
- **Glyphs of fonts with cubic curves** (OpenType with CFF outlines) could vanish at some sizes, on
  boards and in exports: Vello dropped a whole path for one nearly straight curve in it. Vector
  nodes are drawn as lines and never did. Our copy of `vello_common` has upstream's fix
  until Vello 0.5.0 is used.
- **Very full views** are drawn in halves as well. The shaders look a strip's coverage up by its
  column, as an `f32`: with more than 4 million columns before it (16 MiB) they may read the column
  next to it. On an M5 nothing was wrong at 62 MiB and half of the pixels were at 125. The bench's
  boards have 4 to 5 MiB, 30,000 nodes in view with the level of detail off 9, and a 4K view of
  nothing but text at 4 device px 28. A part of 256 px is not divided further: it would take
  hundreds of paths over each other that cover nothing fully.
- **Shaped text** that no picture had for long is forgotten (`crates/paint-vello/src/shaped.rs`):
  above 16 MiB of lines and outlines, those that were not drawn since the last time go. What a
  picture has is always there for the next one.
- **A lost GPU** (driver restart, unplugged) is replaced through the path that makes it at launch,
  at most once a second. Tabs, scenes and cameras stay; images, covers and egui's textures are sent
  again. After eight tries within a minute the app saves its tabs, closes and says why; a panic of
  a project is no such try (see "Panics").

On a synthetic board of 30k nodes at 3840 × 2160 (Apple M5, paced at 60 Hz, 2026-12-24) a pan frame
takes 6–13 ms at p95 including the GPU, against 15–20 ms before, and under 1 % take over 16.7 ms,
against up to 42 % of the frames at 100 % zoom. Not better than before: panning while a board loads,
which draws the whole board every 100 ms. For zooming see below and "Zoom band". These are offscreen
numbers. In a visible window at the same size (60 screens, 2026-12-28, `pan_bench -- --window`), 3 of
about 2,600 frames came one refresh late, panning and pinching from fit to 200 %.

**When a frame is drawn** (`pace.rs`): on macOS 14 and later once per refresh, when the refresh
begins (`platform/clock.rs`, a `CADisplayLink`). The clock stops after half a second without a frame.
While it stands still although a frame is wanted (nobody sees the window), frames come every 100 ms,
and one after the other as long as a board loads.
Before, every event and every repaint egui asked for was drawn at once. The frames then queued up
behind each other in the surface, each with the input of the moment it was begun, although none was
late: a frame rate says nothing about this. In recordings of one screen, a board that was dragged
followed the pointer by 49 ms in the app and 33 ms in the web viewer. If a move has no new step when
the refresh begins, the frame waits up to 4 ms for it, because trackpads and programs that smooth a
mouse wheel send one step per refresh at about that time. `delay_check` measures both in the real
app (60 Hz, M5, 2026-12-28), from an event in the app's queue to the screen:

| | Drawn at once | On the clock |
| --- | --- | --- |
| Dragging: event to screen, median | 66 ms | 34 ms |
| Refreshes without a move among the first 12 after a rest, mean of 8 | 0.9 | 0 |

Windows, Linux and older systems still draw at once, which was not measured there. Screens of 120 Hz
were not tried.

**Zooming** draws the whole view in every frame. Before layers were left out and the depth texture
was added, a frame at 100 % took 92 render passes: 30 million pixels into the board for the 7
million in view, half of them card shadows under opaque frames, 24 million into layers, 24 million
of layer clears and 9 million of blur. Now it takes 2. GPU time of the board in ms, p50 / p95, all
variants interleaved in one process (60 screens, 2026-12-25), scaled to one GPU clock because the
GPU slows down when it has less to do:

| Zoom | Before | Depth only | Fewer clip layers only | Computed shadows only | All |
| --- | --- | --- | --- | --- | --- |
| 6 % | 1.8 / 3.3 | 1.0 / 2.0 | 1.4 / 2.0 | 1.7 / 3.1 | 0.6 / 1.9 |
| 16 % | 2.7 / 4.7 | 1.8 / 2.3 | 2.1 / 2.6 | 2.7 / 4.7 | 1.0 / 1.2 |
| 50 % | 6.8 / 12.5 | 6.1 / 9.5 | 4.6 / 5.6 | 4.4 / 5.6 | 0.9 / 1.1 |
| 100 % | 6.7 / 10.4 | 6.5 / 8.9 | 5.5 / 6.9 | 4.8 / 6.2 | 1.0 / 1.1 |

The parts need each other: what is in a layer cannot be hidden by depth. With the strips on several
threads as well, `pan_bench` before all of it and now, in turns on a quiet machine (load average 2
to 5), medians of the p50 / p95 of three runs in ms. Whole frames, GPU included:

| Pinching at | 10 screens | 60 screens | 240 screens |
| --- | --- | --- | --- |
| fit | 14.4 / 16.9 → 12.0 / 12.9 | 15.3 / 17.7 → 13.3 / 15.5 | 14.3 / 16.2 → 13.3 / 14.4 |
| 16 % | 15.6 / 17.0 → 12.9 / 13.7 | 15.6 / 16.6 → 12.2 / 13.8 | 15.6 / 16.8 → 12.9 / 13.8 |
| 50 % | 15.6 / 16.5 → 12.4 / 13.6 | 15.7 / 16.5 → 12.4 / 13.5 | 15.5 / 16.5 → 12.6 / 13.5 |
| 100 % | 15.7 / 16.6 → 10.4 / 10.8 | 15.3 / 16.6 → 10.5 / 11.1 | 15.6 / 16.6 → 10.6 / 11.1 |
| through all of them | 15.3 / 16.8 → 11.9 / 14.5 | 15.2 / 17.4 → 12.5 / 15.1 | 14.8 / 18.9 → 12.1 / 15.5 |
| the same, frames over 16.7 ms | 8 % → 0 % | 9 % → 1 % | 13 % → 2 % |

Of that the UI thread takes 9.7 to 10.2 ms at 16 % before and 4.8 to 5.5 now, 4.2 to 4.3 and 3.1 at
100 %. Frames in which the board does not change wait 4 to 5 ms for the GPU as well, which slows down
when it has little to do. The bench's cards have soft shadows: none of the 50 to 470 layers of its 4K
views at 16, 50 and 100 % remain. The `paint_bench` board
gains less, because its card shadows are fully opaque and keep their filter, as do the rows that clip
them along the cards' edges (118 of 1,646 layers at 16 %, 174 of 581 at 50 %, 63 of 199 at 100 %):
leaving out layers saved 14 to 34 % of the GPU time at 10, 16, 30, 100 and 200 %, and nothing at fit
and at 50 % (one run, not scaled to one clock). The process takes about 155 MB less, as most views
need no layer textures. Against the layers the render tests find at most 4/255 at the six zooms they try
from 27 % to 330 %; against `vello_cpu` it is as close as before. Random designs from 3 to 800 % zoom
are compared by `direct_random_tests.rs`, whole and in strips; `SEEDS=0..20000 SHOW=1` tries more of
them than the test does by itself.

## Checks

```sh
cargo test -p fagent-desktop                                        # headless: sources, service, tabs, state
scripts/task19-check.sh cargo test -p fagent-desktop --test postgres -- --ignored   # C4, disposable database
cargo test -p fagent-desktop --test real_agents -- --ignored --nocapture            # the installed claude and codex, in temporary folders
cargo run -p fagent-desktop --example shell_snapshot -- "$TMPDIR/fagent-shell"      # the shell as PNG files
cargo run --release -p fagent-desktop --example window_check -- 224                 # real window: hide, show, quit
cargo run --release -p fagent-desktop --example pan_bench                           # panning and zooming a large board; `--sheet glass` for one of liquid glass
SEEDS=0..20000 cargo test --release -p fagent-desktop --lib hunt_tests -- --nocapture             # more damaged projects than the 300 of a normal run
cargo run --release -p fagent-desktop --features fault-injection --example panic_check             # real window: a panic in three places, and a kill while opening
cargo run --release -p fagent-desktop --example open_check                          # macOS: time and memory to open a project; more sizes in the file
cargo run --release -p fagent-desktop --example delay_check                         # macOS: how far a drag follows the pointer behind
cargo run --release -p fagent-desktop --example overview_check                      # macOS: no pointer while Mission Control is open; opens it twice
cargo test --release -p vello_gpu                                   # the fork, with and without threads
FAGENT_REQUIRE_GPU=1 cargo test --release -p fagent-desktop --lib render::           # fails instead of skipping without a GPU
cargo test --release -p fagent-desktop --lib tab:: -- --ignored --nocapture        # time of a hit test on 7,000 nodes, and of the rule of the largest stack
cargo run -p fagent-desktop --example title_bar_check                               # macOS: presses in the tab bar reach the app
cargo run --release -p fagent-desktop --example dock_check                          # macOS: the icon in the Dock after hiding and showing; takes the focus for about a minute
```

Results on macOS (Apple M5, Metal, 2026-12-24): all pass. The release app is 52 MB, uses about
104 MB resident at first run (C0) and opened no TCP socket (`lsof`). `window_check` with 224
synthetic screens (small ones, about a dozen nodes each) used about 148 MB with the window open and
hidden, and computed each frame once across hide and show. These are single runs, not the
phase 5 comparison.

## Not done yet

- **Zoom smoothness**: strips are generated on several threads (instead of option B of
  [native zoom options](research/native-zoom-options.md)), but the UI thread still waits for them,
  then schedules and submits the frame. Options A and C wait for the owner.
- **Phase 5**: memory for C0/C1/C2 with 1 and 5 tabs against `fagent-server` with the browser
  viewer on one fixture.
- **By hand on macOS**: tray menu clicks, Cmd+Q and logout saving the session, Vietnamese Telex in
  the settings fields, a real keychain entry.
- **Launch at login**: not on Windows (the switch says so). The login item was checked as a file,
  not by logging in. If it was turned off in macOS System Settings, the page still shows it on.
- **Shell**: a dark theme; the file dialogs, trackpad feel and screen readers were not tried by
  hand.
- **Viewer**: an All pages board, notes, interaction states, playing motion; a font fallback chain
  for CJK and emoji and a monospace face.
- **No `vello_cpu` fallback**: egui needs a GPU device as well, so without an adapter the app
  reports the error and exits.
- **Linux and Windows** were not built. The tray needs `libappindicator` or the `ksni` feature on
  Linux, and a second launch on Windows cannot raise the first window yet.
- `docs/REJECTED-APPROACHES.md` says `vello_gpu` "runs only in the browser viewer"; rewording it
  for the native window needs the owner's approval.

## Toolkit decision

**egui 0.37** through `egui-winit` + `egui-wgpu` on our own `winit 0.30` event loop (not
`eframe`), with `vello_gpu` drawing the board into a texture on the same wgpu device.
The spike below confirmed it: gate 1 passes on the three headless views and at Fit in the
window, with one marginal failure in a window view at 0.74 device scale (see "Gate
results"); tabs, cameras and the hide/show/quit paths pass; IME and tray clicks still need
a manual check. egui failed neither gate 2 nor gate 3, so the Slint fallback was not run.

Why egui: `egui-wgpu 0.37` resolves to the workspace's `wgpu =30.0.2` (one wgpu in the
tree), so Vello and the UI share one `Device`/`Queue` and the board is never copied
through the CPU; our own event loop controls hide-on-close, surface release and (later)
single instance; pure Rust, MIT/Apache, AccessKit, IME events from winit.

| Option | Verdict |
| --- | --- |
| egui 0.37 (`egui-winit` + `egui-wgpu`) | **Chosen.** Same wgpu major, own event loop, MIT/Apache. |
| Slint 1.19 (`unstable-wgpu-30`) | Fallback only. Its wgpu API is unstable across minors (pin `~1.19`); GPL-3 or royalty-free with attribution, against this MIT/Apache repo. |
| iced 0.14 | Eliminated: wgpu 27; 0.15 still in development. |
| gpui | Eliminated: not wgpu; crates.io release lags Zed by about 11 months; Windows unclear. |
| Xilem/Masonry, Dioxus Native | Eliminated: alpha. |
| Tauri 2 | Eliminated: webview with JSON/IPC instead of an in-process engine; WebGPU in WKWebView uncertain; WebKitGTK weak on Linux. |

`docs/REJECTED-APPROACHES.md` rejects `vello_gpu` **for server export** (determinism,
readback cost). Drawing a native window with `vello_gpu` is a different use and is not
covered by that entry; export stays on `vello_cpu`.

## Spike (phase 0b): `spikes/desktop-shell`

A winit window with egui and the engine's `Model` → `draw` → `vello_gpu` path, using only
the public native API of `fagent-engine-wasm` and `fagent-paint-vello` (`gpu`). `View` is
built with `..Default::default()` so engine fields added later keep their defaults.

- `gpu.rs`: one instance/adapter/device/queue, native backends only (Metal, Vulkan, DX12).
- `vello_target.rs`: the renderer bridge; `draw` into a `vello_gpu::Scene`, rendered into
  an `Rgba8Unorm` texture that egui samples as a native texture; readback for parity.
  `vello_gpu` layer textures start at 2048 px (see "Zoom band").
- `render.rs`: per frame, the board (only when tab, camera or canvas size changed), then
  egui into the surface. `tabs.rs`: tabs with their own `Model` and camera.
- `app.rs`: the winit handler; `hide` / `show` / `quit` are the only paths for the close
  button, the tray menu and the self-test. `tray.rs`, `session.rs`, `ime_log.rs`, `ui.rs`;
  `ui_fonts.rs`: egui's fonts (the repository's bundled Noto Sans, see "UI text").
- Measurement modes: `sweep.rs` (`--zoom-sweep`, headless), `frame_log.rs` (`--frame-log`,
  one timing line per window redraw), `auto_zoom.rs` (`--auto-zoom`, the window zooms
  itself from Fit to 400%); `--text outlines|glyph-run|atlas` and
  `--layer-texture-min PX` change the GPU text mode and the layer texture minimum.
  `--auto-zoom` neither reads nor saves the session (it always starts at Fit on the first
  tab), so unlike `--self-test` it does not need `FAGENT_DESKTOP_CONFIG_DIR`.
- `platform/`: `cfg(target_os)` code only (macOS `Accessory` activation policy while hidden).
- Fixture: the engine's `paint_bench` port of `web/tests/engine-load-fixture.mjs`, read
  through `#[path]` (224 screens + 5 masters = 229 root frames, 31,330 scene nodes, four
  bundled fonts, one image). Synthetic content only. The `#[path]` reuse is spike-only (it
  reads a Task 52 path); the phase 3 app gets its own generator or a shared dev-fixture
  crate after Task 52 merges.

Run (from `<repo root>`; evidence images go to a directory outside the repository):

```sh
cargo build -p fagent-desktop-shell --release
target/release/desktop-shell --parity --runs 60 --out "$TMPDIR/desktop-spike"   # gates 1 and 4
export FAGENT_DESKTOP_CONFIG_DIR="$TMPDIR/desktop-spike/config"   # never the real config dir
target/release/desktop-shell --self-test --pause-ms 4000   # gates 2–4 (scripted; refuses without the variable)
target/release/desktop-shell                               # by hand, same variable
target/release/desktop-shell --zoom-sweep                  # per-scale draw cost, headless
target/release/desktop-shell --auto-zoom --frame-log       # per-frame cost in the window
```

### Gate results (Apple M5, Metal, macOS, 2026-11-30)

| Gate | Result | Evidence |
| --- | --- | --- |
| 1. `vello_gpu` on Metal draws the 229-frame board into a texture egui shows; matches `vello_cpu` | **Pass on the three headless views and at Fit in the window; one window view at 0.74 device scale failed marginally (0.5046%, translucent shadow pixels only)** | Headless (`--parity`, 2880 × 1800, DPR 2), straight RGBA8, a pixel fails when a channel differs by > 8, a view passes below 0.5% (the `spikes/native-paint-parity` gate): Fit 0.0007% (max 76), 100% 0.0000% (max 4), 37% 0.4511% (max 85). Composited over white: 0.0000% in every view (max 4–5). In the window (`--self-test`, the texture egui samples, read back, 2466 × 1659): 0.03–0.07% at Fit; 0.5046% (fail) in one run whose restored session left the camera at 74% (device scale 0.74). |
| 2. Two tabs with independent cameras; Vietnamese Telex in a text field | Tabs **pass**; IME **needs a manual check** | Self-test: tab switch plus a probe camera, hide, show; active tab and both cameras equal, `compute` delta 0. IME: the screen was locked during the run, so no input could be driven; the input path (winit `Ime` events into egui's `TextEdit`) is built and every `Ime::Preedit` / `Ime::Commit` is printed to stderr and shown in the "IME events" panel. |
| 3. Close hides, process keeps running, tray reopens the same tab and camera, Quit exits | Code paths **pass**; tray clicks **need a manual check** | Self-test through the same `hide` / `show` / `quit` the close button and tray use: window invisible, surface released, board target shrunk to 1 × 1, loop alive while hidden, same tab/cameras after show without recompute, Quit saves the session (restored and compared on the next launch: pass). The menu-bar item itself was not clicked (screen locked). |
| 4. Numbers | Measured | See below. |
| 5. `cargo check` for `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` | **Not verified** | Only `aarch64-apple-darwin` and `wasm32-unknown-unknown` targets are installed; none were added. |

Every straight-RGBA miss above 8 comes from pixels whose alpha is below 128 in both images
(at 37% all 23,384 of them): the viewer backdrop's soft drop shadow on the transparent
board, where unpremultiplying amplifies a one-step premultiplied difference of the blur
filter. On screen the board is composited over an opaque background, where the difference
is at most 5, but the gate (`visibleStraight` in `spikes/native-paint-parity/compare.mjs`)
has no composite-over-white rescue, so the 0.5046% window view counts as a failure. Two
limits of this check: the reference harness marks text cases `REVIEW_TEXT` rather than
`PASS`, and a whole-board fraction dilutes local differences, most at Fit, where a
few wrong frames would hide among 229.

### Numbers (gate 4)

| Measure | Value |
| --- | --- |
| Release binary (`target/release/desktop-shell`) | 28.7 MB; 24.7 MB stripped (26.6 / 22.6 MB before the UI font). Includes 4.1 MB of fixture fonts that the app will not embed, and the 2.0 MB UI font, a second copy of the fixture's Noto Sans in the spike. |
| RSS, window open, no board (`--empty`) | 85–86 MB |
| RSS, both tabs loaded and drawn (229 + 12 frames) | 395–431 MB (peak while loading 400–424 MB) |
| RSS, window hidden (surface and board target released) | 298–511 MB; unstable on macOS, re-measure in phase 5 |
| Draw at Fit (229 frames, 31,330 nodes, scale 0.023; `vello_gpu` default 512 px layer textures, before 5634bfd) | p50 15.9 ms, p95 17.2 ms (encode p50 8.6 ms) |
| Draw at 100% (DPR 2, first frame; 512 px layer textures, before 5634bfd) | p50 7.8 ms, p95 8.4 ms (encode p50 0.9 ms) |

Draw time is CPU wall time from the start of `draw` until `device.poll(wait)` returns after
the submission (encode + `vello_gpu` render + GPU completion), 60 runs after 3 warm-ups,
2880 × 1800; no timestamp queries. The table is the quietest run; other agents were
building on the same machine during later runs (load average 11–18), which gave Fit p50
24–41 ms and 100% p50 11–19 ms. RSS is `ps -o rss`, sampled every 250 ms during held
self-test phases; Metal allocations count in RSS on Apple silicon. Closest browser
reference: `docs/VIEWER.md` "Measurements — 2026-11-30 (prepared paint cache, Task 37)",
browser table: pan at Fit draw p50 14.0 ms, at 100% 6.9 ms, on the 2026-11-26 synthetic
fixture (225 screens + 4 masters). Machine (M3 Pro),
metric (worker encode + submit during a pan, no GPU wait) and fixture differ from this
spike, so the numbers are not directly comparable.

Since 5634bfd the renderer, `--parity` included, starts its layer textures at 2048 px
(see "Zoom band"). That removes the zoom band's warm-up cost but costs the same to about
10 ms more render submit at Fit in noisy sweeps, so the Fit row above (measured at 512 px)
is a lower bound for the current code. Gate 4 was not re-measured: the machine stayed
under load (load average up to about 50) after the change.

### Findings from the first manual run (2026-11-30)

#### UI text

Every egui string (tabs, buttons, IME field and panel, bottom bar) drew as tofu boxes;
the board text drawn by Vello was correct (headless `--parity` images at 100% read
normally and match `vello_cpu`). Cause: egui 0.37 has no default features, so without
`default_fonts` `FontDefinitions::default()` is `FontDefinitions::empty()` and no family
has a font. Fix: `ui_fonts.rs` installs `renderer/fonts/NotoSans.ttf` (OFL, already the
bundled fallback face) for the proportional and monospace families; a unit test checks
glyph coverage for the UI strings and Vietnamese (`tiếng Việt`, `Đường`, `ỹ ậ ữ`). Not a
system font, as the portability rule requires. Limits: there is no fallback chain, so CJK
or emoji typed into the IME field still draw as tofu, and the "monospace" family is the
proportional Noto Sans, so the code-point column does not align (phase 3 items).

#### Zoom band

Reported: zooming is smooth at small zoom, stutters past some zoom, and is smooth again
further in. `--zoom-sweep` (2880 × 1800, DPR 2, zoom steps of 10% around the canvas
center, Fit 1.17% to 400%) locates it between about 5% and 45% zoom (device scale
0.1–0.9), where the board first fills the canvas: 3–56 frames, 80–2,600 clip layers and,
from about 9.5% (text above the 4 device px greeking threshold), 2,600–28,000 glyphs in
view.

Two causes, measured separately:

1. **`vello_gpu` layer textures that only grow (spike-side, fixed).** `vello_gpu`
   starts its intermediate layer textures at 512 px and grows them to the largest layer
   drawn so far (`LayersConfig::min_texture_size`). Zooming in from Fit, the band's
   many layers do not fit 512 px pages, so `Renderer::render` schedules many rounds per
   frame until a later, larger zoom has grown the pages. The proof is that the same view
   costs more before the pages have grown than after: in one process, a second sweep over
   the same scales, with the same draw stats, is cheaper (512 px, band mean of repeats
   67–72 ms in pass 1 and 40 ms in pass 2, about 1.7× in total time), and at 8.6% zoom
   eight repeats cost render submit + GPU 36–44 ms in pass 1 (11–13 + 25–31) against
   6–9 ms in pass 2 (2.5–3.5 + 3.4–5.7), about 5×. The first draw at a newly reached size
   also reallocates the pages: 137–410 ms spikes at 5.9% and 9.5%. Fix: the renderer
   bridge builds the renderer with `Renderer::new_with` and a 2048 px minimum (in a
   probe, 1024 px halved the effect and 4096 px was slower again).
2. **Encode cost of what is in view (not fixed in the spike, see below for the app).** What remains in the
   band is `draw` encode (CPU): glyph outlines for 10,000–28,000 glyphs and the nodes of
   the frames in view, 20–52 ms at 12–30% zoom on a loaded machine. The glyph atlas
   (`--text atlas`) roughly halved encode there in an earlier sweep; node LOD is Task 52's
   subject.

Pass 1 of `--zoom-sweep`, median of three repeats (total = encode + render submit + GPU
wait, ms), two runs each on the same machine with load average 17–20 (other agents
building), so absolute values are high and noisy; compare columns, not with gate 4:

| Zoom | Frames / layers / glyphs | 512 px (before): first, repeat | 2048 px (after): first, repeat |
| --- | --- | --- | --- |
| 1.17% (Fit) | 229 / 11,857 / 0 | 56–92, 45–73 | 100–109, 66–77 |
| 5.9% | 48 / 2,377 / 1,263 | 137–178, 53–61 | 29–35, 28–33 |
| 9.5% | 32 / 1,541 / 3,335 | 393–410, 89–96 | 29–36, 26–46 |
| 12.7% | 30 / 955 / 21,915 | 87–98, 85–103 | 60–63, 53–65 |
| 22.4% | 8 / 372 / 17,306 | 69–86, 61–71 | 45–59, 51–64 |
| 43.7% | 3 / 80 / 2,635 | 33–41, 35–36 | 18–20, 19 |
| 103% | 2 / 19 / 354 | 19–21, 12–21 | 10, 10 |

Band 5–45% (23 steps): mean repeat 67–72 → 37–44 ms, worst first draw 393–410 → 76–84
ms, steps over 33 ms 23 → 11–16. At Fit the 2048 px pages cost the same to about 10 ms
more render submit in these noisy runs (a 512 px renderer that has once zoomed in has
grown its pages and pays the same there). In the window (`--auto-zoom --frame-log`, 3%
steps, 203 frames; the window was on another Space, so the surface was occluded and these
are CPU times only): 5–45% mean frame interval 19.2 → 11.5 ms (render submit 9.5 → 2.1
ms), frames over 33 ms 1 → 0; board texture reallocations stayed at 3 (the initial 1 × 1
target and two canvas sizes while the first layout settled), so the board texture is not a
cause. Memory cost, computed: an Rgba8 layer page is 16 MiB at 2048 × 2048 against 1 MiB
at 512 × 512; with a page in each of the two parity pools, plus the scratch texture when
a frame needs it, that is about 32–48 MiB of GPU memory from the first layered frame
(more if a frame needs more pages). 512 px pages grow to similar sizes after a deep zoom
anyway (toward the 2880 × 1800 canvas, about 20 MiB a page). Peak RSS was not a usable
measure (568 MB at 512 px, 458 MB at 2048 px in single runs). Parity is unchanged (same
diff numbers as gate 1). Evidence logs stay outside the repository.

##### Strips on several threads (app, 2026-12-25)

A sampling profile of the UI thread at 16% (about 23,500 glyphs in view) had 80% of the board's time
in strip generation: 34% strips, 20% tiles, 16% flattening and 10% sorting. Another 9% was
scheduling and submitting, and the rest the tree walk, glyph lookups and recording. At 100% strip
generation had 46%, as much as submitting. The mechanism is described under "How it is built". With
it the UI thread's time at 16% is 45% strips (its share of them), 12% joining, 10% tree walk and 32%
submitting; at 100% it is 76% submitting, most of that encoding the Metal passes.

Before and after, on the UI thread: encoding and submitting one zoom step of `pan_bench` (60 screens,
7,600 nodes, 3840 × 2160, 60 Hz, offscreen, M5) in ms, p50 and p95 of 360 steps in six runs of each
version in turns, load average 5–14 from other builds. The system moves the UI thread between fast and
slow cores as it likes, which changes everything by a factor of two and more, so a temporary probe
told the steps apart by the core they ran on:

| Zoom | Fast core, before | after | Slow core, before | after |
| --- | --- | --- | --- | --- |
| Fit | 7.6, 18.1 | 3.8, 6.3 | 17.6, 19.2 | 6.5, 7.7 |
| 13% | 6.6, 14.8 | 3.1, 4.9 | 14.3, 16.6 | 4.6, 5.4 |
| 16% | 11.1, 25.4 | 4.3, 7.6 | 24.0, 35.1 | 7.6, 8.2 |
| 20% | 9.6, 23.6 | 3.7, 6.8 | 24.7, 30.4 | 6.8, 7.8 |
| 50% | 6.1, 15.4 | 3.3, 6.6 | 15.9, 32.3 | 7.1, 7.4 |
| 100% | 4.1, 8.6 | 3.0, 5.4 | 9.7, 10.8 | 6.0, 6.5 |
| Fit to 100% and back | 7.5, 17.0 | 3.9, 7.1 | 15.6, 24.8 | 6.0, 8.0 |

Whole frames with the shell and the wait for the GPU, on any core:

| Zoom | Before | After | Over 16.7 ms |
| --- | --- | --- | --- |
| Fit | 19.9, 29.7 | 14.6, 19.3 | 65 → 24% |
| 13% | 17.1, 25.8 | 12.6, 16.5 | 53 → 5% |
| 16% | 22.9, 39.7 | 14.7, 19.2 | 74 → 19% |
| 20% | 16.6, 39.5 | 13.8, 18.0 | 49 → 13% |
| 50% | 21.2, 37.5 | 18.0, 23.5 | 61 → 61% |
| 100% | 16.3, 27.2 | 17.6, 23.0 | 45 → 63% |
| Fit to 100% and back | 19.2, 31.0 | 16.1, 23.4 | 66 → 44% |

- From 50% on the GPU decides, and what the CPU saves does not all arrive: with frames on a 60 Hz beat
  the GPU takes longer for the same commands when it gets them earlier (at 50%: 9.1 → 11.4 ms, the
  frame 15.7 → 15.6 ms). Without the beat it does not (8.2 → 8.1 ms, the frame 14.2 → 11.7 ms). The
  likely reason is that the system lowers its clock when there is time left. So the wait for the GPU
  at 60 Hz is no measure of its work.
- 10 and 240 screens gain as much: at 16% 13.6 → 4.2 ms and 21.1 → 4.3 ms at p50 on fast cores.
  Panning costs what it did.
- **Five threads.** At 16%, in turns within one process (p50, p95): three 9.7, 11.6 ms; four 8.5,
  11.0; five 8.1, 11.0; six 8.2, 11.0; seven 8.0, 10.6 (UI thread mostly on slow cores). Slow cores
  do not hold the frame up: with three to eight threads the UI thread waited at most 0.15 ms for
  the last batches.
- The threads keep about 35 MB of buffers after the fullest view of this board.
- Pixels: 204 pictures of the boards with 10, 60 and 240 screens at 17 zooms are the same, bit by bit,
  as those of the published `vello_gpu` (the middle 1800 × 1600 pixels, which the shell does not cover).

The two sections above were measured apart. Together they first cost the UI thread 8.2 ms at fit
instead of 2.9: drawing without layers opens a clip for every part it cuts, each clip ended a batch,
and each batch woke a thread. That was 35% of the time, and generating the clips' own strips on the UI
thread 18%. Now a clip belongs to the paths it cuts, and up to four batches wait before a thread is
woken. UI thread in ms, p50 on a fast and on a slow core, 360 steps of each version in turns
(60 screens, load average 5 to 20; with 240 screens fit went from 3.2, 5.7 to 2.0, 4.4):

| Zoom | Threads alone | With fewer layers, merged | Now |
| --- | --- | --- | --- |
| Fit | 2.9, 6.3 | 8.2, 13.0 | 3.0, 5.4 |
| 5% | 0.8, 1.6 | 0.7, 2.6 | 0.8, 1.4 |
| 7% | 4.5, 6.5 | 8.3, 13.1 | 3.1, 5.5 |
| 16% | 4.5, 6.5 | 3.5, 6.0 | 3.6, 5.3 |

`pan_bench -- --threads 0,5` repeats the comparison of thread counts.

### Dependencies added by the spike

Checked against `docs/REJECTED-APPROACHES.md`: none is listed there; `vello_gpu` is used
for a window, not for export (see above).

| Crate | Version | License | Use |
| --- | --- | --- | --- |
| `egui`, `egui-winit` (`accesskit`, `clipboard`, `wayland`, `x11`), `egui-wgpu` | =0.37.0 | MIT OR Apache-2.0 | UI, winit input, wgpu painting |
| `winit` | =0.30.13 | Apache-2.0 | Window and event loop |
| `wgpu` (`metal`, `vulkan`, `dx12`, `wgsl`) | =30.0.2 | MIT OR Apache-2.0 | Shared device (already a workspace pin) |
| `vello_gpu` (`wgpu`, `text`) | =0.4.0 | Apache-2.0 OR MIT | Already used by the browser engine; a fork since 2026-12-25 ([fagent-vello](https://github.com/lucifer0x2/fagent-vello)) |
| `vello_cpu` | =0.4.0 | Apache-2.0 OR MIT | Parity reference (already used) |
| `tray-icon` (+ `muda` 0.22.0) | =0.27.0 | MIT OR Apache-2.0 | Tray/menu-bar icon and menu |
| `directories` | =6.0.0 | MIT OR Apache-2.0 | Config dir (pulls `option-ext`, MPL-2.0) |
| `pollster` | =1.0.3 | MIT OR Apache-2.0 | Blocking adapter/device requests |
| `objc2` / `objc2-app-kit` (macOS only) | =0.6.5 / =0.3.2 | MIT / Zlib OR Apache-2.0 OR MIT | Activation policy |
| `png`, `sha2`, `serde`, `serde_json` | workspace pins | MIT OR Apache-2.0 | Evidence images, fixture |

Added by the app: `keyring` =4.2.0 (MIT OR Apache-2.0; OS keychain), and `reqwest`,
`async-stream`, `futures-util` and `tokio`, which `fagent-server` already uses. Single instance
needs no crate: `File::try_lock` and a Unix socket from the standard library.

Cost of egui in the tree: `epaint` brings its own text stack (`harfrust` 0.12,
`skrifa` 0.44, `vello_cpu` 0.2 for glyph rasterizing) beside ours (`harfrust` 0.15,
`vello_cpu` 0.4), plus two `objc2` majors through `winit` 0.30 and `accesskit_macos`.
egui 0.37 bundles no font by default; the spike gives it the repository's Noto Sans
(see "UI text"), never a system font.

### Manual checks of the spike (macOS)

1. Unlock the screen, then run `target/release/desktop-shell` with
   `FAGENT_DESKTOP_CONFIG_DIR` set to a temporary directory and wait for the window.
2. IME: select an enabled Vietnamese Telex input source (Apple's marks text while composing; some third-party input methods commit without marked text, which the panel also shows), click the
   "Text field (IME)" field and type `tieesng Vieetj`. While composing, the field shows
   underlined marked text and the "IME events" panel lists `preedit …` lines; after each
   word, a `commit "tiếng"` / `commit "Việt"` line appears and the code points beside the
   field read `U+0074 U+0069 U+1EBF U+006E U+0067 …` (precomposed).
3. Tray: close the window with the red button; the Dock icon disappears and the process
   keeps running (`event hidden` in the output). Pick "Open window" from the menu-bar ring
   icon: the same tab and camera come back. Pick "Quit FAgent spike": the process exits
   and `spike-session.json` appears in the config directory.
4. UI text and zoom: every label, the IME field (with Vietnamese text) and the bottom bar
   read as text, not boxes. Pinch-zoom from Fit to about 50% on the large board with the
   window in front: the 5–45% band should no longer hitch on first reach; start with
   `--frame-log` to see per-frame times, and with `--layer-texture-min 512` to compare
   with the `vello_gpu` default.
