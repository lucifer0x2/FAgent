//! The login shell of an app that was started from a terminal: a real zsh, and a real terminal
//! around the test. The home folder is the test's own, and no agent is run.
use super::{fake_agents as fake, *};
use std::{fs, process::Stdio, sync::Arc, time::Duration};

const INSIDE: &str = "FAGENT_TEST_IN_TERMINAL";

/// Runs this test once more as the first program of a new terminal. True in there.
fn in_terminal(test: &str) -> bool {
    if std::env::var_os(INSIDE).is_some() {
        fs::File::open("/dev/tty").expect("a terminal");
        return true;
    }
    let output = std::process::Command::new("/usr/bin/script")
        .args(["-q", "/dev/null"])
        .arg(std::env::current_exe().unwrap())
        .args([
            &format!("agents::terminal_tests::{test}"),
            "--exact",
            "--nocapture",
        ])
        .env(INSIDE, "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{said}");
    assert!(said.contains("1 passed"), "{said}");
    false
}

fn look(machine: Machine, again: bool) -> Seen {
    let task = Task {
        machine: Arc::new(machine),
        choices: Choices::default(),
        ask: Ask::Look { again },
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(task.run()).seen
}

/// An interactive zsh that is not in front stops itself until it is.
#[test]
fn an_interactive_shell_answers_in_a_terminal() {
    if !in_terminal("an_interactive_shell_answers_in_a_terminal") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    fake::home(&home, &["claude", "codex"]);
    let zshrc = "export CLAUDE_CONFIG_DIR=\"$HOME/work\"\nPATH=\"$HOME/bin:$PATH\"\n";
    fs::write(home.join(".zshrc"), zshrc).unwrap();
    let limits = Limits {
        shell: Duration::from_secs(5),
        ..Limits::default()
    };
    let machine = Machine::new(home.clone(), "/bin/zsh".into(), Vec::new(), limits);
    let seen = look(machine, false);
    assert_eq!(seen.rows[0].file, home.join("work/.claude.json"));
    assert_eq!(seen.programs, Agent::ALL);
    assert!(seen.is_sure);
}
