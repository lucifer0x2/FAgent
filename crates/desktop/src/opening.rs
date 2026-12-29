//! The projects that are being opened, on disk until each is on screen (`opening.json`). A run
//! that ends in between leaves them there, and the next one does not open them by itself: no
//! guard catches a stack overflow, a process without memory, or a window its user had to kill.
use crate::files;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const FILE: &str = "opening.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Projects {
    /// The connection the project IDs belong to ([`crate::session::Session::connection`]).
    pub connection: String,
    pub projects: Vec<Project>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub project: String,
    pub name: String,
}

/// What this run has in the file.
#[derive(Default)]
pub struct Opening {
    file: PathBuf,
    now: Projects,
}

impl Opening {
    /// With what the last run left; the file stays until [`Opening::set`] or [`Opening::clear`]
    /// changes it.
    pub fn load(dir: &Path) -> (Self, Projects) {
        let file = dir.join(FILE);
        let left = files::read(&file)
            .inspect_err(|error| eprintln!("opening: {error}"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let now = Projects::default();
        (Self { file, now }, left)
    }

    /// Exactly these projects, by ID and name, are being opened. Cheap while they stay the same.
    pub fn set<'a>(
        &mut self,
        connection: impl FnOnce() -> String,
        projects: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    ) {
        let mut now = self.now.projects.iter();
        let mut is_same = |(project, name): (&str, &str)| {
            now.next()
                .is_some_and(|now| now.project == project && now.name == name)
        };
        if projects.clone().all(&mut is_same) && now.next().is_none() {
            return;
        }
        let projects: Vec<Project> = projects
            .map(|(project, name)| Project {
                project: project.into(),
                name: name.into(),
            })
            .collect();
        if projects.is_empty() {
            return self.clear();
        }
        self.now = Projects {
            connection: connection(),
            projects,
        };
        if let Err(error) = files::write(&self.file, &self.now) {
            eprintln!("opening: {error}");
        }
    }

    pub fn clear(&mut self) {
        self.now = Projects::default();
        match fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => eprintln!("opening: {error}"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_there_exactly_while_something_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let (mut opening, left) = Opening::load(dir.path());
        assert_eq!(left, Projects::default());
        let connection = || "here".to_owned();
        opening.set(connection, [("a", "A"), ("b", "B")].into_iter());
        assert!(file.exists());
        let (_, left) = Opening::load(dir.path());
        assert_eq!(left.connection, "here");
        let ids: Vec<_> = left.projects.iter().map(|p| p.project.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        // The same again writes nothing.
        fs::remove_file(&file).unwrap();
        opening.set(connection, [("a", "A"), ("b", "B")].into_iter());
        assert!(!file.exists());
        opening.set(connection, [("b", "B")].into_iter());
        assert!(file.exists());
        opening.set(connection, std::iter::empty());
        assert!(!file.exists());

        // A run that opens nothing leaves what it found.
        fs::write(&file, "{}").unwrap();
        let (mut idle, _) = Opening::load(dir.path());
        idle.set(connection, std::iter::empty());
        assert!(file.exists());
        fs::write(&file, "no JSON").unwrap();
        assert_eq!(Opening::load(dir.path()).1, Projects::default());
    }
}
