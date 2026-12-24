//! The two directories the app uses: its own config dir and the shared data root.
use std::{env, io, path::PathBuf};

/// Points every file this app writes for itself at another directory (tests, measurements).
pub const CONFIG_DIR_ENV: &str = "FAGENT_DESKTOP_CONFIG_DIR";

/// `FAGENT_DESKTOP_CONFIG_DIR`, else the OS config directory of FAgent.
pub fn config_dir() -> io::Result<PathBuf> {
    if let Some(dir) = env::var_os(CONFIG_DIR_ENV).filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    directories::ProjectDirs::from("", "", "FAgent")
        .map(|dirs| dirs.config_dir().to_path_buf())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No home directory"))
}

/// The data root `fagent-server` uses by default: `FAGENT_DATA_ROOT`, else `~/.fagent`.
pub fn default_data_root() -> Option<PathBuf> {
    env::var_os("FAGENT_DATA_ROOT")
        .filter(|root| !root.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".fagent")))
        .or_else(|| directories::UserDirs::new().map(|dirs| dirs.home_dir().join(".fagent")))
}
