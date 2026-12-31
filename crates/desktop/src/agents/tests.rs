//! Against stand-ins for the programs, in home folders of their own.
use super::*;
use serde_json::{json, Value};
use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::process::Command;

use fake_agents as fake;

const HERE: &str = "http://127.0.0.1:3847/mcp";

struct Desk {
    _dir: tempfile::TempDir,
    machine: Arc<Machine>,
    choices: Choices,
    runtime: tokio::runtime::Runtime,
}

impl Desk {
    /// With `programs` where only the login shell finds them.
    fn new(programs: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let shell = fake::home(&home, programs);
        let limits = Limits {
            shell: Duration::from_secs(5),
            command: Duration::from_secs(5),
        };
        let usual = vec![home.join("usual")];
        let machine = Arc::new(Machine::new(home, shell, usual, limits));
        Self {
            _dir: dir,
            machine,
            choices: Choices::default(),
            runtime: tokio::runtime::Runtime::new().unwrap(),
        }
    }

    fn both() -> Self {
        Self::new(&["claude", "codex"])
    }

    /// Programs that take longer are stopped. The system looks at a new program before its first
    /// start, which takes a while: that is over then.
    fn limited(mut self, shell: Duration, command: Duration) -> Self {
        for program in ["shell", "bin/claude", "bin/codex"] {
            let mut program = std::process::Command::new(self.home().join(program));
            program
                .env("HOME", self.home())
                .arg("true")
                .output()
                .unwrap();
        }
        for log in ["shell.log", "calls.log"] {
            fs::remove_file(self.home().join(log)).unwrap();
        }
        let home = self.home();
        let limits = Limits { shell, command };
        let usual = vec![home.join("usual")];
        self.machine = Arc::new(Machine::new(
            home.clone(),
            home.join("shell"),
            usual,
            limits,
        ));
        self
    }

    fn home(&self) -> PathBuf {
        self.machine.home().to_owned()
    }

    fn write(&self, file: &str, text: &str) {
        let file = self.home().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn text(&self, file: &str) -> String {
        fs::read_to_string(self.home().join(file)).unwrap_or_default()
    }

    /// The calls of the programs since the last time.
    fn calls(&self) -> Vec<String> {
        let calls = self.text("calls.log");
        let _ = fs::remove_file(self.home().join("calls.log"));
        calls.lines().map(str::to_owned).collect()
    }

    fn run(&self, ask: Ask) -> Answer {
        let task = Task {
            machine: self.machine.clone(),
            choices: self.choices.clone(),
            ask,
        };
        self.runtime.block_on(task.run())
    }

    fn look(&self) -> Seen {
        self.run(Ask::Look { again: false }).seen
    }

    fn install(&self, agent: Agent, agreed: &[&str]) -> Outcome {
        self.install_at(self.main(agent), agreed)
    }

    fn install_at(&self, place: Place, agreed: &[&str]) -> Outcome {
        let ask = Ask::Install {
            place,
            address: here(),
            agreed: agreed.iter().map(|name| (*name).to_owned()).collect(),
        };
        self.run(ask).change.unwrap().1
    }

    fn remove(&self, agent: Agent) -> Outcome {
        let place = self.main(agent);
        self.run(Ask::Remove { place }).change.unwrap().1
    }

    fn main(&self, agent: Agent) -> Place {
        self.machine.place(agent, None)
    }

    /// The entry of the agent's own folder.
    fn entry(&self, agent: Agent) -> Result<Option<Entry>, String> {
        let rows = self.look().rows;
        let row = rows.into_iter().find(|row| row.place.agent == agent);
        row.unwrap().entry
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.text(CLAUDE_FILE)).unwrap()
    }
}

const CLAUDE_FILE: &str = ".claude.json";
const CODEX_FILE: &str = ".codex/config.toml";

fn here() -> Address {
    Address::of("http://127.0.0.1:3847").unwrap()
}

fn failure(outcome: Outcome) -> String {
    match outcome {
        Outcome::Failed(reason) => reason,
        outcome => panic!("{outcome:?}"),
    }
}

fn old() -> Value {
    json!({"type":"http","url":"http://127.0.0.1:4000/mcp",
        "headers":{"Authorization":"Bearer it's \"secret\" $HOME"},"mine":1,"timeout":5000})
}

const OLD_KEYS: [&str; 3] = ["headers", "mine", "timeout"];

#[test]
fn an_agent_gets_fagent_and_loses_it_and_the_rest_of_its_file_stays() {
    let desk = Desk::both();
    desk.write(CLAUDE_FILE, &fake::claude_file(None));
    desk.write(CODEX_FILE, &fake::codex_file(None));
    let seen = desk.look();
    assert_eq!(seen.programs, Agent::ALL);
    assert!(seen.rows.iter().all(|row| row.entry == Ok(None)));
    let files = seen.rows.iter().map(|row| row.file.clone());
    let expected = [CLAUDE_FILE, CODEX_FILE].map(|file| desk.home().join(file));
    assert_eq!(files.collect::<Vec<_>>(), expected);
    assert!(desk.calls().is_empty(), "looking runs no agent");

    for agent in Agent::ALL {
        assert_eq!(desk.install(agent, &[]), Outcome::Installed, "{agent:?}");
        let entry = desk.entry(agent).unwrap().unwrap();
        assert!(entry.is_at(&here()) && entry.others.is_empty() && !entry.is_off);
        // It is there already.
        assert_eq!(desk.install(agent, &[]), Outcome::Installed, "{agent:?}");
    }
    assert_eq!(
        desk.calls(),
        [
            format!(
                "claude [unset] <mcp> <add> <--transport> <http> <--scope> <user> <--> <fagent> \
                 <{HERE}>"
            ),
            format!("codex [unset] <mcp> <add> <fagent> <--url> <{HERE}>"),
        ]
    );
    assert_eq!(desk.json()["account"], "canary");
    assert_eq!(desk.json()["mcpServers"]["other"]["command"], "canary");
    assert!(desk.text(CODEX_FILE).starts_with(&fake::codex_file(None)));

    for agent in Agent::ALL {
        assert_eq!(desk.remove(agent), Outcome::Removed, "{agent:?}");
        assert_eq!(desk.entry(agent), Ok(None));
        assert_eq!(desk.remove(agent), Outcome::Removed, "{agent:?}: gone");
    }
    assert_eq!(
        desk.calls(),
        [
            "claude [unset] <mcp> <remove> <--scope> <user> <fagent>",
            "codex [unset] <mcp> <remove> <fagent>",
        ]
    );
    assert_eq!(desk.text(CLAUDE_FILE), fake::claude_file(None));
    assert_eq!(desk.text(CODEX_FILE), fake::codex_file(None));
}

#[test]
fn an_agent_that_never_ran_gets_its_first_file() {
    let desk = Desk::both();
    for agent in Agent::ALL {
        assert_eq!(desk.install(agent, &[]), Outcome::Installed, "{agent:?}");
        assert!(desk.entry(agent).unwrap().unwrap().is_at(&here()));
    }
}

#[test]
fn an_entry_with_another_address_or_turned_off_is_replaced() {
    let desk = Desk::both();
    let other = r#"{"type":"http","url":"http://127.0.0.1:4000/mcp"}"#;
    desk.write(CLAUDE_FILE, &fake::claude_file(Some(other)));
    let off = format!("url = \"{HERE}\"\nenabled = false");
    desk.write(CODEX_FILE, &fake::codex_file(Some(&off)));
    let entry = desk.entry(Agent::Claude).unwrap().unwrap();
    assert!(!entry.is_at(&here()));
    assert_eq!(entry.shown, "http://127.0.0.1:4000/mcp");
    let entry = desk.entry(Agent::Codex).unwrap().unwrap();
    assert!(entry.is_at(&here()) && entry.is_off);
    for agent in Agent::ALL {
        assert_eq!(desk.install(agent, &[]), Outcome::Installed, "{agent:?}");
        let entry = desk.entry(agent).unwrap().unwrap();
        assert!(entry.is_at(&here()) && !entry.is_off, "{agent:?}");
    }
    let calls = desk.calls();
    let commands = calls.iter().map(|call| {
        let mut words = call.split(' ');
        format!("{} {}", words.next().unwrap(), words.nth(2).unwrap())
    });
    let expected = ["claude <remove>", "claude <add>", "codex <add>"];
    assert_eq!(commands.collect::<Vec<_>>(), expected);
}

#[test]
fn other_settings_of_an_entry_are_named_before_they_are_lost() {
    let desk = Desk::both();
    desk.write(CLAUDE_FILE, &fake::claude_file(Some(&old().to_string())));
    let lines = "url = \"http://127.0.0.1:4000/mcp\"\nenabled_tools = [\"a\"]\n\
                 startup_timeout_sec = 20\n[mcp_servers.fagent.http_headers]\nkey = \"canary\"";
    desk.write(CODEX_FILE, &fake::codex_file(Some(lines)));
    let before = (desk.text(CLAUDE_FILE), desk.text(CODEX_FILE));
    let codex_keys = ["enabled_tools", "http_headers", "startup_timeout_sec"];
    for (agent, keys) in [(Agent::Claude, &OLD_KEYS), (Agent::Codex, &codex_keys)] {
        let named = Outcome::Asks(keys.map(str::to_owned).into());
        assert_eq!(desk.install(agent, &[]), named, "{agent:?}");
        // One that came after the user was asked is asked about, too.
        assert_eq!(desk.install(agent, &keys[..2]), named, "{agent:?}");
    }
    assert!(desk.calls().is_empty(), "nothing was changed");
    assert_eq!(before, (desk.text(CLAUDE_FILE), desk.text(CODEX_FILE)));
    for (agent, keys) in [(Agent::Claude, &OLD_KEYS), (Agent::Codex, &codex_keys)] {
        assert_eq!(desk.install(agent, keys), Outcome::Installed, "{agent:?}");
        let entry = desk.entry(agent).unwrap().unwrap();
        assert!(entry.is_at(&here()) && entry.others.is_empty(), "{agent:?}");
    }
}

#[test]
fn an_old_entry_comes_back_whole_when_the_new_one_is_refused() {
    let desk = Desk::both();
    let before = fake::claude_file(Some(&old().to_string()));
    desk.write(CLAUDE_FILE, &before);
    desk.write("claude-add-fails", "");
    let reason = failure(desk.install(Agent::Claude, &OLD_KEYS));
    assert_eq!(
        reason,
        "claude says: claude cannot do this today. The old entry http://127.0.0.1:4000/mcp is \
         back as it was"
    );
    assert_eq!(desk.json()["mcpServers"]["fagent"], old());
    assert_eq!(desk.json()["mcpServers"]["other"]["command"], "canary");
    let calls = desk.calls().join("\n");
    assert!(calls.ends_with("<mcp> <add-json> <--scope> <user> <fagent> <->"));
    assert!(
        !calls.contains("secret"),
        "it is on no command line: {calls}"
    );

    // It is said when a part of it, or all of it, is gone.
    desk.write("claude-add-json-forgets", "");
    let reason = failure(desk.install(Agent::Claude, &OLD_KEYS));
    let some = "is back, but Claude Code did not take all of it: mine";
    assert!(reason.ends_with(some), "{reason}");
    desk.write("claude-add-json-fails", "");
    let reason = failure(desk.install(Agent::Claude, &OLD_KEYS));
    let all = "The old entry http://127.0.0.1:4000/mcp is lost: it could not be put back";
    assert!(reason.contains(all), "{reason}");
    assert!(!reason.contains("secret"), "{reason}");
    assert_eq!(desk.entry(Agent::Claude), Ok(None));
}

#[test]
fn an_entry_that_cannot_be_removed_stays() {
    let desk = Desk::both();
    let before = (
        fake::claude_file(Some(r#"{"type":"http","url":"http://127.0.0.1:4000/mcp"}"#)),
        fake::codex_file(Some("url = \"http://127.0.0.1:4000/mcp\"")),
    );
    desk.write(CLAUDE_FILE, &before.0);
    desk.write(CODEX_FILE, &before.1);
    for flag in [
        "claude-remove-fails",
        "codex-remove-fails",
        "codex-add-fails",
    ] {
        desk.write(flag, "");
    }
    let reason = failure(desk.install(Agent::Claude, &[]));
    assert!(
        reason.contains("The old entry http://127.0.0.1:4000/mcp stays"),
        "{reason}"
    );
    assert!(reason.contains("cannot do this today"), "{reason}");
    let reason = failure(desk.install(Agent::Codex, &[]));
    assert_eq!(reason, "codex says: codex cannot do this today");
    for agent in Agent::ALL {
        let reason = failure(desk.remove(agent));
        assert!(reason.ends_with("cannot do this today"), "{reason}");
    }
    assert_eq!((desk.text(CLAUDE_FILE), desk.text(CODEX_FILE)), before);
}

/// Claude Code moves a file away that it cannot read.
#[test]
fn a_file_that_breaks_during_a_change_is_met_by_no_other_program() {
    for (flag, calls) in [("claude-remove-breaks", 1), ("claude-add-breaks", 2)] {
        let desk = Desk::both();
        let old = r#"{"type":"http","url":"http://127.0.0.1:4000/mcp"}"#;
        desk.write(CLAUDE_FILE, &fake::claude_file(Some(old)));
        desk.write(flag, "");
        let reason = failure(desk.install(Agent::Claude, &[]));
        let told = "The old entry http://127.0.0.1:4000/mcp may be lost";
        assert!(reason.contains(told), "{reason}");
        assert!(
            reason.contains("~/.claude.json: It is not valid"),
            "{reason}"
        );
        assert_eq!(desk.calls().len(), calls, "{flag}");
    }
}

/// A wrapper around the program that uses a folder of its own, for example.
#[test]
fn a_program_that_reports_success_is_not_taken_at_its_word() {
    let desk = Desk::both();
    for agent in Agent::ALL {
        desk.write(&format!("{}-add-lies", agent.program()), "");
        let reason = failure(desk.install(agent, &[]));
        assert!(reason.contains("reported no error, but ~/"), "{reason}");
    }
}

#[test]
fn a_program_that_hangs_is_stopped_with_all_it_started() {
    let desk = Desk::both().limited(Duration::from_secs(20), Duration::from_secs(2));
    let old = r#"{"type":"http","url":"http://127.0.0.1:4000/mcp"}"#;
    desk.write(CLAUDE_FILE, &fake::claude_file(Some(old)));
    desk.write("claude-add-hangs", "");
    desk.write("codex-add-hangs", "");
    desk.look();
    desk.calls();
    // What it starts would leave a file after 3 s.
    let started = Instant::now();
    let reason = failure(desk.install(Agent::Claude, &[]));
    assert!(reason.starts_with("claude did not end within 2 s and was stopped"));
    assert!(reason.ends_with("is back as it was"), "{reason}");
    // No change starts more programs than this one, and a launch waits for as many.
    let programs = desk.calls().len() as u32;
    assert_eq!(Limits::default().command * programs, CHANGE);
    let reason = failure(desk.install(Agent::Codex, &[]));
    assert_eq!(reason, "codex did not end within 2 s and was stopped");
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "they sleep 30 s"
    );
    std::thread::sleep(Duration::from_secs(4).saturating_sub(started.elapsed()));
    assert!(
        !desk.home().join("late").exists(),
        "what it had started went on"
    );
}

#[test]
fn without_its_command_an_agent_is_shown_and_not_changed() {
    let desk = Desk::new(&[]);
    desk.write(CLAUDE_FILE, &fake::claude_file(None));
    let seen = desk.look();
    assert!(seen.programs.is_empty());
    assert_eq!(seen.rows.len(), 2);
    for agent in Agent::ALL {
        let reason = failure(desk.install(agent, &[]));
        let expected = format!("The command {} was not found, so nothing", agent.program());
        assert!(reason.starts_with(&expected), "{reason}");
        assert!(matches!(desk.remove(agent), Outcome::Failed(_)));
    }
    assert_eq!(desk.text(CLAUDE_FILE), fake::claude_file(None));
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone_and_never_quoted() {
    let desk = Desk::both();
    let claude = |text: &str| desk.write(CLAUDE_FILE, text);
    let codex = |text: &str| desk.write(CODEX_FILE, text);
    let check = |agent: Agent, expected: &str| {
        assert_eq!(desk.entry(agent), Err(expected.into()), "{agent:?}");
        for outcome in [desk.install(agent, &[]), desk.remove(agent)] {
            let reason = failure(outcome);
            assert!(
                reason.starts_with("~/") && reason.ends_with(expected),
                "{reason}"
            );
        }
    };
    claude("{\n\"account\":\"canary\"\n\"mcpServers\"");
    check(Agent::Claude, "It is not valid, at line 3");
    claude("{\"mcpServers\":\n\"canary\"}");
    check(Agent::Claude, "It is not valid, at line 2");
    claude("{\"mcpServers\":{\"fagent\":\"canary\"}}");
    check(Agent::Claude, "Its entry fagent is not valid");
    codex("model = \"m\"\nkey = canary");
    check(Agent::Codex, "It is not valid, at line 2");
    codex("[mcp_servers]\nfagent = \"canary\"");
    check(Agent::Codex, "It is not valid, at line 2");
    fs::remove_file(desk.home().join(CODEX_FILE)).unwrap();
    fs::create_dir(desk.home().join(CODEX_FILE)).unwrap();
    check(Agent::Codex, "It is not a text file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        claude(&fake::claude_file(None));
        let none = fs::Permissions::from_mode(0o000);
        fs::set_permissions(desk.home().join(CLAUDE_FILE), none).unwrap();
        check(Agent::Claude, "FAgent has no permission to read it");
    }
    assert!(desk.calls().is_empty(), "no program met the file");
}

#[test]
fn an_entry_shows_what_it_is_and_none_of_its_secrets() {
    let entry = |entry: Value| {
        let file = json!({"mcpServers":{"fagent":entry}}).to_string();
        claude::entry(&file).unwrap().unwrap().entry
    };
    let http = |url: &str| entry(json!({"type":"http","url":url}));
    for url in [
        HERE,
        "http://localhost:3847/mcp",
        "http://127.0.0.1:3847/mcp/",
        "http://LOCALHOST:3847/mcp/",
    ] {
        assert!(http(url).is_at(&here()), "{url}");
    }
    for (url, shown) in [
        ("http://127.0.0.1:3848/mcp", "http://127.0.0.1:3848/mcp"),
        ("https://127.0.0.1:3847/mcp", "https://127.0.0.1:3847/mcp"),
        ("http://127.0.0.1:3847/", "http://127.0.0.1:3847/"),
        ("http://me:canary@127.0.0.1:3847/mcp", HERE),
        ("http://127.0.0.1:3847/mcp?key=canary#canary", HERE),
        ("${CANARY}", "an address that cannot be read"),
    ] {
        let entry = http(url);
        assert!(!entry.is_at(&here()), "{url}");
        assert_eq!(entry.shown, shown);
    }
    assert!(entry(json!({"type":"streamable-http","url":HERE})).is_at(&here()));
    let stream = entry(json!({"type":"sse","url":HERE}));
    assert!(!stream.is_at(&here()));
    assert_eq!(stream.shown, format!("{HERE} as sse"));
    let program = entry(json!({"command":"/opt/bin/npx","args":["canary"],"env":{"K":"canary"}}));
    assert_eq!(program.shown, "the program npx");
    assert_eq!(program.others, ["args", "command", "env"]);
}

#[test]
fn an_address_is_never_an_option_and_never_a_secret() {
    for origin in [
        "--header",
        "-",
        "",
        "127.0.0.1:3847",
        "file:///etc",
        "http://u:p@host",
    ] {
        assert_eq!(Address::of(origin), None, "{origin}");
    }
    let odd = Address::of(" https://Viewer.example.com:443/ ").unwrap();
    assert_eq!(odd.as_str(), "https://viewer.example.com/mcp");
    let add = claude::add(&odd);
    assert_eq!(add[6..], ["--", "fagent", "https://viewer.example.com/mcp"]);
}

/// The terminal it is pasted into can name another folder than the row it was copied from.
#[test]
fn a_copied_command_changes_the_folder_of_its_row() {
    let desk = Desk::both();
    let old = |port: u16| {
        let entry = json!({"type":"http","url":format!("http://127.0.0.1:{port}/mcp")});
        fake::claude_file(Some(&entry.to_string()))
    };
    for (folder, file, other) in [
        (None, CLAUDE_FILE, "work/.claude.json"),
        (Some("work"), "work/.claude.json", CLAUDE_FILE),
    ] {
        desk.write(CLAUDE_FILE, &old(1));
        desk.write("work/.claude.json", &old(2));
        let place = Place {
            agent: Agent::Claude,
            folder: folder.map(|folder| desk.home().join(folder)),
        };
        let before = desk.text(other);
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", &place.by_hand(&here(), true)])
            .env("HOME", desk.home())
            .env(
                "PATH",
                format!("{}/bin:/usr/bin:/bin", desk.home().display()),
            )
            .env("CLAUDE_CONFIG_DIR", desk.home().join("work"))
            .status();
        assert!(status.unwrap().success());
        assert!(desk.text(file).contains(HERE), "{folder:?}");
        assert_eq!(desk.text(other), before, "{folder:?}");
    }
}

#[test]
fn what_is_pasted_by_hand_survives_a_shell() {
    let place = |agent, folder: Option<&str>| Place {
        agent,
        folder: folder.map(PathBuf::from),
    };
    let add = format!("claude mcp add --transport http --scope user -- fagent {HERE}");
    let by_hand = |folder, has_entry| place(Agent::Claude, folder).by_hand(&here(), has_entry);
    assert_eq!(
        by_hand(None, false),
        format!("env -u CLAUDE_CONFIG_DIR {add}")
    );
    let odd = r"CLAUDE_CONFIG_DIR='/srv/it'\''s $HOME' ";
    let expected = format!("{odd}claude mcp remove --scope user fagent && {odd}{add}");
    assert_eq!(by_hand(Some("/srv/it's $HOME"), true), expected);
    let text = place(Agent::Codex, None).by_hand(&here(), false);
    assert!(codex::entry(&text).unwrap().unwrap().entry.is_at(&here()));
}

/// The login shell's files say which folder the user's sessions read.
#[test]
fn an_agents_folder_is_the_one_of_the_login_shell_and_others_are_added() {
    let mut desk = Desk::both();
    let profile = "export CLAUDE_CONFIG_DIR=\"$HOME/work folder\"\n";
    desk.write("profile", profile);
    fs::create_dir_all(desk.home().join("work folder")).unwrap();
    desk.choices.claude.folders = vec![desk.home(), desk.home().join("work folder")];
    desk.choices.codex.folders = vec![desk.home().join(".codex"), desk.home().join("more")];
    fs::create_dir_all(desk.home().join("more")).unwrap();
    let rows = desk.look().rows;
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            let file = row.file.strip_prefix(desk.home()).unwrap();
            (file.to_str().unwrap(), row.is_added)
        })
        .collect();
    let expected = [
        ("work folder/.claude.json", false),
        (CLAUDE_FILE, true),
        (CODEX_FILE, false),
        ("more/config.toml", true),
    ];
    assert_eq!(shown, expected);
    for row in &rows {
        assert_eq!(desk.install_at(row.place.clone(), &[]), Outcome::Installed);
    }
    let home = desk.home().display().to_string();
    let folders = desk.calls().into_iter().map(|call| {
        let (_, rest) = call.split_once('[').unwrap();
        rest.split_once(']').unwrap().0.replace(&home, "~")
    });
    let expected = ["~/work folder", "unset", "unset", "~/more"];
    assert_eq!(folders.collect::<Vec<_>>(), expected);
    let rows = desk.look().rows;
    let is_here = |row: &Row| matches!(&row.entry, Ok(Some(entry)) if entry.is_at(&here()));
    assert!(rows.iter().all(is_here), "{rows:?}");
}

/// Claude Code reads `~/.claude.json`, but with its variable set to `~/.claude` the file there.
#[test]
fn a_folder_the_agent_uses_by_itself_is_not_named_to_it() {
    let desk = Desk::both();
    let place = |agent, folder: &str| {
        let folder = desk.home().join(folder);
        desk.machine.place(agent, Some(&folder)).folder.is_some()
    };
    assert!(!place(Agent::Claude, "") && !place(Agent::Claude, ".claude"));
    assert!(!place(Agent::Codex, ".codex"));
    assert!(place(Agent::Claude, "work") && place(Agent::Codex, "work"));
    desk.write(".claude/.claude.json", "{}");
    assert!(place(Agent::Claude, ".claude"), "somebody does set it");

    // A login shell that names it means it, whether the file is there or not.
    let desk = Desk::both();
    desk.write("profile", "export CLAUDE_CONFIG_DIR=\"$HOME/.claude\"\n");
    let row = desk.look().rows.remove(0);
    assert_eq!(row.file, desk.home().join(".claude/.claude.json"));
}

#[test]
fn the_login_shell_is_asked_once_and_again_when_the_user_wants_it() {
    let desk = Desk::both();
    desk.look();
    desk.install(Agent::Codex, &[]);
    desk.look();
    assert_eq!(desk.text("shell.log"), "-l -i\n");
    desk.write("profile", "export CODEX_HOME=\"$HOME/work\"\n");
    assert_eq!(desk.look().rows[1].file, desk.home().join(CODEX_FILE));
    let rows = desk.run(Ask::Look { again: true }).seen.rows;
    assert_eq!(rows[1].file, desk.home().join("work/config.toml"));
    assert_eq!(desk.text("shell.log"), "-l -i\n-l -i\n");
}

#[test]
fn a_shell_that_hangs_leaves_the_usual_folders_and_is_not_asked_again() {
    let desk = Desk::both().limited(Duration::from_secs(2), Duration::from_secs(20));
    // Its interactive files wait for a terminal: the plain login shell answers.
    desk.write("shell-interactive-hangs", "");
    let seen = desk.look();
    assert_eq!((seen.programs, seen.is_sure), (Agent::ALL.into(), false));
    assert_eq!(desk.text("shell.log"), "-l -i\n-l\n");

    let desk = Desk::both().limited(Duration::from_secs(2), Duration::from_secs(20));
    desk.write("shell-hangs", "");
    fake::program(&desk.home().join("usual/codex"));
    assert_eq!(desk.look().programs, [Agent::Codex]);
    let asked = desk.text("shell.log");
    assert_eq!(asked, "-l -i\n-l\n");
    desk.look();
    assert_eq!(desk.text("shell.log"), asked, "it was asked again");
    assert_eq!(desk.install(Agent::Codex, &[]), Outcome::Installed);
}

#[test]
fn a_command_is_the_chosen_one_or_the_shells_or_where_programs_usually_are() {
    let mut desk = Desk::both();
    let calls = |desk: &Desk| {
        let program = desk.runtime.block_on(async {
            let found = desk.machine.ask(false).await;
            let choice = desk.choices.of(Agent::Claude);
            desk.machine.program(Agent::Claude, choice, &found)
        });
        let program = program.unwrap();
        program
            .strip_prefix(desk.home())
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    for folder in ["usual", "chosen", "local", "npm/bin"] {
        fake::program(&desk.home().join(folder).join("claude"));
    }
    assert_eq!(calls(&desk), "bin/claude");
    desk.choices.claude.program = Some(desk.home().join("chosen/claude"));
    assert_eq!(calls(&desk), "chosen/claude");
    // It has been uninstalled since.
    fs::remove_file(desk.home().join("chosen/claude")).unwrap();
    assert_eq!(calls(&desk), "bin/claude");
    desk.write("profile", "alias claude='$HOME/local/claude'\n");
    let profile = desk
        .text("profile")
        .replace("$HOME", desk.home().to_str().unwrap());
    desk.write("profile", &profile);
    desk.run(Ask::Look { again: true });
    assert_eq!(calls(&desk), "local/claude");
    // An alias with more in it is no path: the folders of `PATH` are searched.
    desk.write("profile", "alias claude='claude --verbose'\n");
    desk.run(Ask::Look { again: true });
    assert_eq!(calls(&desk), "bin/claude");
    fs::remove_file(desk.home().join("bin/claude")).unwrap();
    desk.run(Ask::Look { again: true });
    assert_eq!(calls(&desk), "usual/claude");
    // Last, where npm puts programs.
    fs::remove_file(desk.home().join("usual/claude")).unwrap();
    fake::program(&desk.home().join("bin/npm"));
    desk.run(Ask::Look { again: true });
    assert_eq!(calls(&desk), "npm/bin/claude");
}

/// The app may run under an agent, whose folder is not the user's choice.
#[test]
fn no_program_inherits_a_config_folder() {
    let desk = Desk::both();
    let mut command = Command::new("none");
    for agent in Agent::ALL {
        command.env(agent.variable(), "/srv/somebody");
    }
    desk.machine.prepare(&mut command, None);
    let given: Vec<_> = command.as_std().get_envs().collect();
    for agent in Agent::ALL {
        let value = given.iter().find(|(name, _)| *name == agent.variable());
        assert_eq!(value.unwrap().1, None, "{agent:?}");
    }
    let home = given.iter().find(|(name, _)| *name == "HOME").unwrap().1;
    assert_eq!(home, Some(desk.home().as_os_str()));
}

#[test]
fn a_message_is_one_line_without_colors() {
    let said = |errors: &str, output: &str| {
        run::Said {
            is_ok: false,
            output: output.into(),
            errors: errors.into(),
        }
        .message()
    };
    assert_eq!(said("\u{1b}[31mNo\u{1b}[0m\n  way \u{7}\n", "x"), "No way");
    assert_eq!(said(" \n", "only this"), "only this");
    assert_eq!(said("", ""), "It gave no reason");
    assert_eq!(said(&"é".repeat(900), "").chars().count(), 301);
}

/// Its files wait for a network this time, for example.
#[test]
fn a_shell_that_answers_no_more_does_not_take_back_what_it_said() {
    let desk = Desk::both().limited(Duration::from_secs(2), Duration::from_secs(20));
    let files = |again| {
        let seen = desk.run(Ask::Look { again }).seen;
        let files = seen.rows.iter().map(|row| {
            let file = row.file.strip_prefix(desk.home()).unwrap();
            file.to_str().unwrap().to_owned()
        });
        (files.collect::<Vec<_>>(), seen.is_sure)
    };
    let export = "export CLAUDE_CONFIG_DIR=\"$HOME/work\"\n";
    desk.write("interactive", export);
    let expected = |is_sure| {
        (
            vec!["work/.claude.json".to_owned(), CODEX_FILE.into()],
            is_sure,
        )
    };
    assert_eq!(files(false), expected(true));
    desk.write("shell-interactive-hangs", "");
    assert_eq!(files(true), expected(false), "the plain one does not know");
    desk.write("shell-hangs", "");
    assert_eq!(files(true), expected(false), "none answers");
    // What it says again counts.
    for flag in ["shell-hangs", "shell-interactive-hangs", "interactive"] {
        fs::remove_file(desk.home().join(flag)).unwrap();
    }
    let own = vec![CLAUDE_FILE.to_owned(), CODEX_FILE.into()];
    assert_eq!(files(true), (own, true));
}
