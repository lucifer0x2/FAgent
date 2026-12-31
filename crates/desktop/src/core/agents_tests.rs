//! What a press on the "Agents" card starts, with MCP on and off, and what is kept. No backend
//! runs: the tests carry its tasks out themselves, over stand-ins for the programs.
use super::{tests::App, *};
use crate::{
    agents::{fake_agents as fake, Agent, Limits, Machine, Place, Press, Step},
    settings::Draft,
    ui::Section,
};
use fagent_server::embed::PortStatus;

const CODEX: Place = Place {
    agent: Agent::Codex,
    folder: None,
};

impl App {
    /// With the programs in a home folder of its own, and the page open.
    fn with_agents() -> Self {
        let mut app = Self::new(&[]);
        let home = app.dir.path().join("home");
        let shell = fake::home(&home, &["claude", "codex"]);
        let limits = Limits {
            shell: Duration::from_secs(20),
            command: Duration::from_secs(20),
        };
        let machine = Machine::new(home, shell, Vec::new(), limits);
        app.core.agents = Agents::new(machine);
        // The launch has had its answer.
        app.core.asked.clear();
        app.core.show_settings(Section::Connection);
        app.work();
        app
    }

    /// The agents' tasks that were sent, one after the other, and how many. Returns what else
    /// was sent as well.
    fn work(&mut self) -> (usize, Vec<Command>) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (mut tasks, mut rest) = (0, Vec::new());
        while let Ok(command) = self.commands.try_recv() {
            match command {
                Command::Agents(task) => {
                    let answer = runtime.block_on(task.run());
                    self.core.receive(Message::Agents(answer), None);
                    tasks += 1;
                }
                command => rest.push(command),
            }
        }
        (tasks, rest)
    }

    fn press(&mut self, press: Press) {
        self.core.act(Action::Agents(press), None);
    }

    fn step(&self) -> Option<&Step> {
        self.core.agents().step(&CODEX)
    }

    fn config(&self) -> String {
        let file = self.dir.path().join("home/.codex/config.toml");
        std::fs::read_to_string(file).unwrap_or_default()
    }

    /// The answer to an Apply that ran `settings`.
    fn applied(&mut self, settings: Settings) {
        let listener = format!("http://127.0.0.1:{}", settings.mcp.port);
        let status = Status {
            mode: "Local".into(),
            listener: settings.mcp.enabled.then_some(listener),
            ..Status::default()
        };
        let message = Message::Applied {
            result: Ok(Applied::Restarted),
            status,
            saved: Some(Box::new(settings)),
        };
        self.core.receive(message, None);
    }
}

fn applies(commands: Vec<Command>) -> Vec<Draft> {
    let drafts = commands.into_iter().filter_map(|command| match command {
        Command::Apply(draft) => Some(*draft),
        _ => None,
    });
    drafts.collect()
}

#[test]
fn with_mcp_on_a_press_changes_the_agent_and_nothing_else() {
    let mut app = App::with_agents();
    app.core.status.listener = Some("http://127.0.0.1:4100".into());
    let before = app.core.settings.clone();
    app.press(Press::Install(CODEX));
    assert_eq!(app.step(), Some(&Step::Working("Installing…")));
    // A second press while it works is none.
    app.press(Press::Install(CODEX));
    app.press(Press::Remove(CODEX));
    let (tasks, rest) = app.work();
    assert_eq!((tasks, applies(rest).len()), (1, 0));
    assert_eq!(
        app.config(),
        "[mcp_servers.fagent]\nurl = \"http://127.0.0.1:4100/mcp\"\n"
    );
    let done = "Done. Restart Codex’s session to see FAgent.";
    assert_eq!(app.step(), Some(&Step::Done(done.into())));
    assert_eq!(app.core.settings, before);
    assert!(app.core.ui.notices.is_empty(), "the page says it");
    // What was said goes with the page.
    app.core.ui.settings = None;
    app.core.show_settings(Section::Connection);
    assert_eq!(app.step(), None);
}

#[test]
fn turning_mcp_on_takes_the_saved_settings_and_leaves_what_is_typed() {
    let mut app = App::with_agents();
    let form = app.core.ui.settings.as_mut().unwrap();
    form.choose_folder(std::path::Path::new("/srv/typed"));
    app.press(Press::Install(CODEX));
    assert_eq!(app.step(), Some(&Step::Working("Turning on MCP…")));
    let (tasks, rest) = app.work();
    let [draft] = &applies(rest)[..] else {
        panic!("one Apply");
    };
    assert_eq!(tasks, 0, "not before MCP is on");
    let mut expected = app.core.settings.clone();
    expected.mcp.enabled = true;
    assert_eq!(draft.settings, expected, "nothing that was typed");
    app.applied(draft.settings.clone());
    assert_eq!(app.step(), Some(&Step::Working("Installing…")));
    assert_eq!(app.work().0, 1);
    assert!(app.config().contains("http://127.0.0.1:3847/mcp"));

    // The page is still there, with the folder, and knows that MCP is on.
    let saved = app.core.settings.clone();
    let form = app.core.ui.settings.as_ref().expect("the page stays open");
    let typed = form.typed(&saved);
    assert_eq!(typed.data_root.as_deref(), Some("/srv/typed".as_ref()));
    assert!(typed.mcp.enabled);
}

#[test]
fn an_agent_is_not_touched_when_mcp_cannot_be_turned_on() {
    let mut app = App::with_agents();
    app.press(Press::Install(CODEX));
    app.work();
    let error = ApplyError::Port {
        port: 3847,
        status: PortStatus::InUse { fagent: None },
    };
    let failed = |error| Message::Applied {
        result: Err(error),
        status: Status::default(),
        saved: None,
    };
    app.core.receive(failed(error.clone()), None);
    let reason = "MCP could not be turned on, so nothing was installed: Port 3847 is in use by \
                  another process";
    assert_eq!(app.step(), Some(&Step::Failed(reason.into())));
    assert_eq!((app.work().0, app.config()), (0, String::new()));
    let saved = app.core.settings.clone();
    let form = app.core.ui.settings.as_ref().unwrap();
    assert!(!form.typed(&saved).mcp.enabled, "the switch goes back");
    assert!(app.core.ui.notices.is_empty(), "the card says it");

    // With the page closed meanwhile, a message does.
    app.press(Press::Install(CODEX));
    app.core.ui.settings = None;
    app.core.receive(failed(error), None);
    let notices: Vec<_> = app
        .core
        .ui
        .notices
        .iter()
        .map(|n| n.text.as_str())
        .collect();
    assert_eq!(notices, [reason]);
}

#[test]
fn nothing_is_installed_for_a_server_that_was_not_reached() {
    let mut app = App::with_agents();
    app.core.settings.mode = Mode::External;
    app.core.settings.external_url = "https://viewer.example.com".into();
    app.core.status = Status::default();
    app.press(Press::Install(CODEX));
    assert!(
        matches!(app.step(), Some(Step::Failed(_))),
        "{:?}",
        app.step()
    );
    assert_eq!((app.work().0, app.config()), (0, String::new()));
    app.core.status.mode = "External viewer.example.com".into();
    app.press(Press::Install(CODEX));
    assert_eq!(app.work().0, 1);
    assert!(app.config().contains("https://viewer.example.com/mcp"));
}

#[test]
fn a_change_that_ends_after_the_page_closed_is_told_in_a_message() {
    let mut app = App::with_agents();
    app.core.status.listener = Some("http://127.0.0.1:4100".into());
    app.press(Press::Install(CODEX));
    app.core.ui.settings = None;
    app.work();
    let notices: Vec<_> = app
        .core
        .ui
        .notices
        .iter()
        .map(|n| n.text.as_str())
        .collect();
    let expected = "FAgent is installed in Codex. Restart Codex’s session to see FAgent.";
    assert_eq!(notices, [expected]);
}

#[test]
fn a_question_is_answered_by_a_press_and_a_no_changes_nothing() {
    let mut app = App::with_agents();
    app.core.status.listener = Some("http://127.0.0.1:4100".into());
    let old = fake::codex_file(Some(
        "url = \"http://127.0.0.1:1/mcp\"\ntool_timeout_sec = 9",
    ));
    let folder = app.dir.path().join("home/.codex");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("config.toml"), &old).unwrap();
    app.press(Press::Check);
    app.work();
    app.press(Press::Install(CODEX));
    assert_eq!(app.step(), Some(&Step::Working("Updating…")));
    app.work();
    let asks = Step::Asks(vec!["tool_timeout_sec".into()]);
    assert_eq!(app.step(), Some(&asks));
    app.press(Press::Decline(CODEX));
    assert_eq!(app.step(), None);
    assert_eq!(app.work().0, 0);
    // So does a look at everything anew.
    app.press(Press::Install(CODEX));
    app.work();
    assert_eq!(app.step(), Some(&asks));
    app.press(Press::Check);
    assert_eq!(app.step(), None);
    app.work();
    assert_eq!((app.work().0, app.config()), (0, old));
    app.press(Press::Install(CODEX));
    app.work();
    // It waits also while the page is closed.
    app.core.ui.settings = None;
    app.core.show_settings(Section::Connection);
    assert_eq!(app.step(), Some(&asks));
    app.press(Press::Agree(CODEX));
    app.work();
    assert!(matches!(app.step(), Some(Step::Done(_))));
    assert!(app
        .config()
        .ends_with("[mcp_servers.fagent]\nurl = \"http://127.0.0.1:4100/mcp\"\n"));
}

#[test]
fn a_folder_that_is_added_is_saved_at_once_and_outlives_an_apply() {
    let mut app = App::with_agents();
    let work = app.dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let folder = |app: &mut App, path: &std::path::Path| {
        let pick = Pick::AgentFolder(Agent::Claude);
        app.core.picked(pick, Some(path.to_owned()));
        app.work();
        let seen = app.core.agents().seen().unwrap();
        seen.rows
            .iter()
            .map(|row| row.file.clone())
            .collect::<Vec<_>>()
    };
    let home = app.dir.path().join("home");
    let listed = [
        home.join(".claude.json"),
        work.join(".claude.json"),
        home.join(".codex/config.toml"),
    ];
    assert_eq!(folder(&mut app, &work), listed);
    // The same again, and the one it uses by itself, are there already.
    assert_eq!(folder(&mut app, &work), listed);
    assert_eq!(folder(&mut app, &home), listed);
    let program = home.join("bin/codex");
    app.core
        .picked(Pick::AgentProgram(Agent::Codex), Some(program.clone()));
    let file = Settings::load(app.dir.path()).unwrap();
    assert_eq!(file.agents.claude.folders, std::slice::from_ref(&work));
    assert_eq!(file.agents.codex.program, Some(program));

    // An Apply that was sent before the change does not undo it.
    app.core.apply(Settings {
        restore_session: false,
        ..app.core.settings.clone()
    });
    let place = Place {
        agent: Agent::Claude,
        folder: Some(work),
    };
    let (_, rest) = app.work();
    let sent = applies(rest).remove(0).settings;
    app.press(Press::Forget(place));
    app.applied(sent);
    let file = Settings::load(app.dir.path()).unwrap();
    assert!(file.agents.claude.folders.is_empty() && !file.restore_session);
    app.work();
    assert_eq!(app.core.agents().seen().unwrap().rows.len(), 2);
}

/// The one that the agent uses by itself can be in the list, too: the login shell names another.
#[test]
fn every_folder_that_was_added_can_be_taken_off() {
    let mut app = App::with_agents();
    let home = app.dir.path().join("home");
    let profile = "export CODEX_HOME=\"$HOME/work\"\nexport CLAUDE_CONFIG_DIR=\"$HOME/work\"\n";
    std::fs::write(home.join("profile"), profile).unwrap();
    app.press(Press::Check);
    app.work();
    for (agent, own) in [(Agent::Codex, ".codex"), (Agent::Claude, "")] {
        let pick = Pick::AgentFolder(agent);
        app.core.picked(pick, Some(home.join(own)));
        app.work();
        let rows = &app.core.agents().seen().unwrap().rows;
        let added = rows.iter().find(|row| row.is_added).unwrap();
        let place = added.place.clone();
        assert_eq!((place.agent, &place.folder), (agent, &None));
        app.press(Press::Forget(place));
        app.work();
        let rows = &app.core.agents().seen().unwrap().rows;
        assert!(rows.iter().all(|row| !row.is_added), "{agent:?}");
        assert!(app.core.settings.agents.of(agent).folders.is_empty());
    }
}

/// Codex can take seconds, and everything else on the card goes on meanwhile.
#[test]
fn a_change_that_ends_late_does_not_bring_back_the_list_of_when_it_began() {
    let mut app = App::with_agents();
    app.core.status.listener = Some("http://127.0.0.1:4100".into());
    let work = app.dir.path().join("work");
    let place = Place {
        agent: Agent::Claude,
        folder: Some(work.clone()),
    };
    let late = |app: &mut App, press: Press, meanwhile: &dyn Fn(&mut App)| {
        app.press(press);
        let Ok(Command::Agents(change)) = app.commands.try_recv() else {
            panic!("the change is sent");
        };
        meanwhile(app);
        app.work();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let answer = runtime.block_on(change.run());
        app.core.receive(Message::Agents(answer), None);
        app.work();
        let seen = app.core.agents().seen().unwrap();
        let is_done = matches!(app.step(), Some(Step::Done(_)));
        assert!(is_done && !app.core.agents().is_looking());
        let codex = seen.rows.last().unwrap().entry.clone().unwrap();
        (seen.rows.len(), codex.is_some())
    };
    let add = |app: &mut App| {
        let pick = Pick::AgentFolder(Agent::Claude);
        app.core.picked(pick, Some(work.clone()));
    };
    assert_eq!(late(&mut app, Press::Install(CODEX), &add), (3, true));
    let forget = |app: &mut App| app.press(Press::Forget(place.clone()));
    assert_eq!(late(&mut app, Press::Remove(CODEX), &forget), (2, false));
}

#[test]
fn without_a_machine_the_card_looks_at_nothing() {
    let mut app = App::new(&[]);
    app.core.show_settings(Section::Connection);
    for press in [Press::Check, Press::Install(CODEX), Press::Remove(CODEX)] {
        app.core.status.listener = Some("http://127.0.0.1:4100".into());
        app.press(press);
    }
    assert_eq!(app.work().0, 0);
    assert!(app.core.agents().unavailable_reason().is_some());
}
