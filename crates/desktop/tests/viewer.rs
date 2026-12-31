//! The viewer without a window: the background half and a tab, driven as the app drives them.
//! An agent edits through `/mcp`; the tab follows in process and computes only what changed.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    backend::{Backend, Command, Live, Message, Notify, Test},
    board::{Area, Camera},
    secrets::MemorySecrets,
    service::{Applied, Status},
    session::{SavedTab, Session},
    settings::{Draft, Settings},
    source::ProjectRef,
    tab::Tab,
};
use serde_json::json;
use std::{
    path::Path,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use support::{free_port, service, Mcp};

struct App {
    backend: Backend,
    messages: mpsc::Receiver<Message>,
    status: Status,
    projects: Vec<ProjectRef>,
    tabs: Vec<Tab>,
    settings: Settings,
    tested: Vec<(u64, Test)>,
    snapshots: usize,
}

impl App {
    fn launch(config: &Path, root: &Path) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = std::sync::Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service(), secrets, config.to_path_buf(), notify).unwrap();
        let settings = Settings {
            data_root: Some(root.to_path_buf()),
            ..Settings::default()
        };
        let mut app = Self {
            backend,
            messages,
            status: Status::default(),
            projects: Vec::new(),
            tabs: Vec::new(),
            settings: settings.clone(),
            tested: Vec::new(),
            snapshots: 0,
        };
        let draft = Draft::new(settings);
        app.backend.send(Command::Start(Box::new(draft)));
        app.until("the database is open", |app| app.status.mode == "Local");
        app
    }

    fn receive(&mut self, message: Message) {
        match message {
            Message::Applied {
                result,
                status,
                saved,
            } => {
                self.status = status;
                if result.unwrap() == Applied::Switched {
                    self.tabs.clear();
                }
                if let Some(saved) = saved {
                    self.settings = *saved;
                }
            }
            Message::Projects(projects) => self.projects = projects.unwrap(),
            Message::Snapshot { project, document } => {
                self.snapshots += 1;
                if let Some(tab) = self.tab_mut(&project) {
                    tab.receive(document);
                }
            }
            Message::Unreadable { error, .. } => panic!("{error}"),
            Message::Live { project, live } => {
                if let Some(tab) = self.tab_mut(&project) {
                    tab.set_live(live);
                }
            }
            Message::Font {
                project,
                resource,
                bytes,
            } => {
                if let Some(tab) = self.tab_mut(&project) {
                    tab.font(resource, bytes.as_deref());
                }
            }
            Message::Image { .. } => panic!("the fixture has no images"),
            Message::Exported { .. } => panic!("nothing is exported"),
            Message::Cover { .. } => panic!("nothing asked for a cover"),
            Message::Found { .. } => panic!("no project is checked"),
            Message::Rejected(message) => panic!("{message}"),
            Message::GivenUp => panic!("nothing was asked during the launch"),
            Message::Tested { id, test } => self.tested.push((id, test)),
            Message::Agents(_) | Message::Memory(_) | Message::Stopped => {}
        }
    }

    fn tab_mut(&mut self, project: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.project == project)
    }

    /// One turn of the app's loop: messages, then the tab in front.
    fn turn(&mut self) {
        if let Ok(message) = self.messages.recv_timeout(Duration::from_millis(20)) {
            self.receive(message);
        }
        while let Ok(message) = self.messages.try_recv() {
            self.receive(message);
        }
        for tab in &mut self.tabs {
            tab.run(Instant::now() + Duration::from_millis(5));
            for resource in tab.take_requests() {
                self.backend.send(Command::Fetch {
                    project: tab.project.clone(),
                    resource,
                    media: None,
                });
            }
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            self.turn();
        }
    }

    fn open(&mut self, tab: Tab) {
        self.backend.send(Command::Open(tab.project.clone()));
        self.tabs.push(tab);
    }

    /// The first tab shows every frame of its page at `revision`.
    fn settled(&mut self, revision: u64) {
        self.until("the tab is up to date", |app| {
            let tab = &app.tabs[0];
            tab.model.snapshot_revision() == Some(revision)
                && !tab.has_work()
                && tab.remaining() == 0
        });
    }

    fn set_mcp(&mut self, port: Option<u16>) {
        let mut settings = self.settings.clone();
        settings.mcp.enabled = port.is_some();
        settings.mcp.port = port.unwrap_or(settings.mcp.port);
        let draft = Draft::new(settings);
        self.backend.send(Command::Apply(Box::new(draft)));
        self.until("MCP follows the setting", |app| {
            app.status.listener.is_some() == port.is_some()
        });
    }

    fn quit(mut self) {
        self.backend.send(Command::Quit);
        self.backend.join();
    }
}

/// A second frame beside the fixture's own, so an edit touches one of two.
async fn author(mcp: &Mcp) -> (String, u64) {
    let project = mcp.project("board").await;
    let revision = mcp
        .batch(
            &project,
            json!([{"op":"create_node","id":"second","kind":"frame","parentId":"page",
                "props":{"name":"Second","width":200,"height":"hug","layout":{"mode":"column"}}},
                {"op":"create_node","id":"line","kind":"text","parentId":"second",
                 "props":{"text":"Two","width":100,"height":"hug","fontId":"font_bundled",
                          "fontSize":20,"lineHeight":28}}]),
        )
        .await;
    (project, revision)
}

#[test]
fn an_agent_edit_reaches_the_open_tab_and_only_its_frame_is_computed() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut app = App::launch(config.path(), root.path());
    assert_eq!(app.status.listener, None);
    app.set_mcp(Some(free_port()));
    let url = app.status.mcp_url().unwrap();
    let mcp = agent.block_on(Mcp::at(&url));
    let (project, revision) = agent.block_on(author(&mcp));
    app.until("the new project is listed", |app| {
        app.projects.first().is_some_and(|p| p.revision == revision)
    });

    app.open(Tab::new(project.clone(), "board".into()));
    app.settled(revision);
    let tab = &mut app.tabs[0];
    assert_eq!(tab.computes, 2);
    let names: Vec<_> = tab
        .page()
        .unwrap()
        .frames
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names, ["Card", "Second"]);
    // The hug frame takes its text's height instead of the 600 px default.
    assert_eq!(tab.board().frames[1].height, 28.0);
    tab.steer(0.0, Area::of((800.0, 600.0)));
    let (x, y) = tab.camera.canvas(10.0, tab.board().frames[0].y + 5.0);
    tab.select_at(x, y);
    assert_eq!(tab.selection(), Some("text"));
    assert_eq!(tab.selected_frame().unwrap().id, "frame");
    assert_eq!(tab.selected_bounds().unwrap().width, 280.0);
    let camera = tab.camera;

    // One frame changes: one compute, and the view stays.
    let edited = agent.block_on(mcp.edit(&project, "#ff8800"));
    app.settled(edited);
    assert_eq!(app.tabs[0].computes, 3);

    // MCP off and on another port: the tab stays, nothing is read or computed again.
    let snapshots = app.snapshots;
    app.set_mcp(None);
    app.set_mcp(Some(free_port()));
    let mcp = agent.block_on(Mcp::at(&app.status.mcp_url().unwrap()));
    let later = agent.block_on(mcp.edit(&project, "#0088ff"));
    app.settled(later);
    let tab = &app.tabs[0];
    assert_eq!((tab.computes, app.snapshots), (4, snapshots + 1));
    assert_eq!((tab.camera, tab.selection()), (camera, Some("text")));
    assert_eq!(tab.live, Live::On);

    app.quit();
    // Quit released the root and closed the port.
    assert!(fagent_storage::Store::open(root.path()).is_ok());
    let saved = std::fs::read_to_string(config.path().join("desktop.json")).unwrap();
    assert!(saved.contains("\"enabled\": true"), "{saved}");
}

#[test]
fn a_session_restores_tabs_and_a_project_that_is_gone_is_reported() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut app = App::launch(config.path(), root.path());
    app.set_mcp(Some(free_port()));
    let mcp = agent.block_on(Mcp::at(&app.status.mcp_url().unwrap()));
    let (project, revision) = agent.block_on(author(&mcp));
    let camera = Camera {
        zoom: 0.5,
        x: 12.0,
        y: 34.0,
    };
    let tab = |project: &str| SavedTab {
        project: project.into(),
        name: "board".into(),
        page: "page".into(),
        camera: Some(camera),
        selection: Some("line".into()),
    };
    let session = Session {
        connection: Session::connection(&app.settings),
        tabs: vec![tab(&project), tab("p_gone")],
        active: Some(project.clone()),
        window: Some([900.0, 700.0]),
        ..Session::default()
    };
    session.save(config.path()).unwrap();
    let session = Session::load(config.path());
    assert_eq!(session.tabs.len(), 2);
    for saved in session.tabs {
        app.open(Tab::restored(saved));
    }
    app.settled(revision);
    let restored = &app.tabs[0];
    assert_eq!(restored.camera, camera);
    assert!(restored.placed);
    assert_eq!(restored.selection(), Some("line"));
    assert_eq!(restored.saved(), tab(&project));
    app.until(
        "the missing project is reported",
        |app| matches!(&app.tabs[1].live, Live::Lost(error) if error.code == "PROJECT_NOT_FOUND"),
    );
    app.quit();
}

#[test]
fn test_buttons_answer_without_applying_anything() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    let missing = root.path().join("another-root");
    let mut settings = app.settings.clone();
    settings.data_root = Some(missing.clone());
    let draft = Box::new(Draft::new(settings));
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    app.backend.send(Command::TestDatabase { id: 1, draft });
    app.backend.send(Command::TestPort { id: 2, port });
    app.until("both answers", |app| app.tested.len() == 2);
    let database = Test::Database {
        ok: true,
        text: "The folder does not exist; Apply creates it".into(),
    };
    assert!(app.tested.contains(&(1, database)));
    let taken = Test::Port {
        ok: false,
        text: format!("Port {port} is in use by another process"),
    };
    assert!(app.tested.contains(&(2, taken)));
    assert!(!missing.exists());
    assert!(!config.path().join("desktop.json").exists());
    app.quit();
}
