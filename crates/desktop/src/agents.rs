//! FAgent as an MCP server in Claude Code and Codex: whether they have it, and adding, changing
//! and removing it.
//!
//! Their config files hold accounts and other servers, so this app only reads them, takes nothing
//! but its own entry from them, and has every change made by the agent's own command. After each
//! one it reads the file again: what is there counts, not what the program said. Nothing of a
//! file is ever logged, and values of an entry never leave this module.
//!
//! `find` knows where programs and config folders are, `run` runs a program, `claude` and `codex`
//! are what differs between the two, `work` looks and changes, and `state` is what the settings page
//! shows.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod claude;
mod codex;
#[cfg(test)]
#[path = "../tests/support/fake_agents.rs"]
pub(crate) mod fake_agents;
mod find;
mod run;
mod state;
#[cfg(all(test, target_os = "macos"))]
mod terminal_tests;
#[cfg(test)]
mod tests;
mod work;

pub use find::{Limits, Machine, CHANGE};
pub use state::{Agents, Press, Reach, Step};
pub use work::{Answer, Ask, Task};

/// The name of the entry.
const NAME: &str = "fagent";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Its command.
    pub fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    /// The variable that names another config folder.
    fn variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
        }
    }
}

/// What the user chose for the agents; kept in the settings file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    pub claude: Choice,
    pub codex: Choice,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    /// Its command, where FAgent does not find it.
    pub program: Option<PathBuf>,
    /// Config folders besides the one a login shell uses.
    pub folders: Vec<PathBuf>,
}

impl Choices {
    pub fn of(&self, agent: Agent) -> &Choice {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Codex => &self.codex,
        }
    }

    pub fn of_mut(&mut self, agent: Agent) -> &mut Choice {
        match agent {
            Agent::Claude => &mut self.claude,
            Agent::Codex => &mut self.codex,
        }
    }
}

/// The address of an MCP server: `http(s)://host[:port]/path`, so never an option of a command,
/// and without a secret. `localhost` and `127.0.0.1` are equal, with and without a last `/`.
#[derive(Debug, Clone)]
pub struct Address {
    text: String,
    key: String,
}

impl PartialEq for Address {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for Address {}

impl Address {
    /// The MCP server of a FAgent server.
    pub fn of(origin: &str) -> Option<Self> {
        let origin = crate::source::parse_origin(origin).ok()?;
        Self::read(&format!("{}/mcp", origin.origin().ascii_serialization()))
    }

    fn read(text: &str) -> Option<Self> {
        let url = reqwest::Url::parse(text).ok()?;
        let is_web = matches!(url.scheme(), "http" | "https");
        let is_plain = url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none();
        if !is_web || !is_plain {
            return None;
        }
        let host = match url.host_str()? {
            "localhost" => "127.0.0.1",
            host => host,
        };
        let port = url.port_or_known_default()?;
        let path = url.path().trim_end_matches('/');
        Some(Self {
            key: format!("{}://{host}:{port}{path}", url.scheme()),
            text: text.to_owned(),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// A config folder of an agent.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    pub agent: Agent,
    /// What the agent's variable names. `None`: it is not set, and the agent uses its own.
    pub folder: Option<PathBuf>,
}

impl Place {
    /// The file with the entry.
    pub fn file(&self, home: &Path) -> PathBuf {
        match (self.agent, &self.folder) {
            (Agent::Claude, folder) => folder.as_deref().unwrap_or(home).join(claude::FILE),
            (Agent::Codex, Some(folder)) => folder.join(codex::FILE),
            (Agent::Codex, None) => home.join(".codex").join(codex::FILE),
        }
    }

    /// What a user pastes to add the entry by hand: a command for a terminal, or for Codex what
    /// belongs in its file, which its other programs read too.
    pub fn by_hand(&self, address: &Address, has_entry: bool) -> String {
        match self.agent {
            Agent::Codex => codex::text(address),
            Agent::Claude => {
                let name = self.agent.variable();
                let variable = match &self.folder {
                    Some(folder) => format!("{name}={}", quoted(&folder.to_string_lossy())),
                    // The terminal can have it set, and the command would go to that folder.
                    None => format!("env -u {name}"),
                };
                let line = |arguments: &[&str]| {
                    let arguments: Vec<_> = arguments.iter().map(|part| quoted(part)).collect();
                    format!(
                        "{variable} {} {}",
                        self.agent.program(),
                        arguments.join(" ")
                    )
                };
                let add = line(&claude::add(address));
                match has_entry {
                    true => format!("{} && {add}", line(&claude::REMOVE)),
                    false => add,
                }
            }
        }
    }
}

/// `text` as one word of a shell.
fn quoted(text: &str) -> String {
    let is_safe = |c: char| c.is_ascii_alphanumeric() || "-_./:".contains(c);
    if !text.is_empty() && text.chars().all(is_safe) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// The entry of a config file, with nothing in it that may be secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// `None` for what cannot be this app's: a program, or an address with a password.
    address: Option<Address>,
    /// The address without user, password and query, or the program that is started instead.
    pub shown: String,
    pub is_off: bool,
    /// The names of the settings it has besides the address, which a new entry would not have.
    pub others: Vec<String>,
}

impl Entry {
    pub(crate) fn new(url: Option<&str>, program: Option<&str>) -> Self {
        let shown = match (url, program) {
            (Some(url), _) => without_secrets(url),
            (None, Some(program)) => format!("the program {}", run::name(Path::new(program))),
            (None, None) => "no address".into(),
        };
        Self {
            address: url.and_then(Address::read),
            shown,
            is_off: false,
            others: Vec::new(),
        }
    }

    pub fn is_at(&self, address: &Address) -> bool {
        self.address.as_ref() == Some(address)
    }
}

fn without_secrets(url: &str) -> String {
    let Ok(mut url) = reqwest::Url::parse(url) else {
        return "an address that cannot be read".into();
    };
    // Only a URL without a host refuses, and that has neither.
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.into()
}

/// A config folder as it was last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub place: Place,
    pub file: PathBuf,
    /// The entry, if there is one, or why the file cannot be read.
    pub entry: Result<Option<Entry>, String>,
    /// The user named the folder.
    pub is_added: bool,
}

/// All that was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// The folders are those of the user's login shell. Else it did not say, and their sessions may
    /// use others.
    pub is_sure: bool,
    /// The agents whose command was found.
    pub programs: Vec<Agent>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    Removed,
    /// Nothing was changed yet: the old entry has these settings, and would lose them.
    Asks(Vec<String>),
    Failed(String),
}
