//! What a project that breaks the app leaves behind, in the real window. After a panic in the
//! cards and in the drawing the app goes on with an error in that tab, and shows the project again
//! once the cause is gone; after a third one it leaves the project to the user. An app that is
//! killed while it opens a project starts again without it and says so, every time. Everything
//! lives in a temporary directory.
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
    opening,
    secrets::MemorySecrets,
    service::Service,
    session::{SavedTab, Session},
    settings::Settings,
};
use fagent_storage::{ReadView, Storage, Store};
use quit::Script;
use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// Root frames on the page that is opened.
const FRAMES: usize = 6;

/// The last frame that went to the screen.
#[derive(Debug, Default, Clone)]
struct Seen {
    frames: usize,
    tabs: usize,
    broken: bool,
    /// Frames of the project on the board.
    placed: usize,
    notices: Vec<String>,
}

fn main() {
    // A process has one event loop, so each part of it is one of its own.
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => check(),
        ["--break", dir, project] => {
            let (root, project) = (Path::new(dir).join("data"), project.to_owned());
            let view = {
                // The app opens the same root.
                let storage: Storage = Store::open(&root).unwrap().into();
                storage.latest_view(&project).unwrap().0
            };
            let core = run(Path::new(dir), move |script, seen| {
                break_and_mend(script, seen, &project, &view);
            });
            assert_eq!(core.tabs.len(), 1);
        }
        ["--open", dir] => {
            let forever = Duration::from_secs(30);
            run(Path::new(dir), move |_, _| thread::sleep(forever));
        }
        ["--again", dir] => {
            let core = run(Path::new(dir), |_, seen| {
                until("the next one says so", seen, &|seen| {
                    seen.notices.iter().any(|text| text.contains("not opened"))
                });
                assert_eq!(seen.lock().unwrap().tabs, 0);
            });
            println!("{}", core.ui.notices[0].text);
        }
        _ => panic!("unknown options {args:?}"),
    }
}

fn check() {
    let dir = tempfile::tempdir().unwrap();
    let project = seed(dir.path());
    let this = |part: &str| {
        let mut this = Command::new(std::env::current_exe().unwrap());
        this.arg(part).arg(dir.path());
        this
    };
    let file = dir.path().join("config").join(opening::FILE);
    let broken = this("--break").arg(&project).status().unwrap();
    assert!(broken.success());
    assert!(!file.exists(), "a normal quit leaves nothing");

    let mut child = this("--open").spawn().unwrap();
    let started = Instant::now();
    while !file.exists() {
        assert!(started.elapsed() < Duration::from_secs(15), "nothing opens");
        thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    println!("killed after {:?}", started.elapsed());
    // Quit without opening it, the next one has it still.
    for _ in 0..2 {
        assert!(this("--again").status().unwrap().success());
        assert!(file.exists());
    }
    println!("pass");
}

/// One project, whose tab is in front in the last session. Returns its ID.
fn seed(dir: &Path) -> String {
    let root = dir.join("data");
    let storage: Storage = Store::open(&root).unwrap().into();
    let project = support::seed(&storage, FRAMES);
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let config = dir.join("config");
    settings.save(&config).unwrap();
    let session = Session {
        connection: Session::connection(&settings),
        tabs: vec![SavedTab {
            project: project.clone(),
            name: "Storefront".into(),
            page: "home".into(),
            camera: None,
            selection: None,
        }],
        active: Some(project.clone()),
        window: Some([1100.0, 700.0]),
        ..Session::default()
    };
    session.save(&config).unwrap();
    project
}

/// The app until `steps`, on a thread of their own, are done.
fn run(dir: &Path, steps: impl FnOnce(&Script, &Mutex<Seen>) + Send + 'static) -> Core {
    let config = dir.join("config");
    let event_loop = app::event_loop(Launch::Window).unwrap();
    let proxy = event_loop.create_proxy();
    let script = Script(event_loop.create_proxy());
    let notify: Notify = Arc::new(move |message| {
        let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
    });
    let service = Service::new(config.clone()).with_known_ports(Vec::new());
    let secrets = Arc::new(MemorySecrets::default());
    let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
    let settings = Settings::load(&config).unwrap();
    let core = Core::new(backend, config, settings);
    let seen = Arc::new(Mutex::new(Seen::default()));
    let watch = Watch {
        frame: Box::new({
            let seen = seen.clone();
            move |core, _| {
                let mut seen = seen.lock().unwrap();
                let tab = core.tabs.first();
                *seen = Seen {
                    frames: seen.frames + 1,
                    tabs: core.tabs.len(),
                    broken: tab.is_some_and(|tab| tab.is_broken()),
                    placed: tab.map_or(0, |tab| tab.model.placed().count()),
                    notices: core.ui.notices.iter().map(|n| n.text.clone()).collect(),
                };
            }
        }),
        clock: true,
    };
    let steps = thread::spawn(move || steps(&script, &seen));
    let core = app::run_watched(event_loop, core, Launch::Window, None, Some(watch)).unwrap();
    steps.join().unwrap();
    core
}

fn until(what: &str, seen: &Mutex<Seen>, done: &dyn Fn(&Seen) -> bool) {
    let started = Instant::now();
    loop {
        let now = seen.lock().unwrap().clone();
        if done(&now) {
            return println!("{what}: after {:?}", started.elapsed());
        }
        let waited = started.elapsed();
        assert!(waited < Duration::from_secs(15), "{what}: {now:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn break_and_mend(script: &Script, seen: &Mutex<Seen>, project: &str, view: &Arc<ReadView>) {
    // As when an agent commits.
    let commit = || {
        let document = Arc::new(Document::new(view.clone()));
        let project = project.to_owned();
        let message = Message::Snapshot { project, document };
        let _ = script.0.send_event(UserEvent::Backend(Box::new(message)));
    };
    let is_whole = |seen: &Seen| !seen.broken && seen.placed == FRAMES;
    until("the board is drawn", seen, &is_whole);
    let is_drawn_after = |frames: usize| {
        until("the window is drawn again", seen, &|seen| {
            seen.frames > frames
        });
    };
    for fault in [Fault::Panels, Fault::Drawing, Fault::Tab] {
        plan(fault, project, true);
        commit();
        let is_broken = |seen: &Seen| seen.broken && seen.placed == 0;
        until(&format!("{fault:?} breaks the tab"), seen, &is_broken);
        // The window still does what it is told.
        let frames = seen.lock().unwrap().frames;
        script.send(AppCommand::Hide);
        thread::sleep(Duration::from_millis(500));
        script.send(AppCommand::Open);
        is_drawn_after(frames);
        plan(fault, project, false);
        if fault == Fault::Tab {
            // The third one within a minute.
            let frames = seen.lock().unwrap().frames;
            commit();
            is_drawn_after(frames);
            thread::sleep(Duration::from_millis(500));
            assert!(seen.lock().unwrap().broken, "it is tried by itself again");
            break;
        }
        commit();
        until("the project is back", seen, &is_whole);
        // The GPU half is made anew once a second at most.
        thread::sleep(Duration::from_millis(1500));
    }
}
