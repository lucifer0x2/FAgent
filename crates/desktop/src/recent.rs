//! When each project was last opened in this app (`recent.json`), for the library's order.
use crate::files;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const FILE: &str = "recent.json";
/// Projects remembered over all connections; the ones not opened for longest go first.
const LIMIT: usize = 1000;

/// Project ID to Unix seconds.
pub type Opened = BTreeMap<String, u64>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Recent {
    /// By [`crate::session::Session::connection`], which the project IDs belong to.
    connections: BTreeMap<String, Opened>,
}

impl Recent {
    /// A missing or unreadable file is an empty one: it is only a convenience.
    pub fn load(dir: &Path) -> Self {
        files::read(&dir.join(FILE))
            .inspect_err(|error| eprintln!("recent projects: {error}"))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        files::write(&dir.join(FILE), self)
    }

    pub fn on(&self, connection: &str) -> &Opened {
        static NONE: Opened = Opened::new();
        self.connections.get(connection).unwrap_or(&NONE)
    }

    pub fn opened(&mut self, connection: &str, project: &str, at: u64) {
        let projects = self.connections.entry(connection.to_owned()).or_default();
        projects.insert(project.to_owned(), at);
        self.trim();
    }

    fn trim(&mut self) {
        let mut times: Vec<u64> = self
            .connections
            .values()
            .flat_map(|projects| projects.values().copied())
            .collect();
        if times.len() <= LIMIT {
            return;
        }
        times.sort_unstable_by(|a, b| b.cmp(a));
        let oldest = times[LIMIT - 1];
        for projects in self.connections.values_mut() {
            projects.retain(|_, at| *at >= oldest);
        }
        self.connections.retain(|_, projects| !projects.is_empty());
    }
}

/// Unix seconds.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_remembered_per_connection_and_over_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Recent::load(dir.path()), Recent::default());
        let mut recent = Recent::default();
        recent.opened("sqlite a", "p", 10);
        recent.opened("sqlite a", "p", 20);
        recent.opened("sqlite b", "p", 15);
        recent.save(dir.path()).unwrap();
        let recent = Recent::load(dir.path());
        assert_eq!(recent.on("sqlite a").get("p"), Some(&20));
        assert_eq!(recent.on("sqlite b").get("p"), Some(&15));
        assert!(recent.on("sqlite c").is_empty());
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        assert_eq!(Recent::load(dir.path()), Recent::default());
    }

    #[test]
    fn the_file_keeps_the_latest_projects_only() {
        let mut recent = Recent::default();
        recent.opened("old", "first", 1);
        for at in 0..LIMIT as u64 {
            recent.opened("new", &format!("project-{at}"), 100 + at);
        }
        assert!(recent.on("old").is_empty());
        assert!(!recent.connections.contains_key("old"));
        assert_eq!(recent.on("new").len(), LIMIT);
        recent.opened("new", "latest", 5000);
        assert_eq!(recent.on("new").len(), LIMIT);
        assert!(recent.on("new").contains_key("latest"));
        assert!(!recent.on("new").contains_key("project-0"));
    }
}
