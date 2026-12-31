//! What the settings page holds until Apply: a copy of the settings, the fields as typed, and
//! where Apply is. No drawing.
use super::{agents::Presses, secrets::Secrets};
use crate::{
    backend::Test,
    login,
    paths::{self, abbreviate, expand},
    settings::{Draft, Engine, Mode, Settings},
    source::parse_origin,
    ui::press::Change,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Connection,
    Mcp,
    Agents,
    Database,
}

/// The page's state while it is open.
pub struct SettingsForm {
    pub(super) settings: Settings,
    pub(super) port: String,
    pub(super) data_root: String,
    /// The folder that was picked or saved, and `data_root` as it was written for it.
    written: Option<(String, PathBuf)>,
    /// The database URL as typed; the saved one is shown without its password.
    pub(super) postgres_url: String,
    /// The numbers of [`LIMITS`] as typed.
    pub(super) limits: [String; LIMITS.len()],
    pub(super) limits_open: bool,
    pub(super) viewer_password: String,
    pub(super) password_shown: bool,
    pub(super) secrets: Secrets,
    login: login::State,
    pub(super) launch_at_login: bool,
    /// The section to scroll to once.
    pub(super) scroll: Option<Section>,
    pub(super) port_test: Tested,
    pub(super) database_test: Tested,
    pub(super) external_test: Tested,
    /// When "Copy MCP URL" was pressed, in egui's time.
    pub(super) copied: Option<f64>,
    /// Of the "Agents" card.
    pub(super) agents: Presses,
    phase: Phase,
    /// The question about the open tabs last came or went by a press.
    pub(super) turned: Change,
    pub(super) error: Option<Failure>,
    /// The last answer of [`Draft::switches`] and what it was about. It looks both folders up on
    /// their disk, and the page asks in every pass.
    switches: Option<(Draft, Settings, bool)>,
    home: Option<PathBuf>,
    default_root: Option<PathBuf>,
}

enum Phase {
    Editing,
    /// Asked before an Apply that closes tabs; any edit withdraws the question.
    Confirming(Box<Draft>),
    Applying,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Tested {
    #[default]
    No,
    /// The test its answer comes from.
    Running(u64),
    Done {
        ok: bool,
        text: String,
    },
}

impl Tested {
    /// A new test, and the ID to start it with. No other test of this launch has it, also not
    /// one that a page closed since has started.
    pub fn start() -> (u64, Self) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        (id, Self::Running(id))
    }

    /// Another FAgent holds the port that was tested.
    pub fn held_by_fagent(&self) -> bool {
        matches!(self, Self::Done { ok: false, text } if text.contains("in use by FAgent"))
    }
}

pub(super) struct Failure {
    pub text: String,
    /// Ports of the FAgent servers that may hold the data folder.
    pub servers: Vec<u16>,
}

/// What Apply sends.
pub(super) struct Submission {
    pub draft: Box<Draft>,
    /// Launch at login, when it changes.
    pub login: Option<bool>,
}

/// PostgreSQL limits: the label, the unit shown in the field, and the largest value.
pub(super) const LIMITS: [(&str, &str, u64); 5] = [
    ("Connections", "", 32),
    ("Connect timeout", "ms", i32::MAX as u64),
    ("Statement timeout", "ms", i32::MAX as u64),
    ("Lock timeout", "ms", i32::MAX as u64),
    ("Operation timeout", "ms", i32::MAX as u64),
];

impl SettingsForm {
    pub fn new(settings: &Settings, login: login::State, section: Section) -> Self {
        let home = paths::home();
        Self::with_folders(settings, login, section, home, paths::default_data_root())
    }

    fn with_folders(
        settings: &Settings,
        login: login::State,
        section: Section,
        home: Option<PathBuf>,
        default_root: Option<PathBuf>,
    ) -> Self {
        let root = settings.data_root.clone().or(default_root.clone());
        let postgres = &settings.postgres;
        let mut form = Self {
            port: settings.mcp.port.to_string(),
            data_root: String::new(),
            written: None,
            postgres_url: postgres.url.clone(),
            limits: [
                postgres.pool_size as u64,
                postgres.connect_timeout_ms,
                postgres.statement_timeout_ms,
                postgres.lock_timeout_ms,
                postgres.operation_timeout_ms,
            ]
            .map(|limit| limit.to_string()),
            limits_open: false,
            viewer_password: String::new(),
            password_shown: false,
            secrets: Secrets::default(),
            launch_at_login: login == login::State::On,
            login,
            settings: settings.clone(),
            scroll: None,
            port_test: Tested::No,
            database_test: Tested::No,
            external_test: Tested::No,
            copied: None,
            agents: Presses::default(),
            phase: Phase::Editing,
            turned: Change::default(),
            error: None,
            switches: None,
            home,
            default_root,
        };
        if let Some(root) = root {
            form.write_folder(&root);
        }
        form.focus(section);
        form
    }

    /// Goes to a section, in the mode that has it.
    pub fn focus(&mut self, section: Section) {
        let is_local = !matches!(section, Section::Connection | Section::Agents);
        if is_local && self.settings.mode != Mode::Local {
            if self.is_applying() {
                // What was sent stays on the page until its answer.
                return;
            }
            self.settings.mode = Mode::Local;
        }
        self.scroll = Some(section);
    }

    /// The answer of a "Test" button; dropped when the field changed since.
    pub fn tested(&mut self, id: u64, test: Test) {
        let (slot, ok, text) = match test {
            Test::Port { ok, text } => (&mut self.port_test, ok, text),
            Test::Database { ok, text } => (&mut self.database_test, ok, text),
            Test::External { ok, text } => (&mut self.external_test, ok, text),
        };
        if *slot == Tested::Running(id) {
            *slot = Tested::Done { ok, text };
        }
    }

    /// The tray turned the MCP server on or off while the page is open.
    pub fn switched(&mut self, mcp: bool) {
        self.settings.mcp.enabled = mcp;
    }

    /// Apply failed: the page stays open with the reason. `servers`: ports of the FAgent
    /// servers that may hold the data folder.
    pub fn failed(&mut self, text: String, servers: Vec<u16>) {
        self.phase = Phase::Editing;
        self.error = Some(Failure { text, servers });
    }

    /// The Apply of an earlier page is still on its way: this one shares its answer, and nothing
    /// can be typed into it before.
    pub fn wait(&mut self) {
        self.phase = Phase::Applying;
    }

    pub fn is_applying(&self) -> bool {
        matches!(self.phase, Phase::Applying)
    }

    pub(super) fn is_confirming(&self) -> bool {
        matches!(self.phase, Phase::Confirming(_))
    }

    /// The folder picked in the system's dialog.
    pub fn choose_folder(&mut self, folder: &Path) {
        self.write_folder(folder);
        self.database_test = Tested::No;
    }

    fn write_folder(&mut self, folder: &Path) {
        self.data_root = abbreviate(folder, self.home.as_deref());
        self.written = Some((self.data_root.clone(), folder.into()));
    }

    /// The folder on the page. While its text is not edited it is the one it was written for: a
    /// text does not show every name, and one that is typed is trimmed.
    fn root(&self) -> PathBuf {
        match &self.written {
            Some((text, folder)) if *text == self.data_root => folder.clone(),
            _ => expand(&self.data_root, self.home.as_deref()),
        }
    }

    /// Where the folder dialog starts.
    pub(super) fn folder(&self) -> PathBuf {
        let typed = self.root();
        match &self.default_root {
            Some(root) if !typed.is_absolute() => root.clone(),
            _ => typed,
        }
    }

    /// Why the login switch cannot be used.
    pub(super) fn login_unavailable(&self) -> Option<&str> {
        match &self.login {
            login::State::Unavailable(reason) => Some(reason),
            _ => None,
        }
    }

    /// The form as settings plus typed secrets, or what is wrong with it.
    pub(super) fn draft(&self, saved: &Settings) -> Result<Draft, String> {
        let mut draft = self.connection(saved)?;
        if draft.settings.mode == Mode::Local {
            draft.settings.mcp.port = self.port()?;
        }
        Ok(draft)
    }

    /// What an Apply would run.
    #[cfg(test)]
    pub(crate) fn typed(&self, saved: &Settings) -> Settings {
        self.draft(saved).unwrap().settings
    }

    /// The draft without the MCP port, which the connection tests do not need. A field that is
    /// not on the page keeps its saved value when what was typed into it is not valid.
    pub(super) fn connection(&self, saved: &Settings) -> Result<Draft, String> {
        let mut settings = self.settings.clone();
        // The board's zoom menu and the "Agents" card own these.
        settings.detail = saved.detail;
        settings.agents = saved.agents.clone();
        settings.mcp.port = self.port().unwrap_or(saved.mcp.port);
        settings.external_url = settings.external_url.trim().to_owned();
        let left = settings.mode == Mode::Local && !settings.external_url.is_empty();
        if left && parse_origin(&settings.external_url).is_err() {
            settings.external_url = saved.external_url.clone();
        }
        settings.data_root = match self.data_root() {
            Err(error) if settings.mode == Mode::Local => return Err(error),
            root => root.unwrap_or_else(|_| saved.data_root.clone()),
        };
        let postgres = settings.mode == Mode::Local && settings.engine == Engine::Postgresql;
        match self.limits() {
            Err(error) if postgres => return Err(error),
            Err(_) => {}
            Ok([pool, connect, statement, lock, operation]) => {
                let postgres = &mut settings.postgres;
                postgres.pool_size = pool as usize;
                postgres.connect_timeout_ms = connect;
                postgres.statement_timeout_ms = statement;
                postgres.lock_timeout_ms = lock;
                postgres.operation_timeout_ms = operation;
            }
        }
        let url = self.postgres_url.trim();
        let external = settings.mode == Mode::External;
        Ok(Draft {
            settings,
            postgres_url: (postgres && url != saved.postgres.url).then(|| url.to_owned()),
            viewer_password: (external && !self.viewer_password.is_empty())
                .then(|| self.viewer_password.clone()),
        })
    }

    pub(super) fn port(&self) -> Result<u16, String> {
        self.port
            .trim()
            .parse()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| "The MCP port must be a number from 1 to 65535".into())
    }

    /// An Apply would change where agents find FAgent.
    pub(super) fn moves_address(&self, saved: &Settings) -> bool {
        let origin = |url: &str| parse_origin(url).ok().map(|url| url.origin());
        self.settings.mode != saved.mode
            || match saved.mode {
                Mode::Local => self.port() != Ok(saved.mcp.port),
                Mode::External => {
                    origin(&self.settings.external_url) != origin(&saved.external_url)
                }
            }
    }

    /// The default folder stays unsaved, so it keeps following `FAGENT_DATA_ROOT`.
    fn data_root(&self) -> Result<Option<PathBuf>, String> {
        let typed = self.root();
        if typed.as_os_str().is_empty() || self.default_root.as_ref() == Some(&typed) {
            Ok(None)
        } else if typed.is_absolute() {
            Ok(Some(typed))
        } else {
            Err("Enter the data folder as a full path, or from ~".into())
        }
    }

    fn limits(&self) -> Result<[u64; LIMITS.len()], String> {
        let mut limits = [0; LIMITS.len()];
        for (index, (label, _, max)) in LIMITS.into_iter().enumerate() {
            limits[index] = self.limits[index]
                .trim()
                .parse()
                .ok()
                .filter(|limit| (1..=max).contains(limit))
                .ok_or_else(|| format!("{label} must be a number from 1 to {max}"))?;
        }
        Ok(limits)
    }

    /// Fills in the FAgent server on this loopback port, as if the user had typed it.
    pub(super) fn point_at(&mut self, port: u16) {
        self.settings.mode = Mode::External;
        self.settings.external_url = format!("http://127.0.0.1:{port}");
        self.viewer_password.clear();
        self.external_test = Tested::No;
    }

    /// The Apply button. Returns what to send, or `None` when the page first asks about the
    /// open tabs or shows what is wrong.
    pub(super) fn submit(&mut self, saved: &Settings, tabs: usize) -> Option<Submission> {
        self.error = None;
        let draft = match self.draft(saved) {
            Ok(draft) => Box::new(draft),
            Err(text) => {
                self.failed(text, Vec::new());
                return None;
            }
        };
        let agreed = matches!(&self.phase, Phase::Confirming(asked) if *asked == draft);
        // The folders may have changed on their disk since the page was drawn.
        self.switches = None;
        if tabs > 0 && !agreed && self.switches(&draft, saved) {
            self.phase = Phase::Confirming(draft);
            return None;
        }
        self.phase = Phase::Applying;
        let login = (self.launch_at_login != (self.login == login::State::On))
            .then_some(self.launch_at_login);
        Some(Submission { draft, login })
    }

    fn switches(&mut self, draft: &Draft, saved: &Settings) -> bool {
        match &self.switches {
            Some((about, over, switches)) if about == draft && over == saved => *switches,
            _ => {
                let switches = draft.switches(saved);
                self.switches = Some((draft.clone(), saved.clone(), switches));
                switches
            }
        }
    }

    /// Withdraws the question about the open tabs.
    pub(super) fn keep_tabs(&mut self) {
        if self.is_confirming() {
            self.phase = Phase::Editing;
        }
    }

    /// The line beside the buttons. An edit after the question makes it a new one.
    pub(super) fn note(&mut self, saved: &Settings, tabs: usize) -> String {
        let draft = self.draft(saved).ok();
        if let Phase::Confirming(asked) = &self.phase {
            if draft.as_ref() != Some(&**asked) {
                self.phase = Phase::Editing;
            }
        }
        if self.is_applying() {
            return "Applying the changes…".into();
        }
        let closing = draft.filter(|draft| tabs > 0 && self.switches(draft, saved));
        let Some(draft) = closing else {
            let tray = if cfg!(target_os = "macos") {
                "menu bar"
            } else {
                "system tray"
            };
            return format!("Closing the window keeps FAgent running in the {tray}.");
        };
        let change = if saved.mode == Mode::Local && draft.settings.mode == Mode::Local {
            "Changing the database"
        } else {
            "Switching servers"
        };
        if self.is_confirming() {
            let noun = if tabs == 1 { "tab" } else { "tabs" };
            return format!("{change} will close {tabs} project {noun}.");
        }
        let tabs = match tabs {
            1 => "the open project tab".into(),
            2 => "both project tabs".into(),
            tabs => format!("all {tabs} project tabs"),
        };
        format!("{change} will close {tabs} after confirmation.")
    }
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
