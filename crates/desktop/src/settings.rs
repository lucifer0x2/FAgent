//! The user's settings: `desktop.json` in the config dir. Passwords are never in it: a
//! PostgreSQL URL is stored without its password and the full one goes to the [`SecretStore`],
//! like a public viewer's password.
use crate::{
    agents::Choices,
    files, paths,
    secrets::{self, SecretStore},
    service::{DatabaseTarget, PostgresTarget, Target},
    source::parse_origin,
};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path, path::PathBuf, time::Duration};

mod postgres_url;

pub use postgres_url::{postgres_host, redact_postgres};

pub const FILE: &str = "desktop.json";
pub const DEFAULT_PORT: u16 = 3847;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// The app opens the storage itself; its MCP server is optional.
    #[default]
    Local,
    /// The app reads another FAgent server and opens no storage and no listener.
    External,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    #[default]
    Sqlite,
    Postgresql,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub mode: Mode,
    pub mcp: McpSettings,
    pub engine: Engine,
    /// `None`: `FAGENT_DATA_ROOT`, else `~/.fagent`, as `fagent-server`.
    pub data_root: Option<PathBuf>,
    pub postgres: PostgresSettings,
    /// The external server's origin; empty until the user enters one.
    pub external_url: String,
    pub restore_session: bool,
    /// Local mode: check every rule of a project once it is loaded.
    pub validate_on_load: bool,
    pub detail: crate::lod::Preset,
    /// Where the settings page finds Claude Code and Codex besides the usual places.
    pub agents: Choices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct McpSettings {
    pub enabled: bool,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostgresSettings {
    /// The connection URL without its password.
    pub url: String,
    pub schema: String,
    pub pool_size: usize,
    pub connect_timeout_ms: u64,
    pub statement_timeout_ms: u64,
    pub lock_timeout_ms: u64,
    pub operation_timeout_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            mcp: McpSettings::default(),
            engine: Engine::default(),
            data_root: None,
            postgres: PostgresSettings::default(),
            external_url: String::new(),
            restore_session: true,
            validate_on_load: false,
            detail: Default::default(),
            agents: Choices::default(),
        }
    }
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_PORT,
        }
    }
}

impl Default for PostgresSettings {
    fn default() -> Self {
        let defaults = fagent_storage::PostgresConfig::new("");
        let ms = |duration: Duration| duration.as_millis() as u64;
        Self {
            url: String::new(),
            schema: defaults.schema.as_str().to_owned(),
            pool_size: defaults.pool_size,
            connect_timeout_ms: ms(defaults.connect_timeout),
            statement_timeout_ms: ms(defaults.statement_timeout),
            lock_timeout_ms: ms(defaults.lock_timeout),
            operation_timeout_ms: ms(defaults.operation_timeout),
        }
    }
}

/// Settings plus the secrets typed into the settings screen; only the one of the mode in use
/// counts. The secrets are not `Debug` and are never serialized.
#[derive(Clone, Default, PartialEq)]
pub struct Draft {
    pub settings: Settings,
    /// A full PostgreSQL URL as typed; `None` keeps the stored one.
    pub postgres_url: Option<String>,
    /// A public viewer password as typed; `None` keeps the stored one.
    pub viewer_password: Option<String>,
}

/// The settings file as it was before a [`Draft::commit`], which writes it first and may then
/// wait for the keychain.
pub struct Before {
    file: PathBuf,
    bytes: Option<Vec<u8>>,
}

impl Before {
    pub fn read(dir: &Path) -> io::Result<Self> {
        let file = dir.join(FILE);
        let bytes = files::read_bytes(&file)?;
        Ok(Self { file, bytes })
    }

    pub fn put_back(&self) -> io::Result<()> {
        match &self.bytes {
            Some(bytes) => files::write_synced(&self.file, bytes),
            None => fs::remove_file(&self.file),
        }
    }
}

impl Settings {
    /// The saved settings, or the defaults on first run.
    pub fn load(dir: &Path) -> io::Result<Self> {
        let settings: Option<Self> = files::read(&dir.join(FILE))?;
        // Somebody may have edited the file: a password in it must not reach the others.
        Ok(settings.map(Self::without_secrets).unwrap_or_default())
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let settings = serde_json::to_vec_pretty(&self.clone().without_secrets())?;
        files::write_synced(&dir.join(FILE), &settings)
    }

    /// The same with every address that could hold a password cut or dropped, whichever mode
    /// is in use.
    fn without_secrets(mut self) -> Self {
        if parse_origin(&self.external_url).is_err() {
            self.external_url.clear();
        }
        self.postgres.url = redact_postgres(&self.postgres.url)
            .map(|(url, _)| url)
            .unwrap_or_default();
        self
    }

    /// The data root in effect.
    pub fn root(&self) -> Result<PathBuf, String> {
        self.data_root
            .clone()
            .or_else(paths::default_data_root)
            .ok_or_else(|| "Choose a data root: no home directory was found".into())
    }
}

impl Draft {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// What the service should run, with typed secrets first and stored ones otherwise.
    pub fn target(&self, secrets: &dyn SecretStore) -> Result<Target, String> {
        let settings = &self.settings;
        if settings.mode == Mode::External {
            let origin = parse_origin(&settings.external_url).map_err(|error| error.message)?;
            let origin = origin.origin().ascii_serialization();
            let password = match &self.viewer_password {
                Some(password) => Some(password.clone()),
                None => secrets.get(&secrets::viewer_password(&origin))?,
            };
            return Ok(Target::External {
                url: origin,
                password: password.filter(|password| !password.is_empty()),
            });
        }
        let root = settings.root()?;
        let database = match settings.engine {
            Engine::Sqlite => DatabaseTarget::Sqlite { root },
            Engine::Postgresql => DatabaseTarget::Postgres {
                config: self.postgres(secrets)?,
                root,
            },
        };
        if settings.mcp.enabled && settings.mcp.port == 0 {
            return Err("Choose an MCP port from 1 to 65535".into());
        }
        Ok(Target::Local {
            database,
            mcp: settings.mcp.enabled.then_some(settings.mcp.port),
        })
    }

    /// Applying this over `running` opens another database or server, which closes every tab.
    /// The rules of [`crate::service::Service::apply`], known before it runs.
    pub fn switches(&self, running: &Settings) -> bool {
        let next = &self.settings;
        if running.mode != next.mode {
            return true;
        }
        let same_root = || {
            let real = |root: PathBuf| root.canonicalize().unwrap_or(root);
            running.root().map(real) == next.root().map(real)
        };
        match (next.mode, next.engine) {
            (Mode::External, _) => {
                let origin = |url: &str| parse_origin(url).ok().map(|url| url.origin());
                self.viewer_password.is_some()
                    || origin(&running.external_url) != origin(&next.external_url)
            }
            (Mode::Local, engine) if engine != running.engine => true,
            (Mode::Local, Engine::Sqlite) => !same_root(),
            (Mode::Local, Engine::Postgresql) => {
                self.postgres_url.is_some() || running.postgres != next.postgres || !same_root()
            }
        }
    }

    fn postgres(&self, secrets: &dyn SecretStore) -> Result<PostgresTarget, String> {
        let settings = &self.settings.postgres;
        let url = match &self.postgres_url {
            Some(url) => url.trim().to_owned(),
            None => match secrets.get(secrets::POSTGRES_URL)? {
                // Only for the URL it was saved with: an edited file must not send the
                // password to another host.
                Some(full) if redact_postgres(&full)?.0 == settings.url => full,
                _ => settings.url.clone(),
            },
        };
        redact_postgres(&url)?;
        Ok(PostgresTarget {
            url,
            schema: settings.schema.clone(),
            pool_size: settings.pool_size,
            connect_timeout: Duration::from_millis(settings.connect_timeout_ms),
            statement_timeout: Duration::from_millis(settings.statement_timeout_ms),
            lock_timeout: Duration::from_millis(settings.lock_timeout_ms),
            operation_timeout: Duration::from_millis(settings.operation_timeout_ms),
        })
    }

    /// What the settings are once this runs: they name the typed database or server, without
    /// a password.
    pub fn saved(&self) -> Result<Settings, String> {
        let mut settings = self.settings.clone();
        if let (Mode::Local, Some(url)) = (settings.mode, &self.postgres_url) {
            settings.postgres.url = redact_postgres(url)?.0;
        }
        Ok(settings.without_secrets())
    }

    /// The key of the secret typed for this mode, and its value; `None` removes the stored one.
    fn secret(&self) -> Result<Option<(String, Option<String>)>, String> {
        Ok(
            match (
                self.settings.mode,
                &self.postgres_url,
                &self.viewer_password,
            ) {
                (Mode::Local, Some(url), _) => {
                    let (_, secret) = redact_postgres(url)?;
                    let full = secret.then(|| url.trim().to_owned());
                    Some((secrets::POSTGRES_URL.into(), full))
                }
                (Mode::External, _, Some(password)) => {
                    let origin =
                        parse_origin(&self.settings.external_url).map_err(|e| e.message)?;
                    let key = secrets::viewer_password(&origin.origin().ascii_serialization());
                    let password = Some(password.clone()).filter(|password| !password.is_empty());
                    Some((key, password))
                }
                _ => None,
            },
        )
    }

    /// Saves the settings and the typed secret: both, or neither with the reason. Returns what
    /// was saved.
    pub fn commit(self, dir: &Path, secrets: &dyn SecretStore) -> Result<Settings, String> {
        let (settings, secret) = (self.saved()?, self.secret()?);
        let unwritten =
            |error| format!("The settings could not be saved, so nothing was changed: {error}");
        let before = Before::read(dir).map_err(unwritten)?;
        settings.save(dir).map_err(unwritten)?;
        // Last, because the user may be asked for it and refuse: the file is put back without
        // asking anybody.
        let stored = match secret {
            Some((key, Some(value))) => secrets.set(&key, &value),
            Some((key, None)) => secrets.delete(&key),
            None => Ok(()),
        };
        let Err(error) = stored else {
            return Ok(settings);
        };
        Err(match before.put_back() {
            Ok(()) => format!("{error}, so nothing was changed"),
            Err(back) => format!(
                "{error}. The old connection runs on, but the next launch uses the new one: \
                 {FILE} could not be put back ({back})"
            ),
        })
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
