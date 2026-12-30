//! Where the agents' commands and config folders are. An app that was opened from the desktop has
//! a short `PATH` and none of the user's variables, so it asks their login shell: once, as the
//! files that shell reads can take seconds.
use super::{
    run::{self, Failure},
    Agent, Choice, Place,
};
use crate::paths;
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{process::Command, sync::Mutex};

/// Between the answers of the shell, whose files may print something, too.
const MARK: &str = "@fagent@";

const COMMAND: Duration = Duration::from_secs(10);

/// How long a change can take: an old entry is removed, the new one refused, and the old one put
/// back, each at the limit.
pub const CHANGE: Duration = COMMAND.saturating_mul(3);

/// How long the programs may take.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub shell: Duration,
    /// Codex looks for a login at the address it adds, which takes 5 s when nobody answers there.
    pub command: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            shell: Duration::from_secs(3),
            command: COMMAND,
        }
    }
}

/// The part of this computer that is looked at. A test makes one of its own.
pub struct Machine {
    home: PathBuf,
    shell: PathBuf,
    /// Folders that programs are installed in, `PATH` or not.
    usual: Vec<PathBuf>,
    limits: Limits,
    found: Mutex<Option<Arc<Found>>>,
}

/// Which shell the folders are from. Later is better.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    /// None answered.
    #[default]
    Nobody,
    /// A login shell that is not interactive, which passes over files such as `.zshrc`.
    Plain,
    /// One like those the user's sessions start from.
    Interactive,
}

/// What the login shell knows.
#[derive(Debug, Clone, Default)]
pub struct Found {
    source: Source,
    /// An interactive one answered the last time.
    is_sure: bool,
    path: Option<OsString>,
    /// By [`Agent`], as [`Agent::ALL`] has them.
    programs: [Option<PathBuf>; 2],
    folders: [Option<PathBuf>; 2],
    /// Where npm puts programs; only looked up when one is missing.
    npm: Option<PathBuf>,
}

impl Found {
    /// What the agent's variable names.
    pub fn folder(&self, agent: Agent) -> Option<&Path> {
        self.folders[agent as usize].as_deref()
    }

    /// Whether the user's sessions use these folders, or may use others.
    pub fn is_sure(&self) -> bool {
        self.is_sure
    }

    /// Keeps what a better answer said `before`.
    fn keep(&mut self, before: &Self) {
        if before.source <= self.source {
            return;
        }
        let new = std::mem::replace(self, before.clone());
        self.is_sure = new.is_sure;
        self.path = self.path.take().or(new.path);
        for (kept, new) in self.programs.iter_mut().zip(new.programs) {
            *kept = kept.take().or(new);
        }
    }
}

impl Machine {
    /// This computer, as its user has set it up.
    pub fn system() -> Result<Self, String> {
        if !cfg!(unix) {
            return Err("Not supported on this system yet".into());
        }
        let home = paths::home().ok_or("No home directory was found")?;
        let usual = vec![
            home.join(".local/bin"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
        ];
        let shell = env::var_os("SHELL").map(PathBuf::from);
        let shell = shell.filter(|shell| shell.is_absolute());
        let shell = shell.unwrap_or_else(|| match cfg!(target_os = "macos") {
            true => "/bin/zsh".into(),
            false => "/bin/sh".into(),
        });
        Ok(Self::new(home, shell, usual, Limits::default()))
    }

    pub fn new(home: PathBuf, shell: PathBuf, usual: Vec<PathBuf>, limits: Limits) -> Self {
        Self {
            home,
            shell,
            usual,
            limits,
            found: Mutex::new(None),
        }
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub(super) fn limits(&self) -> Limits {
        self.limits
    }

    /// The config folder that the user picked for an agent. One that it uses by itself is its own:
    /// with the variable set to it, Claude Code would look for its file elsewhere.
    pub fn place(&self, agent: Agent, folder: Option<&Path>) -> Place {
        let is_own = |folder: &&Path| match agent {
            Agent::Claude => {
                let hidden = self.home.join(".claude");
                *folder == self.home
                    || *folder == hidden && !hidden.join(super::claude::FILE).exists()
            }
            Agent::Codex => *folder == self.home.join(".codex"),
        };
        Place {
            agent,
            folder: folder.filter(|folder| !is_own(folder)).map(Path::to_owned),
        }
    }

    /// The agent's command: the one the user chose, the login shell's, or one in the folders
    /// programs are usually in.
    pub(super) fn program(&self, agent: Agent, choice: &Choice, found: &Found) -> Option<PathBuf> {
        let chosen = choice.program.clone().filter(|program| is_program(program));
        chosen.or_else(|| self.installed(agent, found))
    }

    fn installed(&self, agent: Agent, found: &Found) -> Option<PathBuf> {
        // The answer can be an old one, and the program gone since.
        let named = found.programs[agent as usize].clone();
        named
            .filter(|program| is_program(program))
            .or_else(|| self.search(agent.program(), found))
    }

    fn search(&self, program: &str, found: &Found) -> Option<PathBuf> {
        let path = found.path.iter().flat_map(env::split_paths);
        let folders = path.chain(self.usual.iter().chain(&found.npm).cloned());
        let programs = folders.map(|folder| folder.join(program));
        programs
            .filter(|program| program.is_absolute())
            .find(|program| is_program(program))
    }

    /// The `PATH` for `program`: the login shell's, with the program's own folder, where a script
    /// may have what runs it.
    pub(super) fn path(&self, found: &Found, program: &Path) -> OsString {
        let path = found.path.clone().or_else(|| env::var_os("PATH"));
        let own = program.parent().map(Path::to_owned);
        let rest = path.iter().flat_map(env::split_paths);
        let folders: Vec<_> = rest.chain(own).chain(self.usual.iter().cloned()).collect();
        env::join_paths(folders).unwrap_or_else(|_| path.unwrap_or_default())
    }

    /// What every program gets. This app may itself run under an agent: the folders named by the
    /// variables it has are not the user's choice, and no program may work on them by accident.
    pub(super) fn prepare(&self, command: &mut Command, path: Option<&OsStr>) {
        command
            .env("HOME", &self.home)
            .env("NO_COLOR", "1")
            .current_dir(&self.home);
        for agent in Agent::ALL {
            command.env_remove(agent.variable());
        }
        if let Some(path) = path {
            command.env("PATH", path);
        }
    }

    /// What the login shell knows: from the first time it was asked, unless `again`. A shell that
    /// gives no answer is not asked again by itself either.
    pub(super) async fn ask(&self, again: bool) -> Arc<Found> {
        let mut known = self.found.lock().await;
        if let (Some(found), false) = (&*known, again) {
            return found.clone();
        }
        let mut found = self.ask_shell().await.unwrap_or_default();
        if let Some(before) = &*known {
            found.keep(before);
        }
        let is_missing = |agent| self.installed(agent, &found).is_none();
        if Agent::ALL.into_iter().any(is_missing) {
            found.npm = self.ask_npm(&found).await;
        }
        let found = Arc::new(found);
        *known = Some(found.clone());
        found
    }

    async fn ask_shell(&self) -> Option<Found> {
        // Most people set variables where only an interactive shell reads them. Without a terminal
        // some of these files fail or wait for one, and then the plain login shell has to do.
        for (source, options) in [
            (Source::Interactive, &["-l", "-i", "-c"][..]),
            (Source::Plain, &["-l", "-c"]),
        ] {
            let mut command = Command::new(&self.shell);
            command.args(options).arg(questions());
            self.prepare(&mut command, None);
            match run::run(command, None, self.limits.shell).await {
                Ok(said) => {
                    if let Some(found) = answers(&said.output) {
                        return Some(Found {
                            source,
                            is_sure: source == Source::Interactive,
                            ..found
                        });
                    }
                }
                Err(Failure::NotStarted(_)) => return None,
                Err(Failure::Late(_)) => {}
            }
        }
        None
    }

    async fn ask_npm(&self, found: &Found) -> Option<PathBuf> {
        let npm = self.search("npm", found)?;
        let mut command = Command::new(&npm);
        command.args(["prefix", "-g"]);
        self.prepare(&mut command, Some(&self.path(found, &npm)));
        let said = run::run(command, None, self.limits.shell).await.ok()?;
        let prefix = said.output.lines().last().filter(|_| said.is_ok)?;
        Some(Path::new(prefix.trim()).join("bin"))
    }
}

/// Written so that `sh`, `bash`, `zsh` and `fish` all take it. Only these variables are asked for:
/// others may hold secrets.
fn questions() -> String {
    let [claude, codex] = Agent::ALL;
    let questions = [
        format!("command -v {}", claude.program()),
        format!("command -v {}", codex.program()),
        "/usr/bin/printenv PATH".into(),
        format!("/usr/bin/printenv {}", claude.variable()),
        format!("/usr/bin/printenv {}", codex.variable()),
    ];
    format!(
        "echo {MARK}; {}; echo {MARK}",
        questions.join(&format!("; echo {MARK}; "))
    )
}

fn answers(output: &str) -> Option<Found> {
    let parts: Vec<&str> = output.split(MARK).map(str::trim).collect();
    let [_, claude, codex, path, claude_folder, codex_folder, _] = parts[..] else {
        return None;
    };
    let folder = |answer: &str| Some(PathBuf::from(answer)).filter(|folder| folder.is_absolute());
    Some(Found {
        path: Some(path)
            .filter(|path| !path.is_empty())
            .map(OsString::from),
        programs: [program(claude, Agent::Claude), program(codex, Agent::Codex)],
        folders: [folder(claude_folder), folder(codex_folder)],
        ..Found::default()
    })
}

/// The path in what `command -v` answers, which can also be an alias for one.
fn program(answer: &str, agent: Agent) -> Option<PathBuf> {
    let alias = answer.strip_prefix(&format!("alias {}=", agent.program()));
    let path = alias.map_or(answer, |alias| alias.trim_matches(['\'', '"']));
    Some(PathBuf::from(path)).filter(|path| path.is_absolute() && is_program(path))
}

fn is_program(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}
