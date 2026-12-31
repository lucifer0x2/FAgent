//! The app shell drawn offscreen: the same state, UI and renderer as the window, on synthetic
//! projects in a temporary data root, saved as PNG files to look at. It opens no window, no
//! tray and no server.
//!
//! `cargo run -p fagent-desktop --example shell_snapshot -- <directory> [--1x] [name…]`
mod agents;
#[path = "../../tests/support/fake_agents.rs"]
mod fake_agents;
mod measure;
mod memory;
mod settings;
mod stories;
#[path = "../support/mod.rs"]
mod support;
mod window;

use fagent_desktop::{service::Status, settings::Settings, ui::Section};
use fagent_storage::Store;
use std::path::PathBuf;
use window::{covered, listed, loaded, Window, SCALE};

/// What `main` can draw; name some after the directory to draw only those.
const SHOTS: &[&str] = &[
    "library",
    "library-loading",
    "library-no-match",
    "library-menu",
    "library-long",
    "first-launch",
    "first-launch-mcp",
    "empty-server",
    "board",
    "selection",
    "zoom-menu",
    "inspector-text",
    "inspector-paint",
    "inspector-names",
    "inspector-copied",
    "inspector-hidden",
    "instance",
    "component",
    "layers",
    "frames",
    "effects",
    "effects-turned",
    "vector",
    "vector-parts",
    "vector-component",
    "vector-instance",
    "vector-changes",
    "vector-file",
    "tabs",
    "tabs-end",
    "tabs-small",
    "projects-menu",
    "settings",
    "settings-postgres",
    "settings-external",
    "settings-mcp-off",
    "settings-port-taken",
    "settings-confirm",
    "settings-failed",
    "settings-small",
    "settings-login-off",
    "locked",
    "measure",
    "measure-instance",
    "measure-edge",
    "measure-out",
    "measure-short",
    "measure-short-low",
    "measure-above",
    "measure-beside",
    "measure-inside",
    "measure-dark",
    "measure-tiny",
    "measure-tiny-card",
    "measure-end",
    "measure-low",
    "measure-high",
    "measure-frame",
    "measure-frame-inside",
    "measure-frame-low",
    "hover",
    "hover-turned",
    "hover-far",
    "between-inside",
    "between-around",
    "between-one-axis",
    "between-below",
    "between-two-axes",
    "between-overlap",
    "between-tiny",
    "spacing-row",
    "spacing-column",
    "spacing-wrap",
    "spacing-turned",
    "spacing-low",
    "board-menu",
    "dev-mode",
    "dev-mode-off",
    "dev-mode-small",
    "dev-mode-small-off",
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
    "broken",
    "settings-check",
    "agents",
    "agents-mcp-off",
    "agents-mcp-off-other",
    "agents-unsure",
    "agents-looking",
    "agents-working",
    "agents-installed",
    "agents-removed",
    "agents-other",
    "agents-off",
    "agents-question",
    "agents-no-command",
    "agents-no-command-installed",
    "agents-unreadable",
    "agents-failed",
    "agents-typed",
    "agents-external",
    "agents-viewer",
    "agents-unreached",
    "agents-small",
];

fn main() {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(
        args.next()
            .expect("usage: shell_snapshot <directory> [--1x] [name…]"),
    );
    let mut names: Vec<String> = args.filter_map(|name| name.into_string().ok()).collect();
    if let Some(at) = names.iter().position(|name| name == "--1x") {
        names.remove(at);
        SCALE.set(1.0).unwrap();
    }
    assert!(
        names.iter().all(|name| SHOTS.contains(&name.as_str())),
        "the names are {SHOTS:?}"
    );
    let wanted = |name: &str| names.is_empty() || names.iter().any(|n| n == name);
    let path = |name: &str| out.join(format!("{name}.png"));
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (config, root) = (dir.path().join("config"), dir.path().join("data"));
    support::seed(&Store::open(&root).unwrap().into(), 9);
    let settings = Settings {
        data_root: Some(root.clone()),
        ..Settings::default()
    };

    if ["first-launch", "first-launch-mcp", "empty-server"]
        .iter()
        .any(|name| wanted(name))
    {
        let empty = Settings {
            data_root: Some(dir.path().join("empty")),
            ..Settings::default()
        };
        let mut window = Window::open(&dir.path().join("first"), empty);
        window.until("the database opens", listed);
        window.save_if(wanted("first-launch"), path("first-launch"));
        // The same page once MCP runs, and as another server's: only their status differs.
        window.core.status.listener = Some("http://127.0.0.1:3847".into());
        window.save_if(wanted("first-launch-mcp"), path("first-launch-mcp"));
        window.core.status = Status {
            live_updates: true,
            ..Status::default()
        };
        window.core.settings.external_url = "https://viewer.example.com".into();
        window.save_if(wanted("empty-server"), path("empty-server"));
        window.core.quit();
    }
    if wanted("settings-mcp-off") {
        let none = Settings {
            data_root: Some(dir.path().join("none")),
            ..Settings::default()
        };
        let mut window = Window::open(&dir.path().join("off"), none);
        window.until("the database opens", listed);
        // Shows the default folder; nothing opens it.
        window.form(&Settings::default());
        window.save(path("settings-mcp-off"));
        window.core.quit();
    }

    if wanted("broken") || wanted("settings-check") {
        stories::broken(&dir.path().join("broken"), &wanted, &path);
    }
    if wanted("inspector-names") || wanted("inspector-copied") {
        stories::token_names(&dir.path().join("tokens"), &wanted, &path);
    }
    if SHOTS.iter().any(|n| n.starts_with("vector") && wanted(n)) {
        stories::icons(&dir.path().join("icons"), &wanted, &path);
    }
    if wanted("effects") || wanted("effects-turned") {
        stories::effects(&dir.path().join("effects"), &wanted, &path);
    }
    if wanted("library-long") {
        stories::long_library(&dir.path().join("long"), path("library-long"));
    }

    if ["tabs", "tabs-end", "tabs-small"]
        .iter()
        .any(|name| wanted(name))
    {
        stories::many_tabs(&dir.path().join("tabs"), &wanted, &path);
    }

    if SHOTS.iter().any(|n| measure::is_shot(n) && wanted(n)) {
        measure::shots(&dir.path().join("measure"), &wanted, &path);
    }
    if agents::SHOTS.iter().any(|name| wanted(name)) {
        agents::shots(&dir.path().join("agents"), &wanted, &path);
    }
    if memory::SHOTS.iter().any(|name| wanted(name)) {
        memory::shots(&dir.path().join("memory"), &wanted, &path);
    }

    stories::opened_before(&root, &settings)
        .save(&config)
        .unwrap();
    let mut window = Window::open(&config, settings.clone());
    window.save_first(wanted("library-loading"), path("library-loading"));
    window.until("the database opens", listed);
    let project = |window: &Window, slug: &str| {
        let projects = window.core.projects().unwrap().as_ref().unwrap();
        let project = projects.iter().find(|project| project.slug == slug);
        project.unwrap().clone()
    };
    for slug in ["field-notes", "storefront"] {
        let project = project(&window, slug);
        window.core.open(project);
    }
    window.until("the board loads", loaded);
    if ["library", "library-menu", "library-no-match"]
        .iter()
        .any(|name| wanted(name))
    {
        let board = window.core.active.take();
        window.until("the covers are drawn", covered);
        window.save_if(wanted("library"), path("library"));
        if wanted("library-menu") {
            window.click(1207.0, 146.0);
            window.save(path("library-menu"));
            window.click(720.0, 800.0);
        }
        window.core.ui.search = "zebra".into();
        window.save_if(wanted("library-no-match"), path("library-no-match"));
        window.core.ui.search.clear();
        window.core.active = board;
    }
    window.save_if(wanted("board"), path("board"));
    let tab = window.core.active.unwrap();
    window.core.tabs[tab].select(Some("details".into()));
    window.save_if(wanted("selection"), path("selection"));
    if wanted("zoom-menu") {
        // The zoom percentage in the pill under the board, then away from the menu.
        window.click(737.0, 805.0);
        window.save(path("zoom-menu"));
        window.click(714.0, 100.0);
        window.core.tabs[tab].select(Some("details".into()));
    }
    for (name, node) in [
        ("inspector-text", "details-title"),
        ("inspector-paint", "details-buy"),
    ] {
        window.core.tabs[tab].select(Some(node.into()));
        window.save_if(wanted(name), path(name));
    }
    window.core.tabs[tab].inspector_hidden = true;
    window.save_if(wanted("inspector-hidden"), path("inspector-hidden"));
    window.core.tabs[tab].inspector_hidden = false;
    // A node four levels down: the layers card opens to it, and only to it.
    window.core.tabs[tab].select(Some("details-metric-1-value".into()));
    window.core.tabs[tab].focus("details-metric-1-value".into());
    window.save_if(wanted("layers"), path("layers"));
    if wanted("projects-menu") {
        // The header of the pages card.
        window.click(150.0, 105.0);
        window.save(path("projects-menu"));
        window.click(150.0, 105.0);
    }
    if wanted("frames") {
        // Frames of several sizes, in rows.
        let page = window.core.tabs[tab].page().map(|page| page.id.clone());
        window.core.tabs[tab].show_page("home");
        window.until("the page loads", loaded);
        window.save(path("frames"));
        window.core.tabs[tab].show_page(&page.unwrap());
    }
    if wanted("instance") || wanted("component") {
        let page = window.core.tabs[tab].page().map(|page| page.id.clone());
        window.core.tabs[tab].reveal("screen-1-card-1");
        window.until("the page loads", loaded);
        window.save_if(wanted("instance"), path("instance"));
        // The link in the inspector, to a component on another page.
        window.press("Go to component Card");
        window.until("the page loads", loaded);
        window.save_if(wanted("component"), path("component"));
        window.core.tabs[tab].show_page(&page.unwrap());
    }
    settings::page(&mut window, &settings, &wanted, &path);

    if wanted("locked") || wanted("settings-failed") {
        // A second app on the same root meets the lock of the first.
        let mut blocked = Window::open(&dir.path().join("other"), settings);
        blocked.until("the lock is reported", |core| {
            !core.is_local() && core.is_blocked()
        });
        blocked.save_if(wanted("locked"), path("locked"));
        blocked.core.show_settings(Section::Database);
        blocked.press("Apply changes");
        blocked.until("the lock is reported again", |core| {
            let form = core.ui.settings.as_ref();
            form.is_some_and(|form| !form.is_applying())
        });
        blocked.save_if(wanted("settings-failed"), path("settings-failed"));
        blocked.core.quit();
    }
    window.core.quit();
}
