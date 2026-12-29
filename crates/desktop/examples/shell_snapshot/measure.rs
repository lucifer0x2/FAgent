//! Shots of the size and the distances of a selected node, at every kind of place and zoom.
use crate::{
    support,
    window::{listed, loaded, Window},
};
use fagent_desktop::{board::Camera, settings::Settings};
use fagent_storage::Store;
use std::path::{Path, PathBuf};

/// A shot, the node in it, the zoom, and the point of the window that is over the node's middle.
const LOOKS: &[(&str, &str, f64, [f64; 2])] = &[
    ("measure", "price", 1.0, MIDDLE),
    ("measure-instance", "row-1/row-title", 2.0, MIDDLE),
    ("measure-edge", "banner", 1.0, [710.0, 300.0]),
    ("measure-out", "sticker", 1.0, [660.0, 300.0]),
    ("measure-short", "back", 1.0, [560.0, 300.0]),
    ("measure-short-low", "back", 0.34, [560.0, 300.0]),
    // Its lower edge is near the zoom controls, then beside them.
    ("measure-above", "tabs", 1.0, [710.0, 738.0]),
    ("measure-beside", "tabs", 1.0, [600.0, 806.0]),
    ("measure-inside", "card", 4.0, MIDDLE),
    ("measure-dark", "moon", 1.0, MIDDLE),
    // Both distances beside a node too small to keep them apart, then no place left of it.
    ("measure-tiny", "icon", 0.1, MIDDLE),
    ("measure-tiny-card", "mark", 1.0, [290.0, 400.0]),
    // The badge finds no place but beside the node.
    ("measure-end", "back", 1.0, [560.0, 781.0]),
    ("measure-low", "price", 0.1, MIDDLE),
    ("measure-high", "row-0/dot", 8.0, MIDDLE),
    ("measure-frame", "screen", 0.6, MIDDLE),
    // No room below, and its name above.
    ("measure-frame-inside", "screen", 0.34, [710.0, 630.0]),
    ("measure-frame-low", "screen", 0.1, MIDDLE),
];

/// Of the board that no card covers.
const MIDDLE: [f64; 2] = [710.0, 420.0];

/// Where the board begins in the window.
const TOP_BAR: f64 = 58.0;

pub fn is_shot(name: &str) -> bool {
    LOOKS.iter().any(|look| look.0 == name)
}

pub fn shots(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::measures(&Store::open(&root).unwrap().into());
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings);
    window.until("the database opens", listed);
    let project = window.core.projects().unwrap().as_ref().unwrap()[0].clone();
    window.core.open(project);
    window.until("the board loads", loaded);
    let tab = window.core.active.unwrap();
    for (name, node, zoom, at) in LOOKS {
        if !wanted(name) {
            continue;
        }
        let tab = &mut window.core.tabs[tab];
        tab.select(Some((*node).into()));
        let [x, y, width, height] = tab.shape(node).expect("a drawn node").rect;
        tab.camera = Camera {
            zoom: *zoom,
            x: at[0] - (x + width / 2.0) * zoom,
            y: at[1] - TOP_BAR - (y + height / 2.0) * zoom,
        };
        window.save(path(name));
    }
    window.core.quit();
}
