//! FAgent in an agent, from the press on the settings page to the agent's first call: the real
//! backend and MCP server, with stand-ins for the programs in a home folder of their own.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    agents::{Agent, Agents, Limits, Machine, Place, Press, Step},
    core::Core,
    settings::{Draft, Settings},
    ui::{Action, Section},
};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, time::Duration};
use support::{
    app::{on, App},
    fake_agents as fake, free_port, Mcp,
};

const CLAUDE: Place = Place {
    agent: Agent::Claude,
    folder: None,
};
const CODEX: Place = Place {
    agent: Agent::Codex,
    folder: None,
};

struct Desk {
    dir: tempfile::TempDir,
    app: App,
}

impl Desk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let shell = fake::home(&home, &["claude", "codex"]);
        let limits = Limits {
            shell: Duration::from_secs(20),
            command: Duration::from_secs(20),
        };
        let machine = Machine::new(home, shell, Vec::new(), limits);
        let mut app = App::launch(
            &dir.path().join("config"),
            on(&dir.path().join("data")),
            vec![],
        );
        app.core = app.core.with_agents(Agents::new(machine));
        app.core.settings.mcp.port = free_port();
        app.until("the database is open", Core::is_local);
        Self { dir, app }
    }

    fn open_page(&mut self) {
        self.app.core.show_settings(Section::Agents);
        self.app.until("the agents are found", |core| {
            core.agents().seen().is_some() && !core.agents().is_looking()
        });
    }

    fn press(&mut self, press: Press) {
        self.app.core.act(Action::Agents(press), None);
    }

    /// Waits until nothing is on its way there, and returns what was said.
    fn done(&mut self, place: &Place) -> Step {
        self.app.until("it is done", |core| {
            let step = core.agents().step(place);
            step.is_some_and(|step| !matches!(step, Step::Working(_)))
        });
        self.app.core.agents().step(place).unwrap().clone()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("home").join(name)
    }

    /// The address that Claude Code would read.
    fn address(&self) -> String {
        let text = fs::read_to_string(self.file(".claude.json")).unwrap();
        let file: Value = serde_json::from_str(&text).unwrap();
        let entry = &file["mcpServers"]["fagent"];
        assert_eq!(entry["type"], "http", "{file}");
        entry["url"].as_str().unwrap().to_owned()
    }
}

#[test]
fn one_press_turns_mcp_on_and_an_agent_finds_fagent_at_what_was_installed() {
    let mut desk = Desk::new();
    desk.open_page();
    desk.press(Press::Install(CLAUDE));
    assert!(matches!(desk.done(&CLAUDE), Step::Done(_)));
    assert!(desk.app.core.settings.mcp.enabled && desk.app.core.ui.settings.is_some());
    let saved = Settings::load(&desk.dir.path().join("config")).unwrap();
    assert!(saved.mcp.enabled, "it is on after the next launch, too");

    // What an agent does with the entry.
    let address = desk.address();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (tools, selection) = runtime.block_on(async {
        let agent = Mcp::at(&address).await;
        let selection = agent.call("get_selection", json!({})).await;
        (agent.tools().await, selection)
    });
    for tool in ["get_design_context", "apply_batch", "get_selection"] {
        assert!(tools.iter().any(|name| name == tool), "{tool}: {tools:?}");
    }
    assert_eq!(selection["nodeId"], Value::Null);

    // Another port: the entry is one with another address then, until it is updated.
    let mut moved = desk.app.core.settings.clone();
    moved.mcp.port = free_port();
    let port = moved.mcp.port;
    let draft = Box::new(Draft::new(moved));
    desk.app
        .core
        .act(Action::Apply { draft, login: None }, None);
    desk.app
        .until("the port has changed", |core| core.ui.settings.is_none());
    desk.open_page();
    desk.press(Press::Install(CLAUDE));
    assert!(matches!(desk.done(&CLAUDE), Step::Done(_)));
    assert_eq!(desk.address(), format!("http://127.0.0.1:{port}/mcp"));
    runtime.block_on(Mcp::at(&desk.address()));

    desk.press(Press::Remove(CLAUDE));
    assert!(matches!(desk.done(&CLAUDE), Step::Done(_)));
    let text = fs::read_to_string(desk.file(".claude.json")).unwrap();
    assert!(!text.contains("fagent"), "{text}");
    desk.app.core.quit();
}

/// Between the removal of an old entry and the new one, the user has neither.
#[test]
fn an_app_that_quits_ends_the_change_it_has_begun() {
    let mut desk = Desk::new();
    desk.app.core.toggle_mcp();
    desk.app
        .until("MCP is on", |core| core.status.listener.is_some());
    fs::create_dir_all(desk.file(".codex")).unwrap();
    let old = fake::codex_file(Some("url = \"http://127.0.0.1:1/mcp\""));
    fs::write(desk.file(".codex/config.toml"), old).unwrap();
    fs::write(desk.file("codex-add-is-slow"), "").unwrap();
    desk.open_page();
    desk.press(Press::Install(CODEX));
    desk.app.core.quit();
    let text = fs::read_to_string(desk.file(".codex/config.toml")).unwrap();
    let port = desk.app.core.settings.mcp.port;
    assert!(
        text.contains(&format!("http://127.0.0.1:{port}/mcp")),
        "{text}"
    );
}
