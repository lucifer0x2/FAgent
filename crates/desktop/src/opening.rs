//! The projects that are being opened, on disk until each is on screen (`opening.json`). A run
//! that ends in between leaves them there, and the next one holds them back: no guard catches a
//! stack overflow, a process without memory, or a window its user had to kill. What is held back
//! stays in the file, whatever becomes of the runs in between, until the user opens it.
use crate::{files, session::SavedTab};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const FILE: &str = "opening.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Projects {
    /// The connection the IDs of `projects` belong to ([`crate::session::Session::connection`]).
    pub connection: String,
    pub projects: Vec<Project>,
    /// Those that an earlier run was opening when it ended, on any connection.
    pub held: Vec<Held>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub project: String,
    pub name: String,
}

/// A project that nothing but the user opens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub connection: String,
    pub project: String,
    /// The tab it is offered with; `None` once the user has declined that.
    pub tab: Option<SavedTab>,
}

impl Held {
    fn is(&self, connection: &str, project: &str) -> bool {
        self.connection == connection && self.project == project
    }
}

/// What this run has in the file.
#[derive(Default)]
pub struct Opening {
    file: PathBuf,
    now: Projects,
    /// The file has something else.
    unsaved: bool,
}

impl Opening {
    /// With what the last run was opening when it ended. That stays in the file until
    /// [`Opening::hold`] takes it over.
    pub fn load(dir: &Path) -> (Self, Projects) {
        let file = dir.join(FILE);
        let mut left: Projects = files::read(&file)
            .inspect_err(|error| eprintln!("opening: {error}"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let now = Projects {
            held: std::mem::take(&mut left.held),
            ..Projects::default()
        };
        let opening = Self {
            file,
            now,
            unsaved: false,
        };
        (opening, left)
    }

    /// The last run was opening `tabs` when it ended. The file has that with the next
    /// [`Opening::set`].
    pub fn hold(&mut self, connection: &str, tabs: Vec<SavedTab>) {
        for tab in tabs {
            self.release(connection, &tab.project);
            self.now.held.push(Held {
                connection: connection.to_owned(),
                project: tab.project.clone(),
                tab: Some(tab),
            });
        }
        self.unsaved = true;
    }

    /// The projects of `connection` that are held back.
    pub fn held<'a>(&'a self, connection: &'a str) -> impl Iterator<Item = &'a Held> {
        let held = self.now.held.iter();
        held.filter(move |held| held.connection == connection)
    }

    pub fn is_held(&self, connection: &str, project: &str) -> bool {
        self.now
            .held
            .iter()
            .any(|held| held.is(connection, project))
    }

    /// The user opens the project.
    pub fn release(&mut self, connection: &str, project: &str) {
        let before = self.now.held.len();
        self.now.held.retain(|held| !held.is(connection, project));
        self.unsaved |= self.now.held.len() < before;
    }

    /// The user does not want to be asked about the project again.
    pub fn decline(&mut self, connection: &str, project: &str) {
        let mut held = self.now.held.iter_mut();
        if let Some(held) = held.find(|held| held.is(connection, project)) {
            self.unsaved |= held.tab.take().is_some();
        }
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
        if projects.clone().all(&mut is_same) && now.next().is_none() && !self.unsaved {
            return;
        }
        let projects = projects.map(|(project, name)| Project {
            project: project.into(),
            name: name.into(),
        });
        self.now.projects = projects.collect();
        self.now.connection = connection();
        self.save();
    }

    /// Nothing is being opened any more.
    pub fn clear(&mut self) {
        self.now.projects.clear();
        self.save();
    }

    fn save(&mut self) {
        self.unsaved = false;
        let saved = match self.now.projects.is_empty() && self.now.held.is_empty() {
            true => fs::remove_file(&self.file),
            false => files::write(&self.file, &self.now),
        };
        match saved {
            Err(error) if error.kind() != io::ErrorKind::NotFound => eprintln!("opening: {error}"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(project: &str) -> SavedTab {
        SavedTab {
            project: project.into(),
            name: project.to_uppercase(),
            page: "page".into(),
            camera: None,
            selection: Some("node".into()),
        }
    }

    fn nothing() -> std::iter::Empty<(&'static str, &'static str)> {
        std::iter::empty()
    }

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
        opening.set(connection, nothing());
        assert!(!file.exists());

        // A run that opens nothing leaves what it found.
        fs::write(&file, "{}").unwrap();
        let (mut idle, _) = Opening::load(dir.path());
        idle.set(connection, nothing());
        assert!(file.exists());
        fs::write(&file, "no JSON").unwrap();
        assert_eq!(Opening::load(dir.path()).1, Projects::default());
    }

    #[test]
    fn what_is_held_back_stays_on_its_connection_until_it_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        // As an app wrote it that held nothing back.
        let old = r#"{"connection":"here","projects":[{"project":"a","name":"A"}]}"#;
        fs::write(&file, old).unwrap();
        let (mut opening, left) = Opening::load(dir.path());
        assert_eq!((left.projects.len(), left.held.len()), (1, 0));
        opening.hold("here", vec![tab("a"), tab("b")]);
        opening.hold("there", vec![tab("a")]);
        opening.set(String::new, nothing());
        opening.clear();

        // Nothing was being opened by that run.
        let (mut opening, left) = Opening::load(dir.path());
        assert_eq!(left, Projects::default());
        let on = |opening: &Opening, connection: &str| -> Vec<Option<SavedTab>> {
            opening
                .held(connection)
                .map(|held| held.tab.clone())
                .collect()
        };
        assert_eq!(on(&opening, "here"), [Some(tab("a")), Some(tab("b"))]);
        opening.release("here", "a");
        // It is not offered again, and still held back.
        opening.decline("here", "b");
        opening.set(String::new, nothing());
        let (mut opening, _) = Opening::load(dir.path());
        assert!(opening.is_held("here", "b") && !opening.is_held("here", "a"));
        assert_eq!(on(&opening, "here"), [None]);
        assert_eq!(on(&opening, "there"), [Some(tab("a"))]);
        opening.release("here", "b");
        opening.release("there", "a");
        opening.set(String::new, nothing());
        assert!(!file.exists());
    }
}
