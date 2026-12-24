//! The login item read back by the system's own parser. Alone in its process: a child started
//! beside other tests would hold their file locks for a moment.
#![cfg(target_os = "macos")]
use fagent_desktop::login::{Login, System};
use std::{path::Path, process::Command};

#[test]
fn the_launch_agent_is_valid_and_keeps_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let program = "/opt/R&D <\"1\"> 'é'/fagent-desktop";
    let login = Login::new(System::MacOs, dir.path(), Path::new(program));
    login.set(true).unwrap();
    let plist = dir.path().join("org.fagent.desktop.plist");
    for (key, value) in [
        ("Label", "org.fagent.desktop"),
        ("RunAtLoad", "true"),
        ("ProgramArguments.0", program),
        ("ProgramArguments.1", "--hidden"),
    ] {
        let output = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(&plist)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), value);
    }
}
