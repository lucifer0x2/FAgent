//! Shots of the size and the distances of a selected node, at every kind of place and zoom, and of
//! what the pointer on another node, or on the selected one, adds to them.
use crate::{
    support,
    window::{listed, loaded, Window, POINTS, SMALLEST},
};
use fagent_desktop::{board::Camera, session::DevMode, settings::Settings};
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

/// A shot, the selected node, the one under the pointer and where in it that is, as a share of its
/// box, the zoom, and the node that is in the middle.
type Pointed = (
    &'static str,
    Option<&'static str>,
    (&'static str, [f64; 2]),
    f64,
    &'static str,
);

const POINTED: &[Pointed] = &[
    ("hover", None, ("price", CENTER), 1.0, "price"),
    ("hover-turned", Some("moon"), ("seat", CENTER), 1.0, "night"),
    // In another frame there is only the outline.
    ("hover-far", Some("back"), ("moon", CENTER), 0.7, "offer"),
    (
        "between-inside",
        Some("price"),
        ("card", [0.97, 0.5]),
        1.0,
        "card",
    ),
    // The other way round: the pointer is on what is in the selected node.
    (
        "between-around",
        Some("card"),
        ("row-0/dot", CENTER),
        1.0,
        "card",
    ),
    (
        "between-one-axis",
        Some("chip-0"),
        ("chip-1", CENTER),
        2.0,
        "chips",
    ),
    (
        "between-below",
        Some("chips"),
        ("card", [0.97, 0.3]),
        1.0,
        "chips",
    ),
    (
        "between-two-axes",
        Some("back"),
        ("offer", [0.8, 0.8]),
        1.0,
        "banner",
    ),
    (
        "between-overlap",
        Some("banner"),
        ("offer", [0.8, 0.8]),
        1.0,
        "banner",
    ),
    (
        "between-tiny",
        Some("icon"),
        ("more-0", [0.5, 0.7]),
        0.2,
        "more-0",
    ),
    (
        "spacing-row",
        Some("row-0"),
        ("row-0", [0.5, 0.1]),
        2.0,
        "row-0",
    ),
    (
        "spacing-column",
        Some("card"),
        ("card", [0.9, 0.05]),
        1.0,
        "card",
    ),
    (
        "spacing-wrap",
        Some("chips"),
        ("chips", [0.98, 0.5]),
        1.5,
        "chips",
    ),
    (
        "spacing-turned",
        Some("ticket"),
        ("ticket", [0.35, 0.5]),
        1.5,
        "ticket",
    ),
    (
        "spacing-low",
        Some("chips"),
        ("chips", [0.98, 0.5]),
        0.25,
        "chips",
    ),
];

const CENTER: [f64; 2] = [0.5, 0.5];

/// The menu of a right click.
const MENU: &str = "board-menu";

/// The pill under the board with Dev Mode on and off, then in the smallest window with the pointer on
/// the switch.
const DEV_MODE: [&str; 4] = [
    "dev-mode",
    "dev-mode-off",
    "dev-mode-small",
    "dev-mode-small-off",
];

/// Of the board that no card covers.
const MIDDLE: [f64; 2] = [710.0, 420.0];

/// Where the board begins in the window.
const TOP_BAR: f64 = 58.0;

pub fn is_shot(name: &str) -> bool {
    let looks = LOOKS.iter().map(|look| look.0);
    let mut names = looks.chain(POINTED.iter().map(|look| look.0));
    name == MENU || DEV_MODE.contains(&name) || names.any(|own| own == name)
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
    for (name, selected, (under, share), zoom, middle) in POINTED {
        if !wanted(name) {
            continue;
        }
        let tab = &mut window.core.tabs[tab];
        tab.select(selected.map(str::to_owned));
        let [x, y, width, height] = tab.shape(middle).expect("a drawn node").rect;
        tab.camera = Camera {
            zoom: *zoom,
            x: MIDDLE[0] - (x + width / 2.0) * zoom,
            y: MIDDLE[1] - TOP_BAR - (y + height / 2.0) * zoom,
        };
        let [x, y, width, height] = tab.shape(under).expect("a drawn node").rect;
        let (x, y) = tab
            .camera
            .canvas(x + width * share[0], y + height * share[1]);
        assert_eq!(tab.hit_at(x, y).as_deref(), Some(*under), "{name}");
        let at = egui::pos2(x as f32, (y + TOP_BAR) as f32);
        window.events = vec![egui::Event::PointerMoved(at)];
        window.save(path(name));
        window.events = vec![egui::Event::PointerGone];
    }
    if wanted(MENU) {
        let tab = &mut window.core.tabs[tab];
        tab.select(None);
        let [x, y, ..] = tab.shape("row-0/dot").expect("a drawn node").rect;
        tab.camera = Camera {
            zoom: 1.0,
            x: 560.0 - x,
            y: 300.0 - TOP_BAR - y,
        };
        window.settle();
        window.click_with(egui::PointerButton::Secondary, 570.0, 312.0);
        window.save(path(MENU));
    }
    for (index, name) in DEV_MODE.into_iter().enumerate() {
        if !wanted(name) {
            continue;
        }
        let is_small = index >= 2;
        window.resize(if is_small { SMALLEST } else { POINTS });
        window.core.ui.dev_mode = DevMode(index % 2 == 0);
        let tab = &mut window.core.tabs[tab];
        tab.select(Some("price".into()));
        let [x, y, ..] = tab.shape("card").expect("a drawn node").rect;
        let at = if is_small {
            [309.0, 180.0]
        } else {
            [540.0, 300.0]
        };
        tab.camera = Camera {
            zoom: 1.0,
            x: at[0] - x,
            y: at[1] - TOP_BAR - y,
        };
        window.settle();
        if is_small {
            window.point_at("Dev Mode");
        } else {
            // On the card, beside what is in it.
            let at = egui::pos2(at[0] as f32 + 330.0, at[1] as f32 + 100.0);
            window.events = vec![egui::Event::PointerMoved(at)];
        }
        window.save(path(name));
        window.events = vec![egui::Event::PointerGone];
    }
    window.core.quit();
}
