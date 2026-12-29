//! The app's state behind its window: the locked data root, "Connect to it", the tray's MCP
//! switch and the session, through the same messages and actions the window uses.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    backend::Message,
    core::Core,
    lod::Preset,
    secrets::{MemorySecrets, SecretStore},
    service::ApplyError,
    session::Session,
    settings::{Draft, Mode, Settings},
    ui::{self, Action, Export, ExportFormat, Pick, Problem, Section},
};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use support::{
    app::{on, App},
    free_port, started, Mcp,
};

#[test]
fn a_locked_root_connects_to_its_owner_and_the_next_launch_goes_back_there() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let port = free_port();
    let owner = agent.block_on(started(root.path(), Some(port)));
    let mcp = agent.block_on(Mcp::connect(&owner));
    let project = agent.block_on(mcp.project("owned"));

    let mut app = App::launch(config.path(), on(root.path()), vec![port]);
    app.until("the lock is reported", Core::is_blocked);
    let Some(Problem::Apply(ApplyError::Locked { servers, .. })) = app.core.problem() else {
        panic!("expected the locked root");
    };
    assert_eq!(*servers, [port]);
    app.core.act(Action::ConnectTo(port), None);
    app.until("the app reads the owner", |core| core.problem().is_none());
    assert_eq!(app.core.settings.mode, Mode::External);
    assert!(!app.core.is_local(), "no storage is open here");
    app.open_first();
    app.core.tabs[0].select(Some("text".into()));
    app.core.quit();

    // The connection and the tab come back; nothing was opened locally.
    let mut again = App::launch(config.path(), None, Vec::new());
    again.until("the tab is restored", |core| {
        core.tabs
            .first()
            .is_some_and(|tab| tab.document().is_some())
    });
    assert_eq!(again.core.tabs[0].project, project);
    assert_eq!(again.core.tabs[0].selection(), Some("text"));
    assert_eq!(again.core.active, Some(0));
    again.core.quit();
}

#[test]
fn the_mcp_switch_keeps_tabs_and_reports_a_port_that_is_taken() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = on(root.path()).unwrap();
    settings.mcp.port = free_port();
    let port = settings.mcp.port;
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("the database is open", Core::is_local);
    app.core.toggle_mcp();
    app.until("MCP is on", |core| core.status.listener.is_some());
    assert!(app.core.settings.mcp.enabled, "the switch is saved");
    app.core.act(Action::CopyMcpUrl, None);
    let url = app.core.take_clipboard().unwrap();
    assert_eq!(url, format!("http://127.0.0.1:{port}/mcp"));
    let mcp = agent.block_on(Mcp::at(&url));
    agent.block_on(mcp.project("mine"));
    app.open_first();

    app.core.toggle_mcp();
    app.until("MCP is off", |core| core.status.listener.is_none());
    assert_eq!(app.core.tabs.len(), 1);
    let _held = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    app.core.toggle_mcp();
    app.until("the port is reported", Core::port_problem);
    let notice = format!("Port {port} is in use by another process");
    assert_eq!(app.core.ui.notices, [notice]);
    assert_eq!(app.core.tabs.len(), 1, "what runs is untouched");
    assert!(!app.core.settings.mcp.enabled);

    // "Try again" with nothing to change still reads the list again.
    app.core.act(Action::Retry, None);
    assert!(app.core.projects().is_none());
    app.until("the list is read again", |core| core.projects().is_some());
    app.core.quit();
}

#[test]
fn the_level_of_detail_is_saved_without_touching_what_runs() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), on(root.path()), Vec::new());
    app.until("the database is open", Core::is_local);
    let status = app.core.status.clone();
    app.core.act(Action::Detail(Preset::Fast), None);
    assert_eq!(app.core.settings.detail, Preset::Fast);
    let saved = Settings::load(config.path()).unwrap();
    assert_eq!(saved, app.core.settings);
    // The project list and the memory are on their way from the launch.
    let settled = Instant::now() + Duration::from_millis(500);
    while let Some(left) = settled.checked_duration_since(Instant::now()) {
        let Ok(message) = app.messages.recv_timeout(left) else {
            break;
        };
        let applied = matches!(message, Message::Applied { .. });
        assert!(!applied, "nothing was applied again");
        app.core.receive(message, None);
    }
    assert_eq!(app.core.status, status);
    app.core.quit();
}

#[test]
fn an_export_is_saved_where_the_user_chose_and_a_failure_is_said() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = on(root.path()).unwrap();
    settings.mcp.enabled = true;
    settings.mcp.port = free_port();
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("MCP is on", |core| core.status.listener.is_some());
    let url = app.core.status.mcp_url().unwrap();
    let mcp = agent.block_on(Mcp::at(&url));
    let project = agent.block_on(mcp.project("mine"));
    app.open_first();

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Card.png");
    // The inspector's buttons, at their place in the design.
    app.core.tabs[0].select(Some("frame".into()));
    let link = app.click(1200.0, 239.0);
    let [Action::Copy(link)] = link.as_slice() else {
        panic!("a link is copied")
    };
    let origin = url.trim_end_matches("/mcp");
    assert_eq!(
        *link,
        format!("{origin}/?project={project}&page=page&frame=frame&node=frame")
    );
    let [Action::Pick(Pick::Export(export))] = &app.click(1300.0, 239.0)[..] else {
        panic!("a path is asked for")
    };
    let export = export.clone();
    assert_eq!(
        (export.format, export.file_name.as_str()),
        (ExportFormat::Png, "Card.png")
    );
    app.core.picked(Pick::Export(export.clone()), None);
    assert!(app.core.ui.exporting.is_none(), "the dialog was cancelled");

    // An agent commits while the dialog is open: the file shows what the board shows.
    let edited = agent.block_on(mcp.edit(&project, "#ff0000"));
    app.until("the edit is shown", |core| {
        core.tabs[0].document().unwrap().revision == edited
    });
    let mut pick = |export: &Export, path: &Path| {
        let pick = Pick::Export(export.clone());
        app.core.picked(pick, Some(path.to_path_buf()));
        assert!(app.core.ui.exporting.is_some());
        app.until("the export ends", |core| core.ui.exporting.is_none());
        app.core.ui.notices.pop().unwrap().text
    };
    assert_eq!(
        pick(&export, &path),
        format!("PNG saved to {}", path.display())
    );
    let decoder = png::Decoder::new(std::io::Cursor::new(std::fs::read(&path).unwrap()));
    let mut image = decoder.read_info().unwrap();
    assert_eq!((image.info().width, image.info().height), (320, 200));
    let mut pixels = vec![0; image.output_buffer_size().unwrap()];
    image.next_frame(&mut pixels).unwrap();
    assert_eq!(pixels[..3], [255, 0, 0], "the latest revision");

    let gone = Export {
        node: "gone".into(),
        ..export.clone()
    };
    let notice = pick(&gone, &folder.path().join("gone.png"));
    assert_eq!(
        notice,
        "PNG export failed: Node does not exist at this revision"
    );
    let notice = pick(&export, &folder.path().join("missing").join("Card.png"));
    assert!(notice.starts_with("PNG export failed: The file could not be written"));
    let files = std::fs::read_dir(folder.path()).unwrap().count();
    assert_eq!(files, 1, "a failure leaves nothing behind");
    app.core.quit();
}

#[test]
fn an_icon_is_selected_on_the_board_and_exported_from_the_inspector() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = on(root.path()).unwrap();
    settings.mcp.enabled = true;
    settings.mcp.port = free_port();
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("MCP is on", |core| core.status.listener.is_some());
    let mcp = agent.block_on(Mcp::at(&app.core.status.mcp_url().unwrap()));
    let project = agent.block_on(mcp.project("mine"));
    let revision = agent.block_on(mcp.icons(&project));
    app.open_first();
    app.until("the icons are shown", |core| {
        core.tabs[0].model.snapshot_revision() == Some(revision)
    });

    // The first pass moves the camera to the page.
    app.pass(Vec::new());
    assert_eq!(app.core.tabs[0].selection(), None);
    let folder = tempfile::tempdir().unwrap();
    for (node, x) in [("icon", 50.0), ("use", 130.0)] {
        let tab = &app.core.tabs[0];
        let frame = &tab.board().frames[0];
        let (left, top) = tab.camera.canvas(frame.x + x, frame.y + 130.0);
        // The board starts under the tab bar.
        let top = top + ui::TITLE_BAR;
        app.click(left as f32, top as f32);
        let tab = &app.core.tabs[0];
        assert_eq!(tab.selection(), Some(node));
        let bounds = tab.selected_bounds().unwrap();
        assert_eq!((bounds.width, bounds.height), (60.0, 60.0));
        for (button, format) in [(1300.0, ExportFormat::Png), (1370.0, ExportFormat::Svg)] {
            let [Action::Pick(Pick::Export(export))] = &app.click(button, 239.0)[..] else {
                panic!("a path is asked for")
            };
            assert_eq!((&*export.node, export.format), (node, format));
            let path = folder.path().join(&export.file_name);
            app.core
                .picked(Pick::Export(export.clone()), Some(path.clone()));
            app.until("the export ends", |core| core.ui.exporting.is_none());
            let notice = app.core.ui.notices.pop().unwrap().text;
            assert_eq!(
                notice,
                format!("{} saved to {}", format.name(), path.display())
            );
        }
    }
    // What is in such files: `tests/export.rs`.
    let files = std::fs::read_dir(folder.path()).unwrap();
    let mut files: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
    files.sort();
    assert_eq!(files, ["icon.png", "icon.svg", "use.png", "use.svg"]);
    app.core.quit();
}

/// A file as Google's icons are: 960 units, shown at 24.
#[test]
fn an_icon_from_a_file_is_on_the_board_and_in_the_inspector() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = on(root.path()).unwrap();
    settings.mcp.enabled = true;
    settings.mcp.port = free_port();
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("MCP is on", |core| core.status.listener.is_some());
    let mcp = agent.block_on(Mcp::at(&app.core.status.mcp_url().unwrap()));
    let project = agent.block_on(mcp.project("mine"));
    let path = "M200-120v-720h560v720L480-280 200-120Z";
    let file = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" height="24" viewBox="0 -960 960 960" width="24"><path d="{path}"/></svg>"#
    );
    std::fs::write(root.path().join("mine/inbox/bookmark.svg"), file).unwrap();
    let icon = serde_json::json!([{"op":"create_node","id":"bookmark","kind":"vector",
        "parentId":"frame","props":{"svg":"bookmark.svg","x":20,"y":100,"fill":"#2050d0"}}]);
    let revision = agent.block_on(mcp.batch(&project, icon));
    app.open_first();
    app.until("the icon is shown", |core| {
        core.tabs[0].model.snapshot_revision() == Some(revision)
    });

    // The first pass moves the camera to the page.
    app.pass(Vec::new());
    let tab = &app.core.tabs[0];
    let frame = &tab.board().frames[0];
    let (left, top) = tab.camera.canvas(frame.x + 32.0, frame.y + 112.0);
    app.click(left as f32, (top + ui::TITLE_BAR) as f32);
    let tab = &app.core.tabs[0];
    assert_eq!(tab.selection(), Some("bookmark"));
    let bounds = tab.selected_bounds().unwrap();
    assert_eq!((bounds.width, bounds.height), (24.0, 24.0));
    app.pass(Vec::new());
    for text in [
        "Vector",
        "24 px",
        "#2050D0",
        "960 × 960 at 0, -960",
        &format!("{} characters", path.len()),
        path,
    ] {
        assert!(app.texts.iter().any(|shown| shown == text), "{text}");
    }
    app.core.quit();
}

/// A project and its ID in a new data root, without a server.
fn project_in(root: &Path) {
    let store = fagent_storage::Store::open(root).unwrap();
    store.create_project("mine", "Mine").unwrap();
}

/// A project whose node `broken` has a width no batch could write. SQLite keeps the properties
/// as text, and the other width has as many letters.
fn damaged_in(root: &Path) {
    use fagent_storage::{BatchRequest, Storage, Store};
    let storage: Storage = Store::open(root).unwrap().into();
    let project = storage.create_project("mine", "Mine").unwrap();
    let node = |id: &str, kind: &str, parent: Option<&str>, props: serde_json::Value| serde_json::json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props});
    let side = |width: u32| serde_json::json!({"width":width,"height":80});
    let operations = serde_json::json!([
        node("page", "page", None, serde_json::json!({"name":"Home"})),
        node("frame", "frame", Some("page"), side(400)),
        node("bad", "frame", Some("page"), side(400)),
        node("broken", "rectangle", Some("bad"), side(4242)),
    ]);
    let request = BatchRequest {
        project_id: project.id().into(),
        expected_revision: Some(0),
        strict: false,
        idempotency_key: "seed".into(),
        operations: serde_json::from_value(operations).unwrap(),
    };
    project.apply_batch(request).unwrap();
    drop((project, storage));
    let file = root.join("mine").join("db.sql");
    let mut bytes = std::fs::read(&file).unwrap();
    let (sound, broken) = (b"\"width\":4242", b"\"width\":true");
    let found: Vec<_> = (0..bytes.len() - sound.len())
        .filter(|at| bytes[*at..].starts_with(sound))
        .collect();
    assert!(!found.is_empty(), "the width is stored as text");
    for at in found {
        bytes[at..at + broken.len()].copy_from_slice(broken);
    }
    std::fs::write(&file, bytes).unwrap();
}

#[test]
fn the_check_of_projects_turns_on_beside_open_tabs_and_leads_to_the_damage() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    damaged_in(root.path());
    let mut app = App::launch(config.path(), on(root.path()), Vec::new());
    app.open_first();
    let status = app.core.status.clone();
    app.frame();
    assert!(app.core.ui.notices.is_empty(), "off: nobody looks");
    let settings = Settings {
        validate_on_load: true,
        ..app.core.settings.clone()
    };
    let apply = Action::Apply {
        draft: Box::new(Draft::new(settings.clone())),
        login: None,
    };
    app.core.act(apply, None);
    app.until("the damage is found", |core| !core.ui.notices.is_empty());
    assert_eq!((app.core.tabs.len(), &app.core.status), (1, &status));
    assert_eq!(Settings::load(config.path()).unwrap(), settings);
    let notice = app.core.ui.notices[0].clone();
    assert!(notice.text.starts_with("“Mine” has damaged data: "));
    assert!(notice.text.ends_with("(VALIDATION_FAILED, width)"));

    // The button of the notice, from the library.
    app.core.act(Action::Select(None), None);
    let (project, node) = (notice.project.unwrap(), "broken".to_owned());
    assert_eq!(notice.offer, Some(ui::Offer::Show { node: node.clone() }));
    app.core.act(Action::Show { project, node }, None);
    assert_eq!(app.core.active, Some(0));
    assert_eq!(app.core.tabs[0].selection(), Some("broken"));

    // It goes with the tab. The project stays in memory, and what is known of it is told again.
    app.core.close(0, None);
    assert!(app.core.ui.notices.is_empty());
    app.open_first();
    app.until("it is told again", |core| core.ui.notices.len() == 1);
    app.core.quit();
}

/// The worker once waited for a lock that its own source still held, for the whole 3 s.
#[test]
fn a_switch_and_a_quit_do_not_wait_for_the_apps_own_lock() {
    let config = tempfile::tempdir().unwrap();
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    project_in(first.path());
    project_in(second.path());
    let mut app = App::launch(config.path(), on(first.path()), Vec::new());
    app.open_first();
    let started = Instant::now();
    app.core.act(
        Action::Apply {
            draft: Box::new(Draft::new(on(second.path()).unwrap())),
            login: None,
        },
        None,
    );
    let root = second.path().to_path_buf();
    app.until("the other root is open", |core| {
        core.settings.data_root.as_ref() == Some(&root)
    });
    let switch = started.elapsed();
    assert!(app.core.tabs.is_empty(), "its projects are others");
    fagent_storage::Store::open(first.path()).expect("the first root was released");
    app.open_first();
    let started = Instant::now();
    app.core.quit();
    let quit = started.elapsed();
    fagent_storage::Store::open(second.path()).expect("quit released the root");
    println!("switch {switch:?}, quit {quit:?}");
    let soon = Duration::from_millis(1500);
    assert!(switch < soon && quit < soon, "{switch:?}, {quit:?}");
}

/// A keychain that lets the app read and refuses to store.
#[derive(Default)]
struct ReadOnly(MemorySecrets);

impl SecretStore for ReadOnly {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.0.get(key)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err("The system keychain is locked or denied access".into())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err("The system keychain is locked or denied access".into())
    }
}

#[test]
fn a_password_that_cannot_be_stored_leaves_the_app_where_it_was() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let other = tempfile::tempdir().unwrap();
    let agent = tokio::runtime::Runtime::new().unwrap();
    let owner = agent.block_on(started(other.path(), Some(free_port())));
    let mut settings = on(root.path()).unwrap();
    settings.mcp.enabled = true;
    settings.mcp.port = free_port();
    let before = settings.clone();
    before.save(config.path()).unwrap();
    let mut app = App::launch_with(config.path(), Some(settings), Vec::new(), {
        Arc::new(ReadOnly::default())
    });
    app.until("MCP is on", |core| core.status.listener.is_some());
    let status = app.core.status.clone();
    let mcp = agent.block_on(Mcp::at(&status.mcp_url().unwrap()));
    let project = agent.block_on(mcp.project("mine"));
    app.open_first();

    let draft = Draft {
        viewer_password: Some("typed".into()),
        ..Draft::new(Settings {
            mode: Mode::External,
            external_url: owner.status().listener.unwrap(),
            ..before.clone()
        })
    };
    let draft = Box::new(draft);
    app.core.act(Action::Apply { draft, login: None }, None);
    let failed = "The system keychain is locked or denied access";
    app.until("the failure is said", |core| {
        core.ui
            .notices
            .iter()
            .any(|notice| notice.text.contains(failed))
    });
    assert_eq!(app.core.status, status, "the same connection runs");
    assert_eq!(app.core.settings, before);
    assert_eq!(Settings::load(config.path()).unwrap(), before);
    assert_eq!(app.core.tabs.len(), 1, "the tab stays open");
    // The agent's session, the tab and what it follows are untouched.
    let edited = agent.block_on(mcp.edit(&project, "#ff0000"));
    app.until("the edit is shown", |core| {
        core.tabs[0].document().unwrap().revision == edited
    });
    app.core.quit();
    let session = Session::load(config.path());
    assert_eq!(session.connection, Session::connection(&before));
    assert_eq!(session.tabs.len(), 1);
}

#[cfg(unix)]
#[test]
fn settings_that_cannot_be_written_are_not_run_either() {
    use std::os::unix::fs::PermissionsExt;
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let other = tempfile::tempdir().unwrap();
    project_in(root.path());
    let mut app = App::launch(config.path(), on(root.path()), Vec::new());
    app.open_first();
    let (status, before) = (app.core.status.clone(), app.core.settings.clone());
    let writable = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(config.path(), mode).unwrap();
    };
    writable(0o500);
    app.core.toggle_mcp();
    let told = |app: &mut App| {
        app.until("the failure is said", |core| !core.ui.notices.is_empty());
        let notice = app.core.ui.notices.pop().unwrap().text;
        assert!(notice.contains("could not be saved"), "{notice}");
        assert_eq!(app.core.status, status);
        assert_eq!(app.core.settings, before);
        assert_eq!(app.core.tabs.len(), 1);
    };
    told(&mut app);
    let draft = Box::new(Draft::new(on(other.path()).unwrap()));
    app.core.act(Action::Apply { draft, login: None }, None);
    told(&mut app);
    writable(0o700);
    // Nothing half done is in the way of the next try.
    app.core.toggle_mcp();
    app.until("MCP is on", |core| core.status.listener.is_some());
    assert!(Settings::load(config.path()).unwrap().mcp.enabled);
    app.core.quit();
}

fn at(url: String) -> Option<Settings> {
    Some(Settings {
        mode: Mode::External,
        external_url: url,
        ..Settings::default()
    })
}

#[test]
fn quit_does_not_wait_for_a_server_that_does_not_answer() {
    let config = tempfile::tempdir().unwrap();
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", silent.local_addr().unwrap());
    let mut app = App::launch(config.path(), at(url), Vec::new());
    let (_request, _) = silent.accept().unwrap();
    let started = Instant::now();
    app.core.quit();
    let quit = started.elapsed();
    assert!(quit < Duration::from_secs(5), "{quit:?}");
}

/// A port forward whose far end is gone takes the connection, too.
#[test]
fn an_apply_does_not_wait_for_a_launch_without_an_answer() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", silent.local_addr().unwrap());
    let mut app = App::launch(config.path(), at(url), Vec::new());
    let (_first, _) = silent.accept().unwrap();
    let apply = |port: Option<u16>| {
        let mut settings = on(root.path()).unwrap();
        settings.mcp.enabled = port.is_some();
        settings.mcp.port = port.unwrap_or(settings.mcp.port);
        Action::Apply {
            draft: Box::new(Draft::new(settings)),
            login: None,
        }
    };
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = taken.local_addr().unwrap().port();
    let started = Instant::now();
    app.core.act(apply(Some(taken)), None);
    app.until("the port is refused", |core| !core.ui.notices.is_empty());
    let notice = app.core.ui.notices.pop().unwrap().text;
    assert!(
        notice.starts_with(&format!("Port {taken} is in use")),
        "{notice}"
    );
    // What is saved is tried again: the server may only be slow.
    let (_second, _) = silent.accept().unwrap();
    assert!(!app.core.is_blocked());
    app.core.act(apply(None), None);
    app.until("the database is open", Core::is_local);
    // Each of the two launches would have waited 15 s.
    let took = started.elapsed();
    assert!(took < Duration::from_secs(28), "{took:?}");
    assert!(app.core.ui.notices.is_empty(), "{:?}", app.core.ui.notices);
    app.core.quit();
}

/// A keychain that asks the user before it stores anything, and waits for the answer.
#[derive(Default)]
struct Asks {
    asked: AtomicBool,
    answered: AtomicBool,
}

impl SecretStore for Asks {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        self.asked.store(true, Ordering::Relaxed);
        let started = Instant::now();
        while !self.answered.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(20)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn quit_does_not_wait_for_the_keychain_and_the_apply_was_not_made() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let other = tempfile::tempdir().unwrap();
    let agent = tokio::runtime::Runtime::new().unwrap();
    let owner = agent.block_on(started(other.path(), Some(0)));
    let before = on(root.path()).unwrap();
    before.save(config.path()).unwrap();
    let keychain = Arc::new(Asks::default());
    let mut app = App::launch_with(config.path(), None, Vec::new(), keychain.clone());
    app.until("the database is open", Core::is_local);
    let draft = Draft {
        viewer_password: Some("typed".into()),
        ..Draft::new(at(owner.status().listener.unwrap()).unwrap())
    };
    let draft = Box::new(draft);
    app.core.act(Action::Apply { draft, login: None }, None);
    let asking = keychain.clone();
    app.until("the keychain asks", |_| {
        asking.asked.load(Ordering::Relaxed)
    });
    let started = Instant::now();
    app.core.quit();
    let quit = started.elapsed();
    assert!(quit < Duration::from_secs(5), "{quit:?}");
    assert_eq!(Settings::load(config.path()).unwrap(), before);
    fagent_storage::Store::open(root.path()).expect("quit released the root");
    // An answer that comes too late changes nothing.
    keychain.answered.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(Settings::load(config.path()).unwrap(), before);
}

#[test]
fn quit_waits_for_an_export_as_long_as_for_an_apply() {
    let agent = tokio::runtime::Runtime::new().unwrap();
    for (seconds, saved) in [(1, true), (60, false)] {
        let (config, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let origin = agent.block_on(quiet_viewer(Duration::from_secs(seconds)));
        let mut app = App::launch(config.path(), at(origin), Vec::new());
        app.until("the project is listed", |core| core.projects().is_some());
        let export = Export {
            project: "p".into(),
            node: "frame".into(),
            revision: 1,
            format: ExportFormat::Png,
            file_name: "Card.png".into(),
        };
        let path = folder.path().join("Card.png");
        app.core.picked(Pick::Export(export), Some(path.clone()));
        let started = Instant::now();
        app.core.quit();
        let quit = started.elapsed();
        assert!(quit < Duration::from_secs(5), "{quit:?}");
        let files = std::fs::read_dir(folder.path()).unwrap().count();
        assert_eq!((path.exists(), files), (saved, usize::from(saved)));
    }
}

/// A copy of a data root has the same projects under the same IDs.
#[test]
fn a_project_opened_during_a_switch_can_be_opened_again_after_it() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let copy = tempfile::tempdir().unwrap();
    project_in(root.path());
    copy_dir(root.path(), copy.path());
    let mut app = App::launch(config.path(), on(root.path()), Vec::new());
    let listed =
        |core: &Core| matches!(core.projects(), Some(Ok(projects)) if !projects.is_empty());
    app.until("the project is listed", listed);
    let project = app.core.projects().unwrap().as_ref().unwrap()[0].clone();
    let draft = Box::new(Draft::new(on(copy.path()).unwrap()));
    app.core.act(Action::Apply { draft, login: None }, None);
    app.core.act(Action::Open(project), None);
    app.until("the copy is open", |core| {
        core.settings.data_root.as_deref() == Some(copy.path())
    });
    assert!(app.core.tabs.is_empty());
    // What was opened on the new connection has been read by now.
    let settled = Instant::now() + Duration::from_secs(1);
    app.until("a pause", |_| Instant::now() > settled);
    app.open_first();
    app.core.quit();
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// With a tab on it, whose reads hold the folder, too.
#[test]
fn a_moved_data_folder_can_be_chosen_again() {
    let (config, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (before, after) = (dir.path().join("before"), dir.path().join("after"));
    project_in(&before);
    let mut app = App::launch(config.path(), on(&before), Vec::new());
    app.open_first();
    std::fs::rename(&before, &after).unwrap();
    let draft = Box::new(Draft::new(on(&after).unwrap()));
    app.core.act(Action::Apply { draft, login: None }, None);
    app.until("the folder is open again", |core| {
        core.settings.data_root.as_ref() == Some(&after)
    });
    assert!(app.core.ui.notices.is_empty(), "{:?}", app.core.ui.notices);
    app.open_first();
    app.core.quit();
}

/// Its folder is gone and what it became cannot be opened: nothing runs, and that is said.
#[cfg(unix)]
#[test]
fn a_moved_data_folder_that_does_not_open_leaves_nothing_running() {
    use std::os::unix::fs::PermissionsExt;
    let (config, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (before, after) = (dir.path().join("before"), dir.path().join("after"));
    project_in(&before);
    let mut app = App::launch(config.path(), on(&before), Vec::new());
    app.open_first();
    std::fs::rename(&before, &after).unwrap();
    let writable = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(after.join(".instance.lock"), mode).unwrap();
    };
    writable(0o000);
    let draft = Box::new(Draft::new(on(&after).unwrap()));
    app.core.act(Action::Apply { draft, login: None }, None);
    app.until("the failure is shown", Core::is_blocked);
    writable(0o600);
    assert!(app.core.tabs.is_empty() && !app.core.is_local());
    assert!(app.core.projects().is_none());
    let draft = Box::new(Draft::new(on(&after).unwrap()));
    app.core.act(Action::Apply { draft, login: None }, None);
    app.open_first();
    app.core.quit();
}

/// The next one would find the folder locked by a launch that was given up while it opened it.
#[test]
fn an_apply_to_the_folder_that_the_launch_still_opens_waits_for_it() {
    let (config, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let root = dir.path().join("root");
    let mut app = App::launch(config.path(), on(&root), Vec::new());
    // It makes the folder first.
    while !root.exists() {
        std::thread::yield_now();
    }
    let mut settings = on(&root).unwrap();
    (settings.mcp.enabled, settings.mcp.port) = (true, free_port());
    let draft = Box::new(Draft::new(settings));
    app.core.act(Action::Apply { draft, login: None }, None);
    let mut answers = 0;
    while answers < 2 {
        let message = app.messages.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(!matches!(message, Message::GivenUp));
        answers += u32::from(matches!(message, Message::Applied { .. }));
        app.core.receive(message, None);
    }
    assert!(app.core.status.listener.is_some());
    assert!(app.core.ui.notices.is_empty(), "{:?}", app.core.ui.notices);
    app.core.quit();
}

#[test]
fn an_apply_right_before_quit_is_not_lost() {
    let config = tempfile::tempdir().unwrap();
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), on(first.path()), Vec::new());
    app.until("the database is open", Core::is_local);
    let draft = Box::new(Draft::new(on(second.path()).unwrap()));
    app.core.act(Action::Apply { draft, login: None }, None);
    app.core.quit();
    let saved = Settings::load(config.path()).unwrap();
    assert_eq!(saved.data_root.as_deref(), Some(second.path()));
}

/// A keychain that the user locks.
#[derive(Default)]
struct Lockable(AtomicBool);

impl SecretStore for Lockable {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        match self.0.load(Ordering::Relaxed) {
            true => Err("The system keychain is locked or denied access".into()),
            false => Ok(None),
        }
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_retry_that_the_keychain_refuses_does_not_lose_the_list() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let owner = agent.block_on(started(root.path(), Some(0)));
    let keychain = Arc::new(Lockable::default());
    let settings = at(owner.status().listener.unwrap());
    let mut app = App::launch_with(config.path(), settings, Vec::new(), keychain.clone());
    app.until("the list is there", |core| core.projects().is_some());
    // The stream of hints asks for it once more when it opens.
    let settled = Instant::now() + Duration::from_secs(1);
    app.until("a pause", |_| Instant::now() > settled);
    keychain.0.store(true, Ordering::Relaxed);
    app.core.act(Action::Retry, None);
    app.until("the refusal is said", |core| !core.ui.notices.is_empty());
    app.until("the list is back", |core| core.projects().is_some());
    app.core.quit();
}

#[test]
fn closing_goes_from_the_settings_page_to_the_tab_behind_it() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    project_in(root.path());
    let mut app = App::launch(config.path(), on(root.path()), Vec::new());
    app.open_first();
    app.core.show_settings(Section::Connection);
    assert!(app.core.close_front(None));
    assert!(app.core.ui.settings.is_none());
    assert_eq!(app.core.tabs.len(), 1, "the tab was out of sight");
    assert!(app.core.close_front(None));
    assert!(app.core.tabs.is_empty());
    assert!(!app.core.close_front(None), "the library closes the window");
    app.core.quit();
}

/// A public viewer without live updates, whose one project moves on with every read of the list.
/// An export takes it as long as asked.
async fn quiet_viewer(export: Duration) -> String {
    use axum::{
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use serde_json::json;
    let revision = Arc::new(AtomicU64::new(0));
    let viewer = json!({"readOnly":true,"liveUpdates":false,
        "server":{"name":"FAgent","version":"1"}});
    let refused = json!({"error":{"code":"PUBLIC_LIVE_DISABLED","message":"No live updates"}});
    let projects = move || {
        let revision = revision.fetch_add(1, Ordering::Relaxed) + 1;
        let project = json!({"projectId":"p","slug":"p","name":"P","revision":revision});
        async move { Json(json!({"projects":[project],"nextCursor":null})) }
    };
    let router = Router::new()
        .route("/api/v1/viewer", get(|| async { Json(viewer) }))
        .route(
            "/api/v1/viewer/auth",
            get(|| async { Json(json!({"required":false})) }),
        )
        .route("/api/v1/projects", get(projects))
        .route(
            "/api/v1/projects/p/exports",
            post(move || async move {
                tokio::time::sleep(export).await;
                Json(json!({"exports":[{"jobId":"j","status":"ready"}]}))
            }),
        )
        .route("/api/v1/jobs/j/files/0", get(|| async { "an image" }))
        .fallback(|| async { (StatusCode::FORBIDDEN, Json(refused)) });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    origin
}

#[test]
fn the_library_reads_its_list_again_where_no_server_tells_of_changes() {
    let config = tempfile::tempdir().unwrap();
    let agent = tokio::runtime::Runtime::new().unwrap();
    let origin = agent.block_on(quiet_viewer(Duration::ZERO));
    let mut app = App::launch(config.path(), at(origin), Vec::new());
    let revision = |core: &Core| match core.projects() {
        Some(Ok(projects)) => projects[0].revision,
        _ => 0,
    };
    app.until("the project is listed", |core| revision(core) > 0);
    let Some(Ok(projects)) = app.core.projects() else {
        unreachable!()
    };
    let project = projects[0].clone();
    app.click(700.0, 890.0);
    app.core.act(Action::Open(project), None);
    app.click(700.0, 890.0);
    // What the first look at the library asked for has arrived.
    let settled = Instant::now() + Duration::from_millis(300);
    app.until("a pause", |_| Instant::now() > settled);
    let before = revision(&app.core);
    app.core.act(Action::Select(None), None);
    app.click(700.0, 890.0);
    app.until("the list is read again", |core| revision(core) > before);
    app.core.quit();
}
