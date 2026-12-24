//! The app's state behind its window: the locked data root, "Connect to it", the tray's MCP
//! switch and the session, through the same messages and actions the window uses.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    lod::Preset,
    secrets::MemorySecrets,
    service::ApplyError,
    settings::{Mode, Settings},
    ui::{Action, Problem},
};
use std::{
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use support::{free_port, service, started, Mcp};

struct App {
    core: Core,
    messages: mpsc::Receiver<Message>,
}

impl App {
    /// `known`: ports looked at when the root is locked.
    fn launch(config: &Path, settings: Option<Settings>, known: Vec<u16>) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let service = service().with_known_ports(known);
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service, secrets, config.into(), notify).unwrap();
        let settings = settings.unwrap_or_else(|| Settings::load(config).unwrap());
        Self {
            core: Core::new(backend, config.into(), settings),
            messages,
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
