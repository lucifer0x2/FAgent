//! The session the spike restores: active tab and every tab's camera, saved on Quit to
//! the OS config dir (`directories`), or to `FAGENT_DESKTOP_CONFIG_DIR` when set (tests
//! and measurements point it at a temporary directory).
use crate::tabs::{Camera, Tabs};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const FILE: &str = "spike-session.json";

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub active: usize,
    /// Tab title → camera.
    pub cameras: Vec<(String, Camera)>,
}

pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("FAGENT_DESKTOP_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    directories::ProjectDirs::from("", "", "FAgent").map(|d| d.config_dir().to_path_buf())
}

impl Session {
    pub fn of(tabs: &Tabs) -> Self {
        Self {
            active: tabs.active,
            cameras: tabs
                .list
                .iter()
                .map(|t| (t.title.clone(), t.camera))
                .collect(),
        }
    }

    pub fn load() -> Option<Self> {
        let bytes = std::fs::read(config_dir()?.join(FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let dir = config_dir().ok_or("no config dir")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(FILE);
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Applies cameras by tab title (unknown titles are dropped) and the active tab.
    pub fn apply(&self, tabs: &mut Tabs) {
        for (title, camera) in &self.cameras {
            if let Some(tab) = tabs.list.iter_mut().find(|t| &t.title == title) {
                tab.camera = *camera;
                tab.placed = true;
            }
        }
        tabs.select(self.active);
    }
}
