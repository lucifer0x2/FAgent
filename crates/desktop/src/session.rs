//! The open tabs and the Dev Mode switch, saved on Quit and restored at the next launch
//! (`session.json`).
use crate::{
    board::Camera,
    files,
    settings::{Engine, Mode, Settings},
};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

pub const FILE: &str = "session.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    /// The connection the project IDs belong to ([`Session::connection`]).
    pub connection: String,
    pub tabs: Vec<SavedTab>,
    /// The project in front; `None` is the project list.
    pub active: Option<String>,
    /// Inner size of the window in logical points.
    pub window: Option<[f64; 2]>,
    pub dev_mode: DevMode,
}

/// Whether sizes and distances are written over the board: on until the user turns it off, also
/// for a session from before there was a switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DevMode(pub bool);

impl Default for DevMode {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTab {
    pub project: String,
    pub name: String,
    pub page: String,
    pub camera: Option<Camera>,
    pub selection: Option<String>,
}

impl Session {
    /// A missing or unreadable session is an empty one: it is only a convenience.
    pub fn load(dir: &Path) -> Self {
        files::read(&dir.join(FILE))
            .inspect_err(|error| eprintln!("session: {error}"))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        files::write(&dir.join(FILE), self)
    }

    /// Names the database or server the settings point at; never a password.
    pub fn connection(settings: &Settings) -> String {
        let root = || {
            settings
                .root()
                .map(|root| root.display().to_string())
                .unwrap_or_default()
        };
        match (settings.mode, settings.engine) {
            (Mode::External, _) => format!("external {}", settings.external_url),
            (Mode::Local, Engine::Sqlite) => format!("sqlite {}", root()),
            (Mode::Local, Engine::Postgresql) => {
                format!("{} {}", settings.postgres.url, settings.postgres.schema)
            }
        }
    }
}
