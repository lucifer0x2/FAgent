//! "Launch at login": one file in the folder the system reads when the user logs in, a
//! LaunchAgent on macOS and an XDG autostart entry elsewhere on Unix. The file is the whole
//! state; nothing is loaded into the running session, so a change counts from the next login.
use crate::files;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Starts the app without its window; only the tray shows it.
pub const HIDDEN_FLAG: &str = "--hidden";

const LABEL: &str = "org.fagent.desktop";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// The switch cannot be used, and why.
    Unavailable(String),
}

/// How a system describes what it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    MacOs,
    Xdg,
}

/// This app's entry, or why there cannot be one.
pub struct Login(Result<Entry, String>);

struct Entry {
    path: PathBuf,
    text: String,
    /// The part of `text` that names the program. An entry without it belongs to another copy
    /// of the app.
    program: String,
}

impl Login {
    /// The entry of the running executable, where this system looks for it.
    pub fn system() -> Self {
        Self(running().and_then(|(system, dir, program)| entry(system, &dir, &program)))
    }

    /// The entry for `program` in `dir`.
    pub fn new(system: System, dir: &Path, program: &Path) -> Self {
        Self(entry(system, dir, program))
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self(Err(reason.into()))
    }

    /// Read from disk each time: the user can change it elsewhere.
    pub fn state(&self) -> State {
        let entry = match &self.0 {
            Ok(entry) => entry,
            Err(reason) => return State::Unavailable(reason.clone()),
        };
        match fs::read_to_string(&entry.path) {
            Ok(text) if text.contains(&entry.program) && !switched_off(&text) => State::On,
            Ok(_) => State::Off,
            Err(error) if error.kind() == io::ErrorKind::NotFound => State::Off,
            Err(error) => State::Unavailable(format!("The login item cannot be read: {error}")),
        }
    }

    pub fn set(&self, on: bool) -> Result<(), String> {
        let entry = self.0.as_ref().map_err(Clone::clone)?;
        let result = if on {
            files::write_bytes(&entry.path, entry.text.as_bytes())
        } else {
            match fs::remove_file(&entry.path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            }
        };
        result.map_err(|error| format!("Launch at login could not be changed: {error}"))
    }
}

/// Desktop environments keep an entry the user turned off and mark it.
fn switched_off(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        line == "Hidden=true" || line == "X-GNOME-Autostart-enabled=false"
    })
}

#[cfg(target_os = "macos")]
fn running() -> Result<(System, PathBuf, PathBuf), String> {
    let home = crate::paths::home().ok_or("No home directory was found")?;
    let program = executable()?;
    // A quarantined app runs from a random read-only folder that is gone at the next login.
    if program
        .components()
        .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Err("Move FAgent to the Applications folder first".into());
    }
    Ok((System::MacOs, home.join("Library/LaunchAgents"), program))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn running() -> Result<(System, PathBuf, PathBuf), String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| crate::paths::home().map(|home| home.join(".config")))
        .ok_or("No home directory was found")?;
    // An AppImage runs from a mount that is gone at the next login; this is its file.
    let program = match std::env::var_os("APPIMAGE") {
        Some(image) => PathBuf::from(image),
        None => executable()?,
    };
    Ok((System::Xdg, config.join("autostart"), program))
}

#[cfg(not(unix))]
fn running() -> Result<(System, PathBuf, PathBuf), String> {
    Err("Not supported on this system yet".into())
}

#[cfg(unix)]
fn executable() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|error| format!("The app does not know its own path: {error}"))
}

fn entry(system: System, dir: &Path, program: &Path) -> Result<Entry, String> {
    let text = |path: &Path| match path.to_str() {
        Some(path) if !path.chars().any(char::is_control) => Ok(path.to_owned()),
        _ => Err("The app's path has characters a login item cannot hold".to_owned()),
    };
    Ok(match system {
        System::MacOs => {
            // An app bundle is opened as Finder does, so the system sees one app.
            let (arguments, named) = match bundle(program) {
                Some(bundle) => {
                    let bundle = text(bundle)?;
                    let open = ["/usr/bin/open", "-g", &bundle, "--args", HIDDEN_FLAG];
                    (open.map(String::from).to_vec(), bundle)
                }
                None => {
                    let program = text(program)?;
                    (vec![program.clone(), HIDDEN_FLAG.into()], program)
                }
            };
            Entry {
                path: dir.join(format!("{LABEL}.plist")),
                text: launch_agent(&arguments),
                program: plist_string(&named),
            }
        }
        System::Xdg => {
            let program = format!("Exec={} ", exec_argument(&text(program)?));
            Entry {
                path: dir.join(format!("{LABEL}.desktop")),
                text: format!(
                    "[Desktop Entry]\nType=Application\nName=FAgent\n{program}{HIDDEN_FLAG}\n\
                     Terminal=false\n"
                ),
                program,
            }
        }
    })
}

/// The `.app` folder that holds `program` as its main executable.
fn bundle(program: &Path) -> Option<&Path> {
    let folder = program.parent()?;
    let bundle = folder.parent()?.parent()?;
    let inside = folder.ends_with("Contents/MacOS");
    (inside && bundle.extension().is_some_and(|end| end == "app")).then_some(bundle)
}

fn launch_agent(arguments: &[String]) -> String {
    let arguments: String = arguments
        .iter()
        .map(|argument| format!("    {}\n", plist_string(argument)))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
{arguments}  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

fn plist_string(text: &str) -> String {
    let text = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!("<string>{text}</string>")
}

/// One quoted argument of an `Exec` line. The specification escapes twice: inside the quotes,
/// and then every backslash again as in any string value; `%` starts a field code.
fn exec_argument(text: &str) -> String {
    let mut quoted = String::from('"');
    for c in text.chars() {
        match c {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_writes_and_removes_one_file() {
        let dir = tempfile::tempdir().unwrap();
        // The folder may not exist yet.
        let folder = dir.path().join("agents");
        for (system, file) in [
            (System::MacOs, "org.fagent.desktop.plist"),
            (System::Xdg, "org.fagent.desktop.desktop"),
        ] {
            let login = Login::new(system, &folder, Path::new("/opt/fagent/fagent-desktop"));
            assert_eq!(login.state(), State::Off);
            login.set(true).unwrap();
            assert_eq!(login.state(), State::On);
            let files: Vec<_> = fs::read_dir(&folder)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            assert_eq!(files, [file]);
            // The entry of a copy that was moved starts nothing: off, and on again repairs it.
            let moved = Login::new(system, &folder, Path::new("/opt/new/fagent-desktop"));
            assert_eq!(moved.state(), State::Off);
            moved.set(true).unwrap();
            assert_eq!(
                (moved.state(), login.state()),
                (State::On, State::Off),
                "{system:?}"
            );
            moved.set(false).unwrap();
            moved.set(false).unwrap();
            assert_eq!(moved.state(), State::Off);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        }
    }

    #[test]
    fn an_entry_the_desktop_turned_off_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let login = Login::new(System::Xdg, dir.path(), Path::new("/opt/fagent-desktop"));
        login.set(true).unwrap();
        let path = dir.path().join("org.fagent.desktop.desktop");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{text}X-GNOME-Autostart-enabled=false\n")).unwrap();
        assert_eq!(login.state(), State::Off);
    }

    #[test]
    fn a_launch_agent_starts_the_program_or_its_bundle_hidden() {
        let text = |program: &str| entry(System::MacOs, Path::new("/x"), Path::new(program));
        let plain = text("/opt/R&D <1>/fagent-desktop").unwrap().text;
        assert!(plain.contains(
            "    <string>/opt/R&amp;D &lt;1&gt;/fagent-desktop</string>\n    \
             <string>--hidden</string>\n"
        ));
        let app = text("/Applications/FAgent.app/Contents/MacOS/fagent-desktop").unwrap();
        let arguments = ["/usr/bin/open", "-g", "/Applications/FAgent.app", "--args"];
        let lines: String = arguments
            .iter()
            .chain(&[HIDDEN_FLAG])
            .map(|argument| format!("    <string>{argument}</string>\n"))
            .collect();
        assert!(app.text.contains(&lines), "{}", app.text);
        assert!(!app.text.contains("Contents/MacOS"));
        // A folder that only looks like a bundle is not one.
        let loose = text("/srv/FAgent.app/bin/fagent-desktop").unwrap().text;
        assert!(loose.contains("<string>/srv/FAgent.app/bin/fagent-desktop</string>"));
        assert!(text("/opt/line\nbreak/fagent-desktop").is_err());
    }

    #[test]
    fn an_autostart_entry_escapes_the_path_twice() {
        assert_eq!(exec_argument("/opt/my app/x"), r#""/opt/my app/x""#);
        assert_eq!(
            exec_argument(r#"/a"b$c`d\e%f"#),
            r#""/a\\"b\\$c\\`d\\\\e%%f""#
        );
        let entry = entry(System::Xdg, Path::new("/x"), Path::new("/opt/my app/x")).unwrap();
        assert!(entry
            .text
            .contains("\nExec=\"/opt/my app/x\" --hidden\nTerminal=false\n"));
    }

    #[test]
    fn an_unavailable_login_item_says_why_and_changes_nothing() {
        let login = Login::unavailable("Not here");
        assert_eq!(login.state(), State::Unavailable("Not here".into()));
        assert_eq!(login.set(true), Err("Not here".into()));
    }
}
