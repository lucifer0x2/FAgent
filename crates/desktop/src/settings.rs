//! The user's settings: `desktop.json` in the config dir. Passwords are never in it: a
//! PostgreSQL URL is stored without its password and the full one goes to the [`SecretStore`],
//! like a public viewer's password.
use crate::{
    files, paths,
    secrets::{self, SecretStore},
    service::{DatabaseTarget, PostgresTarget, Target},
    source::parse_origin,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{io, path::Path, path::PathBuf, time::Duration};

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
    pub detail: crate::lod::Preset,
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
            detail: Default::default(),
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

/// Settings plus the secrets typed into the settings screen. The secrets are not `Debug` and
/// are never serialized.
#[derive(Clone, Default, PartialEq)]
pub struct Draft {
    pub settings: Settings,
    /// A full PostgreSQL URL as typed; `None` keeps the stored one.
    pub postgres_url: Option<String>,
    /// A public viewer password as typed; `None` keeps the stored one.
    pub viewer_password: Option<String>,
}

impl Settings {
    /// The saved settings, or the defaults on first run.
    pub fn load(dir: &Path) -> io::Result<Self> {
        Ok(files::read(&dir.join(FILE))?.unwrap_or_default())
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        files::write(&dir.join(FILE), self)
    }

    /// The data root in effect.
    pub fn root(&self) -> Result<PathBuf, String> {
        self.data_root
            .clone()
            .or_else(paths::default_data_root)
            .ok_or_else(|| "Choose a data root: no home directory was found".into())
    }
}

/// `url` without its password, and whether it had one. Only the URL form is accepted: a
/// `key=value` string cannot be checked for a password reliably.
pub fn redact_postgres(url: &str) -> Result<(String, bool), String> {
    let mut parsed = Url::parse(url.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "postgresql" | "postgres"))
        .ok_or("Enter a URL such as postgresql://user:password@host/database")?;
    let secret_key = |key: &str| key.eq_ignore_ascii_case("password") || key == "sslpassword";
    let in_query = parsed.query_pairs().any(|(key, _)| secret_key(&key));
    if in_query {
        let kept: Vec<(String, String)> = parsed
            .query_pairs()
            .filter(|(key, _)| !secret_key(key))
            .map(|(key, value)| (key.into(), value.into()))
            .collect();
        parsed.set_query(None);
        if !kept.is_empty() {
            parsed.query_pairs_mut().extend_pairs(kept);
        }
    }
    let secret = in_query || parsed.password().is_some();
    if parsed.password().is_some() {
        parsed
            .set_password(None)
            .map_err(|()| "The URL needs a host")?;
    }
    Ok((parsed.into(), secret))
}

/// `host[:port]` of a PostgreSQL URL for display; never credentials.
pub fn postgres_host(url: &str) -> String {
    let Ok(parsed) = Url::parse(url) else {
        return "?".into();
    };
    match (parsed.host_str(), parsed.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.into(),
        (None, _) => "local socket".into(),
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

    /// Stores the typed secrets, then the settings without them. Returns what was saved.
    pub fn commit(mut self, dir: &Path, secrets: &dyn SecretStore) -> Result<Settings, String> {
        if let Some(url) = self.postgres_url.take() {
            let (redacted, secret) = redact_postgres(&url)?;
            if secret {
                secrets.set(secrets::POSTGRES_URL, url.trim())?;
            } else {
                secrets.delete(secrets::POSTGRES_URL)?;
            }
            self.settings.postgres.url = redacted;
        }
        if let Some(password) = self.viewer_password.take() {
            let origin = parse_origin(&self.settings.external_url).map_err(|e| e.message)?;
            let key = secrets::viewer_password(&origin.origin().ascii_serialization());
            if password.is_empty() {
                secrets.delete(&key)?;
            } else {
                secrets.set(&key, &password)?;
            }
        }
        self.settings
            .save(dir)
            .map_err(|error| format!("Settings could not be saved: {error}"))?;
        Ok(self.settings)
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
