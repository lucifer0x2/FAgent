//! The installed `claude` and `codex` against the behavior `src/agents` counts on. Ignored: it
//! needs both, and says what each run did. Their config folders and their home folder are
//! temporary; neither the user's files nor their login are looked at.
//!
//! `cargo test -p fagent-desktop --test real_agents -- --ignored --nocapture`
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    agents::{Agent, Agents, Limits, Machine, Place, Press, Step},
    core::Core,
    ui::{Action, Section},
};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use support::app::{on, App};

/// The program, where this shell finds it.
fn installed(name: &str) -> PathBuf {
    let path = env::var_os("PATH").unwrap();
    let mut programs = env::split_paths(&path).map(|folder| folder.join(name));
    let program = programs.find(|program| program.is_file());
    program.unwrap_or_else(|| panic!("{name} is not installed"))
}

/// Starts `program` where it cannot get at anything of the user's: on macOS, Claude Code keeps its
/// login in the keychain, which another home folder does not hide.
fn fenced(program: &Path) -> String {
    let program = program.canonicalize().unwrap();
    if !cfg!(target_os = "macos") {
        return format!("#!/bin/sh\nexec '{}' \"$@\"\n", program.display());
    }
    let home = PathBuf::from(env::var_os("HOME").unwrap());
    let denied = [
        ".claude",
        ".claude.json",
        ".claude.json.backup",
        ".codex",
        "Library/Keychains",
        "Library/Application Support",
    ];
    let denied = denied.map(|name| format!("(subpath \"{}\")", home.join(name).display()));
    let rules = format!(
        "(version 1)(allow default)(deny file-read* file-write* {})\
         (deny mach-lookup (global-name \"com.apple.SecurityServer\"))",
        denied.join(" ")
    );
    format!(
        "#!/bin/sh\nexec /usr/bin/sandbox-exec -p '{rules}' '{}' \"$@\"\n",
        program.display()
    )
}

fn script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(path, mode).unwrap();
}

/// A home folder with both programs, and an app that looks only there.
struct Desk {
    dir: tempfile::TempDir,
    app: App,
}

impl Desk {
    /// With config folders of their own when `named`, else those the programs use in the home
    /// folder.
    fn new(is_named: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let home = root.join("home");
        fs::create_dir_all(home.join("bin")).unwrap();
        for name in ["claude", "codex"] {
            script(&home.join("bin").join(name), &fenced(&installed(name)));
        }
        // The user's own login shell would find their folders.
        let shell = home.join("shell");
        let mut text = "#!/bin/sh\nPATH=\"$HOME/bin:/usr/bin:/bin\"; export PATH\n".to_owned();
        if is_named {
            for (variable, folder) in [("CLAUDE_CONFIG_DIR", "claude"), ("CODEX_HOME", "codex")] {
                let folder = root.join(folder);
                fs::create_dir(&folder).unwrap();
                text += &format!("{variable}='{}'; export {variable}\n", folder.display());
            }
        }
        text += "for script in \"$@\"; do :; done\neval \"$script\"\n";
        script(&shell, &text);
        let machine = Machine::new(home, shell, Vec::new(), Limits::default());
        let mut app = App::launch(&root.join("config"), on(&root.join("data")), vec![]);
        app.core = app.core.with_agents(Agents::new(machine));
        app.core.settings.mcp.port = support::free_port();
        app.until("the database is open", Core::is_local);
        app.core.toggle_mcp();
        app.until("MCP is on", |core| core.status.listener.is_some());
        app.core.show_settings(Section::Agents);
        let mut desk = Self { dir, app };
        desk.looked();
        desk
    }

    fn looked(&mut self) {
        self.app.until("the agents are found", |core| {
            core.agents().seen().is_some() && !core.agents().is_looking()
        });
        let seen = self.app.core.agents().seen().unwrap();
        assert_eq!(seen.programs, Agent::ALL);
        let root = self.dir.path().canonicalize().unwrap();
        let is_inside = |file: &Path| file.starts_with(&root);
        assert!(seen.rows.iter().all(|row| is_inside(&row.file)));
    }

    fn place(&self, agent: Agent) -> Place {
        let rows = &self.app.core.agents().seen().unwrap().rows;
        let row = rows.iter().find(|row| row.place.agent == agent);
        row.unwrap().place.clone()
    }

    fn file(&self, agent: Agent) -> PathBuf {
        let rows = &self.app.core.agents().seen().unwrap().rows;
        let row = rows.iter().find(|row| row.place.agent == agent);
        row.unwrap().file.clone()
    }

    fn text(&self, agent: Agent) -> String {
        fs::read_to_string(self.file(agent)).unwrap()
    }

    fn act(&mut self, press: Press) -> Step {
        let (Press::Install(place) | Press::Agree(place) | Press::Remove(place)) = press.clone()
        else {
            panic!("no change");
        };
        self.app.core.act(Action::Agents(press), None);
        self.app.until("it is done", |core| {
            let step = core.agents().step(&place);
            step.is_some_and(|step| !matches!(step, Step::Working(_)))
        });
        let step = self.app.core.agents().step(&place).unwrap().clone();
        println!("{}: {step:?}", place.agent.name());
        step
    }

    /// Looks again after a file was written by hand.
    fn check(&mut self) {
        self.app.core.act(Action::Agents(Press::Check), None);
        self.looked();
    }

    fn address(&self) -> String {
        self.app.core.status.mcp_url().unwrap()
    }

    /// Both programs see the server, without a login of their own.
    fn lists(&self) {
        let list = |agent| {
            let list = self.run(agent, &["mcp", "list"]);
            let list = String::from_utf8_lossy(&list.stdout).into_owned();
            println!("{} mcp list:\n{list}", agent.program());
            let line = list.lines().find(|line| line.starts_with("fagent"));
            line.unwrap_or_default().to_owned()
        };
        // Claude Code connects for it.
        assert!(list(Agent::Claude).contains("Connected"));
        assert!(list(Agent::Codex).contains(&self.address()));
    }

    /// The program itself, in the same folders as the app runs it in.
    fn run(&self, agent: Agent, arguments: &[&str]) -> Output {
        let home = self.dir.path().canonicalize().unwrap().join("home");
        let place = self.place(agent);
        let mut command = Command::new(home.join("bin").join(agent.program()));
        command
            .args(arguments)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .stdin(Stdio::null());
        if let Some(folder) = place.folder {
            let variable = match agent {
                Agent::Claude => "CLAUDE_CONFIG_DIR",
                Agent::Codex => "CODEX_HOME",
            };
            command.env(variable, folder);
        }
        command.output().unwrap()
    }
}

fn servers(text: &str) -> Value {
    let file: Value = serde_json::from_str(text).unwrap();
    file["mcpServers"].clone()
}

#[test]
#[ignore = "runs the installed claude and codex"]
fn the_installed_programs_do_what_the_app_counts_on() {
    for is_named in [true, false] {
        let mut desk = Desk::new(is_named);
        let (claude, codex) = (desk.place(Agent::Claude), desk.place(Agent::Codex));
        assert_eq!(claude.folder.is_some(), is_named);
        for (agent, version) in Agent::ALL.map(|agent| (agent, desk.run(agent, &["--version"]))) {
            let version = String::from_utf8_lossy(&version.stdout).into_owned();
            println!(
                "{} {}, own folders: {is_named}",
                agent.name(),
                version.trim()
            );
        }

        // Other entries, comments and settings stay.
        let other = json!({"type":"http","url":"http://127.0.0.1:9/mcp"});
        let file = json!({"mcpServers":{"other":other},"projects":{}});
        fs::write(desk.file(Agent::Claude), file.to_string()).unwrap();
        let before = "# mine\nmodel = \"m\"\n\n[mcp_servers.other] # keep\nurl = \
                      \"http://127.0.0.1:9/mcp\"\n";
        fs::create_dir_all(desk.file(Agent::Codex).parent().unwrap()).unwrap();
        fs::write(desk.file(Agent::Codex), before).unwrap();
        desk.check();

        // Add.
        assert!(matches!(
            desk.act(Press::Install(claude.clone())),
            Step::Done(_)
        ));
        assert!(matches!(
            desk.act(Press::Install(codex.clone())),
            Step::Done(_)
        ));
        let entry = json!({"type":"http","url":desk.address()});
        let expected = json!({"other":other,"fagent":entry});
        assert_eq!(servers(&desk.text(Agent::Claude)), expected);
        let text = desk.text(Agent::Codex);
        assert!(text.starts_with(before), "{text}");
        assert!(text.contains(&format!(
            "[mcp_servers.fagent]\nurl = \"{}\"",
            desk.address()
        )));

        // The name exists: Claude Code refuses, Codex replaces.
        let add = [
            "mcp",
            "add",
            "--transport",
            "http",
            "--scope",
            "user",
            "fagent",
            "http://x/",
        ];
        let refused = desk.run(Agent::Claude, &add);
        assert_eq!(refused.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&refused.stderr).contains("already exists"));
        let replaced = desk.run(
            Agent::Codex,
            &["mcp", "add", "fagent", "--url", "http://x/"],
        );
        assert!(replaced.status.success());
        assert!(desk.text(Agent::Codex).contains("http://x/"));

        // Another address with settings of its own: it asks, and then they are gone.
        let old = json!({"type":"http","url":"http://127.0.0.1:1/mcp","timeout":5000,
            "headers":{"X-Synthetic":"a b"}});
        let file = json!({"mcpServers":{"other":other,"fagent":old}});
        fs::write(desk.file(Agent::Claude), file.to_string()).unwrap();
        let more = "[mcp_servers.fagent]\nurl = \"http://127.0.0.1:1/mcp\"\nenabled = false\n\
                    startup_timeout_sec = 20\n";
        fs::write(desk.file(Agent::Codex), format!("{before}\n{more}")).unwrap();
        desk.check();
        let asks = |names: &[&str]| Step::Asks(names.iter().map(|n| (*n).into()).collect());
        let step = desk.act(Press::Install(claude.clone()));
        assert_eq!(step, asks(&["headers", "timeout"]));
        assert_eq!(servers(&desk.text(Agent::Claude))["fagent"], old);
        assert!(matches!(
            desk.act(Press::Agree(claude.clone())),
            Step::Done(_)
        ));
        assert_eq!(servers(&desk.text(Agent::Claude)), expected);
        let step = desk.act(Press::Install(codex.clone()));
        assert_eq!(step, asks(&["startup_timeout_sec"]));
        assert!(matches!(
            desk.act(Press::Agree(codex.clone())),
            Step::Done(_)
        ));
        assert_eq!(desk.text(Agent::Codex), text);

        if is_named {
            desk.lists();
        }

        // Remove.
        assert!(matches!(desk.act(Press::Remove(claude)), Step::Done(_)));
        assert!(matches!(desk.act(Press::Remove(codex)), Step::Done(_)));
        assert_eq!(servers(&desk.text(Agent::Claude)), json!({"other":other}));
        let left = desk.text(Agent::Codex);
        assert!(
            left.starts_with(before) && !left.contains("fagent"),
            "{left}"
        );
        let missing = ["mcp", "remove", "--scope", "user", "fagent"];
        assert_eq!(desk.run(Agent::Claude, &missing).status.code(), Some(1));
        assert!(desk
            .run(Agent::Codex, &["mcp", "remove", "fagent"])
            .status
            .success());
        desk.app.core.quit();
    }
}

/// An old entry goes back through standard input, with everything Claude Code knows.
#[test]
#[ignore = "runs the installed claude"]
fn claude_takes_an_entry_back_from_its_standard_input() {
    use std::io::Write;
    let desk = Desk::new(true);
    let old = json!({"type":"http","url":"http://127.0.0.1:1/mcp",
        "headers":{"X-Synthetic":"it's \"a\" $b"},"timeout":5000});
    let program = desk
        .dir
        .path()
        .canonicalize()
        .unwrap()
        .join("home/bin/claude");
    let mut child = Command::new(program)
        .args(["mcp", "add-json", "--scope", "user", "fagent", "-"])
        .env_clear()
        .env("HOME", desk.dir.path().join("home"))
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env(
            "CLAUDE_CONFIG_DIR",
            desk.place(Agent::Claude).folder.unwrap(),
        )
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(old.to_string().as_bytes()).unwrap();
    drop(input);
    assert!(child.wait().unwrap().success());
    assert_eq!(servers(&desk.text(Agent::Claude))["fagent"], old);
}
