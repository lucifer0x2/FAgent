//! Whether the app leaves the pointer alone while Mission Control shows its window as a picture.
//! The real window and app on a temporary project. macOS does not always go on telling a window
//! about the pointer then, so the app gets the events from here; the pointer of the machine stays
//! where it is. macOS only.
//!
//! `cargo run --release -p fagent-desktop --example overview_check`
//!
//! Mission Control opens three times, for some seconds. Leave the pointer alone meanwhile.
#[cfg(target_os = "macos")]
#[path = "support/hand.rs"]
mod hand;
#[cfg(target_os = "macos")]
#[path = "support/quit.rs"]
mod quit;
#[cfg(target_os = "macos")]
mod support;

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("only on macOS");
}

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{
        hand::{window_number, Hand},
        quit::Script,
        support,
    };
    use fagent_desktop::{
        app::{self, AppCommand, Launch, UserEvent, Watch},
        backend::{Backend, Notify},
        board::Camera,
        core::Core,
        secrets::MemorySecrets,
        service::Service,
        session::{SavedTab, Session},
        settings::Settings,
    };
    use fagent_storage::Store;
    use objc2_app_kit::NSEventType;
    use std::{
        process::Command,
        sync::{Arc, Mutex},
        thread,
        time::Duration,
    };

    /// What the last frame was made with.
    #[derive(Debug, Clone, Copy, Default)]
    struct Seen {
        window: Option<isize>,
        pointer: Option<egui::Pos2>,
        /// Where the board is.
        board: f64,
    }

    static SEEN: Mutex<Seen> = Mutex::new(Seen {
        window: None,
        pointer: None,
        board: 0.0,
    });

    fn rest(ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }

    /// Open as long as it lives, also when a check fails.
    struct MissionControl;

    impl MissionControl {
        fn open() -> Self {
            Self::toggle();
            Self
        }

        fn toggle() {
            let app = ["-a", "Mission Control"];
            assert!(Command::new("open").args(app).status().unwrap().success());
            // It takes a third of a second to open or close.
            rest(1200);
        }
    }

    impl Drop for MissionControl {
        fn drop(&mut self) {
            Self::toggle();
        }
    }

    impl Hand {
        /// The pointer as the app has it after a move to `x`.
        fn move_to(&self, x: f64) -> Option<f32> {
            self.send_past_queue(NSEventType::MouseMoved, x, 430.0);
            rest(300);
            let at = SEEN.lock().unwrap().pointer.map(|at| at.x);
            println!("  moved to {x}: the app has it at {at:?}");
            at
        }

        /// By how much the board moves with a drag, `during` which something happens.
        fn drag<T>(&self, during: impl FnOnce() -> T) -> (f64, T) {
            let board = || SEEN.lock().unwrap().board;
            let before = board();
            self.press();
            self.send_past_queue(NSEventType::LeftMouseDragged, 620.0, 430.0);
            rest(100);
            let during = during();
            // egui takes the first move after the system said that the pointer left for its return.
            for x in [640.0, 660.0] {
                self.send_past_queue(NSEventType::LeftMouseDragged, x, 430.0);
                rest(100);
            }
            self.send_past_queue(NSEventType::LeftMouseUp, 660.0, 430.0);
            rest(300);
            let moved = board() - before;
            println!("  dragged by 60: the board moved by {moved}");
            (moved, during)
        }

        fn press(&self) {
            self.send_past_queue(NSEventType::MouseMoved, 600.0, 430.0);
            self.send_past_queue(NSEventType::LeftMouseDown, 600.0, 430.0);
        }
    }

    fn script(app: &Script) {
        let window = loop {
            rest(100);
            if let Some(window) = SEEN.lock().unwrap().window {
                break window;
            }
        };
        rest(1000);
        let hand = Hand { window };
        println!("the window in front");
        assert_eq!(hand.move_to(700.0), Some(700.0));
        assert!(hand.drag(|| {}).0 > 0.0);
        println!("Mission Control open");
        let overview = MissionControl::open();
        assert_eq!(hand.move_to(710.0), None);
        assert_eq!(hand.move_to(720.0), None);
        println!("closed again");
        drop(overview);
        assert_eq!(hand.move_to(730.0), Some(730.0));
        println!("a drag, during which Mission Control opens");
        let (moved, overview) = hand.drag(MissionControl::open);
        assert!(moved > 0.0);
        let at = SEEN.lock().unwrap().pointer;
        println!("  let go of: the app has the pointer at {at:?}");
        assert_eq!(at, None);
        println!("closed again");
        drop(overview);
        assert_eq!(hand.move_to(740.0), Some(740.0));
        println!("hidden with a button down, shown, and Mission Control open");
        hand.press();
        rest(100);
        for command in [AppCommand::Hide, AppCommand::Open] {
            app.send(command);
            rest(1000);
        }
        let overview = MissionControl::open();
        assert_eq!(hand.move_to(750.0), None);
        println!("closed again");
        drop(overview);
        assert_eq!(hand.move_to(760.0), Some(760.0));
    }

    pub fn main() {
        let dir = tempfile::tempdir().unwrap();
        let (config, root) = (dir.path().join("config"), dir.path().join("data"));
        let project = support::seed(&Store::open(&root).unwrap().into(), 9);
        let settings = Settings {
            data_root: Some(root),
            ..Settings::default()
        };
        let camera = Camera {
            zoom: 0.8,
            x: 300.0,
            y: 100.0,
        };
        let session = Session {
            connection: Session::connection(&settings),
            tabs: vec![SavedTab {
                project: project.clone(),
                name: "Storefront".into(),
                page: "home".into(),
                camera: Some(camera),
                selection: None,
            }],
            active: Some(project),
            window: Some([1100.0, 700.0]),
            ..Session::default()
        };
        session.save(&config).unwrap();

        let event_loop = app::event_loop(Launch::Window).unwrap();
        let (proxy, end) = (event_loop.create_proxy(), event_loop.create_proxy());
        let notify: Notify = Arc::new(move |message| {
            let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
        });
        let service = Service::new(config.clone()).with_known_ports(Vec::new());
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
        let core = Core::new(backend, config, settings);
        let steps = thread::spawn(move || {
            script(&Script(end));
        });
        let watch = Watch {
            frame: Box::new(|core, context| {
                let mut seen = SEEN.lock().unwrap();
                seen.pointer = context.input(|input| input.pointer.hover_pos());
                seen.board = core.tabs.first().map_or(0.0, |tab| tab.camera.x);
                if seen.window.is_none() {
                    seen.window = window_number(core);
                }
            }),
            clock: true,
        };
        app::run_watched(event_loop, core, Launch::Window, None, Some(watch)).unwrap();
        steps.join().unwrap();
        println!("pass");
    }
}
