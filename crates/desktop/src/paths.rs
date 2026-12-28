//! The two directories the app uses, its own config dir and the shared data root, and how the
//! settings page writes paths.
use std::{
    env,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

/// Points every file this app writes for itself at another directory (tests, measurements).
pub const CONFIG_DIR_ENV: &str = "FAGENT_DESKTOP_CONFIG_DIR";

/// `FAGENT_DESKTOP_CONFIG_DIR`, else the OS config directory of FAgent.
pub fn config_dir() -> io::Result<PathBuf> {
    if let Some(dir) = chosen(env::var_os(CONFIG_DIR_ENV)) {
        return Ok(dir);
    }
    directories::ProjectDirs::from("", "", "FAgent")
        .map(|dirs| dirs.config_dir().to_path_buf())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No home directory"))
}

/// A run for a test or a measurement: it must not touch the user's keychain or login items, and
/// nobody is there to close a dialog.
pub fn is_isolated() -> bool {
    chosen(env::var_os(CONFIG_DIR_ENV)).is_some()
}

/// The path an environment variable names. An empty one is as good as none.
fn chosen(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|path| !path.is_empty()).map(PathBuf::from)
}

/// The data root `fagent-server` uses by default: `FAGENT_DATA_ROOT`, else `~/.fagent`.
pub fn default_data_root() -> Option<PathBuf> {
    chosen(env::var_os("FAGENT_DATA_ROOT")).or_else(|| home().map(|home| home.join(".fagent")))
}

pub fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| directories::UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()))
}

/// `path` as shown to the user: the home directory is `~`.
pub fn abbreviate(path: &Path, home: Option<&Path>) -> String {
    let inside = home
        .filter(|home| home.parent().is_some())
        .and_then(|home| path.strip_prefix(home).ok());
    match inside {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// The path a user typed; `~` alone or before a separator is the home directory.
pub fn expand(text: &str, home: Option<&Path>) -> PathBuf {
    let typed = Path::new(text.trim());
    match (typed.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) if rest.as_os_str().is_empty() => home.into(),
        (Ok(rest), Some(home)) => home.join(rest),
        _ => typed.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With an empty variable the app would take the user's own files for those of a test.
    #[test]
    fn an_empty_variable_chooses_no_directory() {
        assert_eq!(chosen(Some("".into())), None);
        assert_eq!(chosen(None), None);
        assert_eq!(chosen(Some("dir".into())), Some("dir".into()));
    }

    #[test]
    fn the_home_directory_is_a_tilde_both_ways() {
        let home = Some(Path::new("/srv/people/someone"));
        for (path, shown) in [
            ("/srv/people/someone/.fagent", "~/.fagent"),
            ("/srv/people/someone", "~"),
            (
                "/srv/people/someone-else/data",
                "/srv/people/someone-else/data",
            ),
            ("/srv/data", "/srv/data"),
        ] {
            assert_eq!(abbreviate(Path::new(path), home), shown);
            assert_eq!(expand(shown, home), Path::new(path));
        }
        assert_eq!(
            expand("  ~/a b/ ", home),
            Path::new("/srv/people/someone/a b")
        );
        // Another user's home is not looked up, and stays a relative path.
        assert!(expand("~someone/data", home).is_relative());
        // Without a known home, or with `/` as home, nothing is shortened.
        assert_eq!(abbreviate(Path::new("/srv"), None), "/srv");
        assert_eq!(abbreviate(Path::new("/srv"), Some(Path::new("/"))), "/srv");
        assert!(expand("~/data", None).is_relative());
    }
}
