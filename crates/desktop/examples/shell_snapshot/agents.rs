//! Shots of the "Agents" card in every state, over stand-ins for the programs in a home folder of
//! their own. No agent of the user's is looked at.
use crate::{
    fake_agents as fake,
    window::{listed, Window, SMALLEST},
};
use fagent_desktop::{
    agents::{Agents, Limits, Machine, Step},
    core::Core,
    service::Status,
    settings::{Mode, Settings},
    ui::Section,
};
use std::path::{Path, PathBuf};

pub const SHOTS: &[&str] = &[
    "agents",
    "agents-mcp-off",
    "agents-mcp-off-other",
    "agents-unsure",
    "agents-looking",
    "agents-working",
    "agents-installed",
    "agents-removed",
    "agents-other",
    "agents-off",
    "agents-question",
    "agents-no-command",
    "agents-no-command-installed",
    "agents-unreadable",
    "agents-failed",
    "agents-typed",
    "agents-external",
    "agents-viewer",
    "agents-unreached",
    "agents-small",
];

const PORT: u16 = 3847;
const HERE: &str = "http://127.0.0.1:3847/mcp";
const OTHER: &str = r#"{"type":"http","url":"http://127.0.0.1:4000/mcp"}"#;
const OTHERS: &str = "url = \"http://127.0.0.1:4000/mcp\"\nenabled_tools = [\"get_outline\"]\n\
                      startup_timeout_sec = 20";

/// A home folder, its config files, and the app that looks at it.
struct Desk {
    dir: PathBuf,
    settings: Settings,
    programs: &'static [&'static str],
}

impl Desk {
    fn new(dir: &Path, name: &str) -> Self {
        let dir = dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self {
            settings: Settings {
                data_root: Some(dir.join("data")),
                ..Settings::default()
            },
            dir,
            programs: &["claude", "codex"],
        }
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn write(&self, file: &str, text: &str) {
        let file = self.home().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn claude(&self, entry: &str) {
        self.write(".claude.json", &fake::claude_file(Some(entry)));
    }

    fn codex(&self, lines: &str) {
        self.write(".codex/config.toml", &fake::codex_file(Some(lines)));
    }

    /// The settings page, as if the MCP server ran unless `is_off`: no port is opened.
    fn open(&self, is_off: bool) -> Window {
        let shell = fake::home(&self.home(), self.programs);
        let machine = Machine::new(self.home(), shell, Vec::new(), Limits::default());
        let window = Window::open(&self.dir.join("config"), self.settings.clone());
        let mut window = window.with_agents(Agents::new(machine));
        window.until("the database opens", listed);
        if !is_off {
            window.core.settings.mcp.enabled = true;
            window.core.status.listener = Some(format!("http://127.0.0.1:{PORT}"));
        }
        window.core.show_settings(Section::Connection);
        window
    }

    fn looked(&self) -> Window {
        let mut window = self.open(false);
        window.until("the agents are found", looked);
        window
    }
}

fn looked(core: &Core) -> bool {
    core.agents().seen().is_some() && !core.agents().is_looking()
}

/// Nothing is on its way.
fn done(core: &Core) -> bool {
    let rows = core.agents().seen().map(|seen| &seen.rows[..]);
    let mut steps = rows.unwrap_or_default().iter();
    steps.all(|row| !matches!(core.agents().step(&row.place), Some(Step::Working(_))))
}

pub fn shots(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let desk = |name: &str| wanted(name).then(|| Desk::new(dir, name));
    let shoot = |mut window: Window, name: &str| {
        window.save(path(name));
        window.core.quit();
    };
    if let Some(desk) = desk("agents") {
        shoot(desk.looked(), "agents");
    }
    if let Some(desk) = desk("agents-mcp-off") {
        let mut window = desk.open(true);
        window.until("the agents are found", looked);
        shoot(window, "agents-mcp-off");
    }
    if let Some(desk) = desk("agents-mcp-off-other") {
        desk.claude(OTHER);
        desk.codex(&format!("url = \"{HERE}\""));
        let mut window = desk.open(true);
        window.until("the agents are found", looked);
        shoot(window, "agents-mcp-off-other");
    }
    if let Some(desk) = desk("agents-unsure") {
        desk.write("shell-interactive-hangs", "");
        shoot(desk.looked(), "agents-unsure");
    }
    if let Some(desk) = desk("agents-looking") {
        let mut window = desk.open(false);
        window.save_first(true, path("agents-looking"));
        window.core.quit();
    }
    if let Some(desk) = desk("agents-working") {
        let mut window = desk.looked();
        desk.write("codex-add-is-slow", "");
        window.press("Install: Claude Code");
        window.press("Install: Codex");
        for _ in 0..12 {
            window.frame();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        window.save_first(true, path("agents-working"));
        window.until("it is done", done);
        window.core.quit();
    }
    if let Some(desk) = desk("agents-installed") {
        desk.codex(&format!("url = \"{HERE}\""));
        let mut window = desk.looked();
        window.press("Install: Claude Code");
        window.until("it is done", done);
        shoot(window, "agents-installed");
    }
    if let Some(desk) = desk("agents-removed") {
        desk.codex(&format!("url = \"{HERE}\""));
        let mut window = desk.looked();
        window.press("Remove: Codex");
        window.until("it is done", done);
        shoot(window, "agents-removed");
    }
    if let Some(mut desk) = desk("agents-other") {
        desk.claude(OTHER);
        desk.settings.agents.claude.folders = vec![desk.home().join("work")];
        let here = format!(r#"{{"type":"http","url":"{HERE}"}}"#);
        desk.write("work/.claude.json", &fake::claude_file(Some(&here)));
        desk.codex("command = \"/opt/bin/npx\"\nargs = [\"mcp-remote\"]");
        shoot(desk.looked(), "agents-other");
    }
    if let Some(desk) = desk("agents-off") {
        desk.codex(&format!("url = \"{HERE}\"\nenabled = false"));
        shoot(desk.looked(), "agents-off");
    }
    if let Some(desk) = desk("agents-question") {
        desk.codex(OTHERS);
        let mut window = desk.looked();
        window.press("Update: Codex");
        window.until("it asks", done);
        shoot(window, "agents-question");
    }
    if let Some(mut desk) = desk("agents-no-command") {
        desk.programs = &[];
        shoot(desk.looked(), "agents-no-command");
    }
    if let Some(mut desk) = desk("agents-no-command-installed") {
        desk.programs = &[];
        desk.claude(OTHER);
        desk.codex(&format!("url = \"{HERE}\""));
        shoot(desk.looked(), "agents-no-command-installed");
    }
    if let Some(desk) = desk("agents-unreadable") {
        desk.write(".claude.json", "{\n\"mcpServers\": {\n");
        desk.write(".codex/config.toml", "model = \"m\"\nport = \n");
        shoot(desk.looked(), "agents-unreadable");
    }
    if let Some(desk) = desk("agents-failed") {
        desk.claude(OTHER);
        desk.write("claude-add-fails", "");
        desk.write("codex-add-lies", "");
        let mut window = desk.looked();
        window.press("Update: Claude Code");
        window.press("Install: Codex");
        window.until("it is done", done);
        shoot(window, "agents-failed");
    }
    if let Some(desk) = desk("agents-typed") {
        desk.codex(&format!("url = \"{HERE}\""));
        let mut window = desk.looked();
        // Another port, typed into its field and not applied.
        window.press("Port");
        window.events.push(egui::Event::Text("9".into()));
        shoot(window, "agents-typed");
    }
    for (name, mode, is_read_only) in [
        ("agents-external", "External 127.0.0.1:4100", false),
        ("agents-viewer", "External 127.0.0.1:4100", true),
        ("agents-unreached", "Not connected", false),
    ] {
        let Some(desk) = desk(name) else { continue };
        desk.codex(&format!("url = \"{HERE}\""));
        let mut window = desk.open(false);
        window.core.ui.settings = None;
        window.core.settings.mode = Mode::External;
        window.core.settings.external_url = "http://127.0.0.1:4100".into();
        window.core.status = Status {
            mode: mode.into(),
            is_read_only,
            ..Status::default()
        };
        window.core.show_settings(Section::Agents);
        window.until("the agents are found", looked);
        shoot(window, name);
    }
    if let Some(desk) = desk("agents-small") {
        desk.codex(OTHERS);
        let mut window = desk.looked();
        window.resize(SMALLEST);
        window.scroll_to(Section::Agents);
        window.settle();
        window.press("Update: Codex");
        window.until("it asks", done);
        shoot(window, "agents-small");
    }
}
