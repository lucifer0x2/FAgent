//! The "Agents" card as a user drives it. Nothing is looked for and nothing is changed: the tests
//! say what was found.
use super::tests::Window;
use crate::{
    agents::{Agent, Agents, Answer, Entry, Limits, Machine, Outcome, Place, Press, Row, Seen},
    service::Status,
    settings::{Mode, Settings},
    ui::Action,
};
use egui::{accesskit::Role, Key, Modifiers};

const HERE: &str = "http://127.0.0.1:3847/mcp";
const OTHER: &str = "http://127.0.0.1:4000/mcp";

type Found = Result<Option<Entry>, String>;

fn place(agent: Agent) -> Place {
    let folder = None;
    Place { agent, folder }
}

fn entry(url: &str) -> Found {
    Ok(Some(Entry::new(Some(url), None)))
}

fn found(claude: Found, codex: Found) -> Seen {
    let row = |agent, entry| Row {
        file: place(agent).file("/srv/home".as_ref()),
        place: place(agent),
        entry,
        is_added: false,
    };
    Seen {
        is_sure: true,
        programs: Agent::ALL.into(),
        rows: vec![row(Agent::Claude, claude), row(Agent::Codex, codex)],
    }
}

fn answer(seen: Seen, change: Option<(Place, Outcome)>) -> Answer {
    let choices = Default::default();
    Answer {
        choices,
        seen,
        change,
    }
}

impl Window {
    /// The page while MCP runs on the saved port, over what was found.
    fn with(seen: Seen) -> Self {
        let mut window = Self::open(Settings::default());
        // High enough for all of it in both modes.
        window.size.y = 1200.0;
        window.settings.mcp.enabled = true;
        window.status.listener = Some("http://127.0.0.1:3847".into());
        let machine = Machine::new(
            "/srv/home".into(),
            "/srv/none".into(),
            Vec::new(),
            Limits::default(),
        );
        window.agents = Agents::new(machine);
        window
            .agents
            .receive(answer(seen, None), &Default::default());
        window.settle();
        window
    }

    /// The buttons of the card's folders.
    fn offered(&self) -> Vec<&str> {
        let buttons = self.named.iter().filter(|(role, name, _)| {
            *role == Role::Button && name.contains(": ") && !name.contains("off this list")
        });
        buttons.map(|(_, name, _)| name.as_str()).collect()
    }

    fn says(&self, text: &str) -> bool {
        self.named.iter().any(|(_, name, _)| name.contains(text))
    }

    fn presses(&mut self) -> Vec<Press> {
        let actions = self.actions.drain(..).filter_map(|action| match action {
            Action::Agents(press) => Some(press),
            _ => None,
        });
        actions.collect()
    }
}

#[test]
fn every_state_says_what_it_is_and_offers_what_helps() {
    let turned_off = |url| {
        let mut entry = Entry::new(Some(url), None);
        entry.is_off = true;
        Ok(Some(entry))
    };
    let cases = [
        (entry(HERE), "Installed", vec!["Remove: Codex"]),
        (Ok(None), "Not installed", vec!["Install: Codex"]),
        (
            entry(OTHER),
            "Another address",
            vec!["Update: Codex", "Remove: Codex"],
        ),
        (
            turned_off(HERE),
            "Turned off",
            vec!["Turn on: Codex", "Remove: Codex"],
        ),
        // It would not turn on what is there.
        (
            turned_off(OTHER),
            "Turned off",
            vec!["Update: Codex", "Remove: Codex"],
        ),
        (Err("It is not valid".into()), "Config not readable", vec![]),
    ];
    for (codex, state, offered) in cases {
        let window = Window::with(found(entry(HERE), codex));
        assert!(window.says(state), "{state}");
        assert!(window.says("~/.codex/config.toml"), "{state}: its file");
        let expected = [vec!["Remove: Claude Code"], offered].concat();
        assert_eq!(window.offered(), expected, "{state}");
    }
    // What a change ran into is not hidden behind the state of the file.
    let mut window = Window::with(found(Err("It is not valid".into()), Ok(None)));
    let reason = "claude says no. The old entry may be lost";
    window.agents.fail(&place(Agent::Claude), reason.into());
    window.settle();
    assert!(window.says(reason));
    let mut window = Window::with(Seen {
        programs: Vec::new(),
        ..found(Ok(None), entry(HERE))
    });
    assert!(window.says("No command found"));
    assert_eq!(window.offered(), ["Copy command: Claude Code"]);
    window.click("Copy command: Claude Code");
    let [Action::Copy(command)] = &window.actions[..] else {
        panic!("it is copied");
    };
    assert_eq!(*command, place(Agent::Claude).by_hand(&here(), false));
}

fn here() -> crate::agents::Address {
    crate::agents::Address::of("http://127.0.0.1:3847").unwrap()
}

#[test]
fn a_press_is_for_its_own_folder_and_has_nothing_to_do_with_apply() {
    let mut window = Window::with(found(Ok(None), entry(OTHER)));
    window.click("Install: Claude Code");
    window.click("Update: Codex");
    window.click("Remove: Codex");
    let (claude, codex) = (place(Agent::Claude), place(Agent::Codex));
    let expected = [
        Press::Install(claude),
        Press::Install(codex.clone()),
        Press::Remove(codex),
    ];
    assert_eq!(window.presses(), expected);
    window.click("Cancel");
    assert!(
        window.actions.is_empty(),
        "nothing is taken back or applied"
    );
}

#[test]
fn a_folder_that_is_only_a_guess_is_called_one() {
    let mut window = Window::with(found(Ok(None), entry(HERE)));
    let doubt = "your sessions may use another config folder";
    assert!(!window.says(doubt));
    let seen = Seen {
        is_sure: false,
        ..found(Ok(None), entry(HERE))
    };
    window
        .agents
        .receive(answer(seen, None), &Default::default());
    window.settle();
    assert!(window.says(doubt));
    window.click("Install: Claude Code");
    assert_eq!(window.presses().len(), 1, "it can be the right one");
}

/// The page shows an address that does not run yet: what would be installed is unclear.
#[test]
fn an_address_that_is_typed_has_to_be_applied_first() {
    let mut window = Window::with(found(Ok(None), entry(OTHER)));
    window.form().port = "4001".into();
    window.settle();
    assert!(window.says("You changed the address above"));
    for name in ["Install: Claude Code", "Update: Codex"] {
        window.click(name);
    }
    assert!(window.presses().is_empty());
    window.click("Remove: Codex");
    assert_eq!(window.presses(), [Press::Remove(place(Agent::Codex))]);
    // Everything else on the page can wait.
    window.form().port = "3847".into();
    window.form().data_root = "/srv/other".into();
    window.form().settings.mcp.enabled = false;
    window.settle();
    window.click("Install: Claude Code");
    assert_eq!(window.presses().len(), 1);
    window.form().settings.mode = Mode::External;
    window.settle();
    window.click("Install: Claude Code");
    assert!(window.presses().is_empty());
}

/// Whether it has an MCP server is known once the app is connected.
#[test]
fn a_public_viewer_has_nothing_to_install() {
    let at_viewer = entry("https://viewer.example.com/mcp");
    let mut window = Window::with(found(Ok(None), at_viewer));
    window.settings.mode = Mode::External;
    window.settings.external_url = "https://viewer.example.com".into();
    window.status = Status::default();
    window.form().settings = window.settings.clone();
    window.settle();
    assert!(window.says("not connected to the external server"));
    assert!(window.says("Installed"), "what is there is still known");
    window.click("Install: Claude Code");
    assert!(window.presses().is_empty());
    window.status = Status {
        mode: "External viewer.example.com".into(),
        is_read_only: true,
        ..Status::default()
    };
    window.form().settings = window.settings.clone();
    window.settle();
    assert!(window.says("a public viewer, which has no MCP server"));
    window.click("Install: Claude Code");
    assert!(window.presses().is_empty());
    window.status.is_read_only = false;
    window.settle();
    assert!(window.says("Agents connect to https://viewer.example.com/mcp."));
    window.click("Install: Claude Code");
    assert_eq!(window.presses().len(), 1);
}

#[test]
fn the_second_press_of_a_double_click_is_no_press_on_what_took_the_place() {
    let codex = place(Agent::Codex);
    let mut window = Window::with(found(Ok(None), Ok(None)));
    let at = window.at("Install: Codex");
    window.click("Install: Codex");
    assert_eq!(window.presses().len(), 1);
    // The answer is there at once, and "Remove" stands where "Install" was.
    let done = Some((codex.clone(), Outcome::Installed));
    window.agents.receive(
        answer(found(Ok(None), entry(HERE)), done),
        &Default::default(),
    );
    window.pass(Vec::new());
    window.pass(Vec::new());
    assert!(window.at("Remove: Codex").distance(at) < 30.0);
    window.click_soon("Remove: Codex");
    assert!(window.presses().is_empty());
    window.click("Remove: Codex");
    assert_eq!(window.presses(), [Press::Remove(codex.clone())]);

    // The same for a question that came.
    let mut window = Window::with(found(Ok(None), entry(OTHER)));
    window.click("Update: Codex");
    window.presses();
    let asks = Some((codex.clone(), Outcome::Asks(vec!["headers".into()])));
    window.agents.receive(
        answer(found(Ok(None), entry(OTHER)), asks),
        &Default::default(),
    );
    window.pass(Vec::new());
    window.pass(Vec::new());
    assert!(window.says("removes the entry’s other settings: headers."));
    window.click_soon("Update anyway: Codex");
    assert!(window.presses().is_empty());
    window.click("Update anyway: Codex");
    window.click("Keep it: Codex");
    let expected = [Press::Agree(codex.clone()), Press::Decline(codex)];
    assert_eq!(window.presses(), expected);
}

#[test]
fn the_keyboard_keeps_its_place_and_a_held_key_does_one_thing() {
    let codex = place(Agent::Codex);
    let mut window = Window::with(found(Ok(None), Ok(None)));
    window.tab_to("Install: Codex");
    window.press(Key::Enter, Modifiers::NONE, 3);
    assert_eq!(window.presses(), [Press::Install(codex.clone())]);
    window.agents.work(&codex, "Installing…");
    window.settle_for(5);
    window.press_quickly(Key::Enter);
    assert!(window.presses().is_empty(), "it is being done");
    let done = Some((codex.clone(), Outcome::Installed));
    window.agents.receive(
        answer(found(Ok(None), entry(HERE)), done),
        &Default::default(),
    );
    window.pass(Vec::new());
    window.press_quickly(Key::Enter);
    assert!(
        window.presses().is_empty(),
        "too soon to mean the new button"
    );
    window.settle_for(60);
    assert_eq!(window.focus.as_deref(), Some("Remove: Codex"));
    window.press(Key::Space, Modifiers::NONE, 1);
    assert_eq!(window.presses(), [Press::Remove(codex)]);
}
#[test]
fn the_keyboard_goes_through_the_card_as_it_is_read() {
    let mut seen = found(entry(OTHER), entry(HERE));
    let mut more = seen.rows[0].clone();
    more.place.folder = Some("/srv/home/work".into());
    more.file = more.place.file("/srv/home".as_ref());
    more.is_added = true;
    seen.rows.insert(1, more);
    seen.programs = vec![Agent::Claude];
    let mut window = Window::with(seen);
    window.tab_to("Check the agents again");
    let mut stops = Vec::new();
    while window.focus.as_deref() != Some("SQLite") {
        stops.extend(window.focus.clone());
        window.press(Key::Tab, Modifiers::NONE, 1);
        assert!(stops.len() < 20, "{stops:?}");
    }
    let expected = [
        "Check the agents again",
        "Choose another config folder for Claude Code…",
        "Update: Claude Code",
        "Remove: Claude Code",
        "Update: Claude Code, ~/work/.claude.json",
        "Remove: Claude Code, ~/work/.claude.json",
        "Take off this list: Claude Code, ~/work/.claude.json",
        "Choose another program for Codex…",
        "Choose another config folder for Codex…",
    ];
    assert_eq!(stops, expected);
}
