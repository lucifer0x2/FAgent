//! Shots of the projects in memory: the list, and the question before one with tabs is unloaded.
//! What they show is made up. The backend still tells of the real, tiny projects, so its last
//! word is replaced before every shot.
use crate::{
    support,
    window::{listed, loaded, Window, POINTS, SMALLEST},
};
use fagent_desktop::{
    board::Document,
    memory::Usage,
    settings::Settings,
    source::{Design, ProjectRef},
    tab::Tab,
};
use fagent_server::embed::{ResidentMemory, ResidentProject};
use fagent_storage::Store;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

pub const SHOTS: &[&str] = &[
    "memory",
    "memory-empty",
    "memory-question",
    "memory-question-tabs",
    "memory-small",
    "memory-small-empty",
    "memory-small-question",
    "memory-small-question-tabs",
    "memory-long",
    "memory-long-question",
];

/// In MB. The first and the third are open.
const PROJECTS: [(&str, &str, u64); 4] = [
    ("storefront", "Storefront", 148),
    (
        "guidelines",
        "Internationalization guidelines, second edition",
        96,
    ),
    ("night-train", "Night train", 74),
    ("harbor", "Harbor", 38),
];
const MB: u64 = 1024 * 1024;

pub fn shots(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    let storage = Store::open(&root).unwrap().into();
    support::seed(&storage, 9);
    support::empty(&storage, PROJECTS[1].0, PROJECTS[1].1);
    drop(storage);
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings);
    window.until("the database opens", listed);
    let find = |window: &Window, slug: &str| -> ProjectRef {
        let projects = window.core.projects().unwrap().as_ref().unwrap();
        let project = projects.iter().find(|project| project.slug == slug);
        project.unwrap().clone()
    };
    let projects = PROJECTS.map(|(slug, _, megabytes)| (find(&window, slug), megabytes));
    for index in [2, 0] {
        window.core.open(projects[index].0.clone());
        window.until("the board loads", loaded);
    }
    let sizes = projects.iter();
    let usage = usage(sizes.map(|(project, megabytes)| (project.project_id.clone(), *megabytes)));
    for (size, prefix) in [(POINTS, "memory"), (SMALLEST, "memory-small")] {
        window.resize(size);
        let name = |rest: &str| format!("{prefix}{rest}");
        let list = |window: &mut Window, usage: &Usage| {
            window.told = Some(usage.clone());
            window.settle();
        };
        list(&mut window, &usage);
        window.press("Memory in use");
        window.point_at("Unload Storefront from memory");
        window.save_if(wanted(&name("")), path(&name("")));
        window.press("Unload Storefront from memory");
        window.save_if(wanted(&name("-question")), path(&name("-question")));
        window.press("Cancel");

        list(&mut window, &Usage::default());
        window.save_if(wanted(&name("-empty")), path(&name("-empty")));

        // One project in several tabs, as there will be: today a second one takes its messages
        // from the first.
        list(&mut window, &usage);
        let front = window.core.active.unwrap();
        let open = window.core.tabs.len();
        for page in ["home", "components", "home", "components", "home"] {
            let tab = another(&window.core.tabs[front], page);
            window.core.tabs.push(tab);
        }
        window.press("Unload Storefront from memory");
        let shot = name("-question-tabs");
        window.save_if(wanted(&shot), path(&shot));
        window.press("Cancel");
        window.core.tabs.truncate(open);
        window.press("Memory in use");
    }
    long(&mut window, wanted, path);
    window.core.quit();
}

/// More projects than the list has room for in the smallest window, and the name of one that
/// fits nowhere.
fn long(window: &mut Window, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    window.resize(SMALLEST);
    let open = window.core.active.unwrap();
    let id = window.core.tabs[open].project.clone();
    let name = "Storefront checkout, payments and returns for every market";
    window.core.tabs[open] = Tab::new(id.clone(), name.into());
    let others = (1..12).map(|index| (format!("project-{index}"), 1300 >> index));
    let projects = std::iter::once((id, 1234)).chain(others);
    window.told = Some(usage(projects));
    window.settle();
    window.press("Memory in use");
    window.point_at("project-3, ");
    window.save_if(wanted("memory-long"), path("memory-long"));
    window.press("Unload Storefront checkout");
    window.save_if(wanted("memory-long-question"), path("memory-long-question"));
    window.press("Cancel");
}

fn usage(projects: impl Iterator<Item = (String, u64)>) -> Usage {
    let projects = projects.map(|(project_id, megabytes)| ResidentProject {
        project_id,
        bytes: megabytes * MB,
    });
    Usage::new(ResidentMemory {
        projects: projects.collect(),
        ..ResidentMemory::default()
    })
}

/// A second tab of the same project, on another page.
fn another(tab: &Tab, page: &str) -> Tab {
    let view = tab.document().unwrap().view().clone();
    let document = Document::read(Design::Shared(view)).unwrap();
    let mut other = Tab::new(tab.project.clone(), document.name.clone());
    other.receive(Arc::new(document));
    other.run(Instant::now());
    other.show_page(page);
    other
}
