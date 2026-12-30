//! Shots that need projects of their own.
use crate::{
    support,
    window::{covered, listed, loaded, Window, SMALLEST},
};
use fagent_desktop::{
    backend::Message,
    recent::{self, Recent},
    session::Session,
    settings::Settings,
    source::{Finding, SourceError},
    ui::{Notice, Offer, Section},
};
use fagent_storage::Store;
use std::path::{Path, PathBuf};

/// When each project was last opened, over the last week; one never was.
pub fn opened_before(root: &Path, settings: &Settings) -> Recent {
    let store = Store::open(root).unwrap();
    let (mut recent, now) = (Recent::default(), recent::now());
    let (hour, day) = (3600, 86_400);
    let ages = [3 * hour, 26 * hour, 2 * day, 4 * day, 8 * day];
    for (project, age) in store.list_projects().unwrap().iter().zip(ages) {
        let connection = Session::connection(settings);
        recent.opened(&connection, &project.project_id, now - age);
    }
    recent
}

/// Token and style names that are longer than their rows: a row pointed at, and one just copied
/// with the pointer on another.
pub fn token_names(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::tokens(&Store::open(&root).unwrap().into());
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
    // Opens the frame in the layers card, which shows an icon for each kind of node.
    window.core.tabs[tab].select(Some("swatch".into()));
    window.frame();
    window.core.tabs[tab].select(Some("card".into()));
    for (name, press, over) in [
        ("inspector-names", None, "Copy Fill"),
        ("inspector-copied", Some("Copy Fill"), "Copy Stroke"),
    ] {
        if !wanted(name) {
            continue;
        }
        if let Some(press) = press {
            window.press(press);
        }
        window.point_at(over);
        window.save(path(name));
    }
    window.core.quit();
}

/// Icons in the inspector and the layers: an outline, one in several colors with the pointer on
/// one of its entries, a component, and what instances change on it.
pub fn icons(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::icons(&Store::open(&root).unwrap().into());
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
    for (name, node, over) in [
        ("vector", "seal", None),
        ("vector-parts", "flag", Some("Copy Path 5")),
        ("vector-instance", "find", None),
        ("vector-changes", "submit", None),
        ("vector-file", "bookmark", None),
        // The link leads to the icon, on another page and inside a frame.
        ("vector-component", "find", Some("Go to component Search")),
    ] {
        if !wanted(name) {
            continue;
        }
        window.events = vec![egui::Event::PointerGone];
        window.core.tabs[tab].reveal(node);
        match over {
            Some(link) if link.starts_with("Go") => {
                window.press(link);
                window.until("the page loads", loaded);
            }
            Some(row) => window.point_at(row),
            None => {}
        }
        window.save(path(name));
    }
    window.core.quit();
}

/// Effects on the board, with a pane of glass in the inspector, and with a turned image selected.
pub fn effects(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::effects(&Store::open(&root).unwrap().into());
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
    for (name, node) in [("effects", "bar"), ("effects-turned", "photo")] {
        window.core.tabs[tab].select(Some(node.into()));
        window.save_if(wanted(name), path(name));
    }
    window.core.quit();
}

/// Many projects without frames in the smallest window, scrolled by a part of a row.
pub fn long_library(dir: &Path, path: PathBuf) {
    let root = dir.join("data");
    let store = Store::open(&root).unwrap().into();
    for index in 1..=40 {
        let name = match index % 8 {
            0 => format!("Internationalization guidelines, part {index}"),
            3 => format!("Q{index}"),
            _ => format!("Project {index}"),
        };
        support::empty(&store, &format!("project-{index}"), &name);
    }
    drop(store);
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::sized(&dir.join("config"), settings, SMALLEST);
    window.until("the database opens", listed);
    window.frame();
    window.events = vec![
        egui::Event::PointerMoved(egui::pos2(400.0, 400.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    window.until("the covers are read", covered);
    window.save(path);
    window.core.quit();
}

/// More open projects than the bar has room for: at the end, in the middle with the pointer on
/// a cut name, and in the smallest window.
pub fn many_tabs(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    let store = Store::open(&root).unwrap().into();
    for (index, name) in [
        "Storefront checkout and payments",
        "Field notes",
        "Internationalization guidelines",
        "Delivery tracking for couriers",
        "Icons",
        "Onboarding flow, second round",
        "Warehouse dashboard",
        "Loyalty program and rewards",
        "Support console",
    ]
    .iter()
    .enumerate()
    {
        support::empty(&store, &format!("project-{index}"), name);
    }
    drop(store);
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings);
    window.until("the database opens", listed);
    let projects = window.core.projects().unwrap().as_ref().unwrap().clone();
    for project in projects {
        window.core.open(project);
    }
    window.until("the project in front loads", loaded);
    window.save_if(wanted("tabs-end"), path("tabs-end"));
    if wanted("tabs") {
        window.core.active = Some(4);
        window.frame();
        window.settle();
        window.events = vec![egui::Event::PointerMoved(egui::pos2(713.0, 29.0))];
        window.save(path("tabs"));
    }
    if wanted("tabs-small") {
        window.events = vec![egui::Event::PointerGone];
        window.resize(SMALLEST);
        window.save(path("tabs-small"));
    }
    window.core.quit();
}

/// A project that made the app panic, with what the check found in it and one that was not opened
/// again; and the switch of the check, at the end of the settings.
pub fn broken(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::tokens(&Store::open(&root).unwrap().into());
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings.clone());
    window.until("the database opens", listed);
    let project = window.core.projects().unwrap().as_ref().unwrap()[0].clone();
    let id = project.project_id.clone();
    window.core.open(project);
    window.until("the board loads", loaded);
    let message = "Expected a number or one of fill and hug, but the stored value is a list";
    let finding = Finding {
        revision: 1,
        error: SourceError::new("VALIDATION_FAILED", message),
        field: Some("width".into()),
        node: Some("card".into()),
    };
    let found = Message::Found {
        project: id,
        finding,
    };
    window.core.receive(found, None);
    let front = window.core.active.unwrap();
    let mut tab = window.core.tabs[front].saved();
    tab.name = "Storefront".into();
    let text = "“Storefront” was not opened again: FAgent ended last time before it was on screen.";
    window.core.ui.notices.push(Notice {
        text: text.into(),
        project: Some("another".into()),
        offer: Some(Offer::Open { tab }),
    });
    window.core.tabs[front].fail();
    window.save_if(wanted("broken"), path("broken"));
    window.core.ui.notices.clear();
    window.form(&settings);
    window.scroll_to(Section::Database);
    window.save_if(wanted("settings-check"), path("settings-check"));
    window.core.quit();
}
