//! The app's state behind its window: the locked data root, "Connect to it", the tray's MCP
//! switch and the session, through the same messages and actions the window uses.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    backend::{Backend, Message, Notify},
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
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use support::{free_port, service, started, Mcp};

struct App {
    core: Core,
    context: egui::Context,
    messages: mpsc::Receiver<Message>,
    /// What the last pass painted as text.
    texts: Vec<String>,
}

impl App {
    /// `known`: ports looked at when the root is locked.
    fn launch(config: &Path, settings: Option<Settings>, known: Vec<u16>) -> Self {
        Self::launch_with(config, settings, known, Arc::new(MemorySecrets::default()))
    }

    fn launch_with(
        config: &Path,
        settings: Option<Settings>,
        known: Vec<u16>,
        secrets: Arc<dyn SecretStore>,
    ) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let service = service().with_known_ports(known);
        let backend = Backend::spawn(service, secrets, config.into(), notify).unwrap();
        let settings = settings.unwrap_or_else(|| Settings::load(config).unwrap());
        let context = egui::Context::default();
        ui::install(&context);
        Self {
            core: Core::new(backend, config.into(), settings),
            context,
            messages,
            texts: Vec::new(),
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Core) -> bool) {
        let started = Instant::now();
        while !done(&self.core) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            if let Ok(message) = self.messages.recv_timeout(Duration::from_millis(20)) {
                self.core.receive(message, None);
            }
            self.core.load();
        }
    }

    /// Clicks at a point of a 1440 × 900 window and returns what the shell asks for.
    fn click(&mut self, x: f32, y: f32) -> Vec<Action> {
        let pos = egui::pos2(x, y);
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = [egui::Event::PointerMoved(pos), press(true), press(false)];
        let actions = events.into_iter().flat_map(|event| self.pass(vec![event]));
        actions.collect()
    }

    /// One pass over the shell; returns what it asks for.
    fn pass(&mut self, events: Vec<egui::Event>) -> Vec<Action> {
        let size = egui::vec2(1440.0, 900.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let output = self.context.run_ui(input, |ui| {
            self.core.build(ui, "none", &mut actions);
        });
        let shapes = output.shapes.iter();
        let texts = shapes.filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        });
        self.texts = texts.collect();
        // Nothing is drawn here.
        output.drop_without_applying_deltas();
        actions
    }

    fn open_first(&mut self) {
        self.until(
            "the project is listed",
            |core| matches!(core.projects(), Some(Ok(projects)) if !projects.is_empty()),
        );
        let Some(Ok(projects)) = self.core.projects() else {
            unreachable!()
        };
        let project = projects[0].clone();
        self.core.act(Action::Open(project), None);
        self.until("its board is loaded", |core| {
            core.tabs[0].document().is_some() && core.tabs[0].remaining() == 0
        });
    }
}

fn on(root: &Path) -> Option<Settings> {
    Some(Settings {
        data_root: Some(root.to_path_buf()),
        ..Settings::default()
    })
}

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
    let quiet = Duration::from_millis(200);
    assert!(
        !matches!(
            app.messages.recv_timeout(quiet),
            Ok(Message::Applied { .. })
        ),
        "nothing was applied again"
    );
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
        app.core.ui.notices.pop().unwrap()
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
            let notice = app.core.ui.notices.pop().unwrap();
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
        core.ui.notices.iter().any(|notice| notice.contains(failed))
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
        let notice = app.core.ui.notices.pop().unwrap();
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
async fn quiet_viewer() -> String {
    use axum::{http::StatusCode, routing::get, Json, Router};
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
    let origin = agent.block_on(quiet_viewer());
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
