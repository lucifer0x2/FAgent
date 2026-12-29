//! The real window after a panic in a project: in the work of its tab, in the drawing and in the
//! cards. Each time the app goes on with an error in that tab, and shows the project again once
//! the cause is gone. Everything lives in a temporary directory.
//!
//! `cargo run --release -p fagent-desktop --features fault-injection --example panic_check`
#[path = "support/quit.rs"]
mod quit;
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    app::{self, AppCommand, Launch, UserEvent, Watch},
    backend::{Backend, Message, Notify},
    board::Document,
    core::Core,
    guard::{plan, Fault},
    secrets::MemorySecrets,
    service::Service,
    session::{SavedTab, Session},
    settings::Settings,
};
use fagent_storage::{Storage, Store};
use quit::Script;
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// The last frame that went to the screen.
#[derive(Debug, Default, Clone)]
struct Seen {
    frames: usize,
    broken: bool,
    /// Frames of the project on the board.
    placed: usize,
    revision: Option<u64>,
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let (config, root) = (dir.path().join("config"), dir.path().join("data"));
    let storage: Storage = Store::open(&root).unwrap().into();
    let project = support::seed(&storage, 6);
    let view = storage.latest_view(&project).unwrap().0;
    drop(storage);
    let settings = Settings {
        data_root: Some(root.clone()),
        ..Settings::default()
    };
    let tab = |project: &str, page: &str| SavedTab {
        project: project.into(),
        name: "Storefront".into(),
        page: page.into(),
        camera: None,
        selection: None,
    };
    let session = Session {
        connection: Session::connection(&settings),
        tabs: vec![tab(&project, "home")],
        active: Some(project.clone()),
        window: Some([1100.0, 700.0]),
    };
    session.save(&config).unwrap();

    let event_loop = app::event_loop(Launch::Window).unwrap();
    let proxy = event_loop.create_proxy();
    let script = Script(event_loop.create_proxy());
    let notify: Notify = Arc::new(move |message| {
        let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
    });
    let service = Service::new(config.clone()).with_known_ports(Vec::new());
    let secrets = Arc::new(MemorySecrets::default());
    let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
    let core = Core::new(backend, config, settings);

    let seen = Arc::new(Mutex::new(Seen::default()));
    let watch = Watch {
        frame: Box::new({
            let seen = seen.clone();
            move |core| {
                let Some(tab) = core.tabs.first() else {
                    return;
                };
                let mut seen = seen.lock().unwrap();
                *seen = Seen {
                    frames: seen.frames + 1,
                    broken: tab.is_broken(),
                    placed: tab.model.placed().count(),
                    revision: tab.document().map(|document| document.revision),
                };
            }
        }),
        clock: true,
    };
    let steps = thread::spawn(move || {
        let until = |what: &str, done: &dyn Fn(&Seen) -> bool| {
            let started = Instant::now();
            loop {
                let now = seen.lock().unwrap().clone();
                if done(&now) {
                    println!("{what}: after {:?}", started.elapsed());
                    return;
                }
                let waited = started.elapsed();
                assert!(waited < Duration::from_secs(15), "{what}: {now:?}");
                thread::sleep(Duration::from_millis(5));
            }
        };
        // As when an agent commits.
        let commit = || {
            let document = Arc::new(Document::new(view.clone()));
            let project = project.clone();
            let message = Message::Snapshot { project, document };
            let _ = script.0.send_event(UserEvent::Backend(Box::new(message)));
        };
        until("the board is drawn", &|seen| seen.placed == 6);
        for fault in [Fault::Tab, Fault::Drawing, Fault::Panels] {
            plan(fault, &project, true);
            commit();
            until(&format!("{fault:?} breaks the tab"), &|seen| {
                seen.broken && seen.placed == 0
            });
            // The window still takes what the user does.
            let frames = seen.lock().unwrap().frames;
            script.send(AppCommand::Hide);
            thread::sleep(Duration::from_millis(500));
            script.send(AppCommand::Open);
            until("the window is drawn again", &|seen| seen.frames > frames);
            plan(fault, &project, false);
            commit();
            until("the project is back", &|seen| {
                !seen.broken && seen.placed == 6 && seen.revision.is_some()
            });
            thread::sleep(Duration::from_millis(1500));
        }
    });
    app::run_watched(event_loop, core, Launch::Window, None, Some(watch)).unwrap();
    steps.join().unwrap();
    assert!(Store::open(&root).is_ok(), "Quit releases the data root");
    println!("pass");
}
