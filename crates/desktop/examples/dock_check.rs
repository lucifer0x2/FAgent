//! Whether the app has its picture in the Dock after every way of being hidden and shown again,
//! however soon. Drives the real app with an invisible window and asks the Dock's own log what
//! became of the tile: no call tells an app. It takes the focus for about a minute. Reading that
//! log needs an administrator's account.
//!
//! `cargo run --release -p fagent-desktop --example dock_check -- [milliseconds hidden]...`
#[cfg(target_os = "macos")]
#[path = "support/quit.rs"]
mod quit;

#[cfg(target_os = "macos")]
fn main() {
    check::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("only macOS has the Dock");
}

#[cfg(target_os = "macos")]
mod check {
    use super::quit::Script;
    use fagent_desktop::{
        app::{self, AppCommand, Launch, UserEvent, Watch},
        backend::{Backend, Notify},
        core::Core,
        secrets::MemorySecrets,
        service::Service,
        settings::Settings,
    };
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex},
        thread,
        time::Duration,
    };

    /// The Dock keeps a tile for about 550 ms after its app left.
    const HIDDEN: [u64; 10] = [0, 30, 100, 200, 300, 400, 500, 600, 1000, 2000];

    /// The log says whose picture it is but not whose tile, and another app may open or close
    /// meanwhile. What the app itself does wrong it does every time.
    const TRIES: usize = 3;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Tile {
        Inserted,
        Removed,
        /// The app's picture was given to it.
        Picture,
    }

    /// What the Dock did, in its order.
    #[derive(Clone, Default)]
    struct Tiles(Arc<Mutex<Vec<Tile>>>);

    impl Tiles {
        fn follow() -> (Self, Child) {
            let picture = format!(" SetProcessBitmap psn=({})", own_number());
            let mut log = Command::new("/usr/bin/log")
                .args(["stream", "--level", "debug", "--style", "compact"])
                .args(["--predicate", "subsystem == 'com.apple.dock'"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("the system's log");
            let lines = BufReader::new(log.stdout.take().unwrap()).lines();
            let tiles = Self::default();
            let seen = tiles.clone();
            thread::spawn(move || {
                for line in lines.map_while(Result::ok) {
                    let tile = match line {
                        line if line.contains("Inserting tile") => Tile::Inserted,
                        line if line.contains("Removing tiles") => Tile::Removed,
                        line if line.contains(&picture) => Tile::Picture,
                        _ => continue,
                    };
                    seen.0.lock().unwrap().push(tile);
                }
            });
            (tiles, log)
        }

        fn count(&self) -> usize {
            self.0.lock().unwrap().len()
        }

        fn since(&self, count: usize) -> Vec<Tile> {
            self.0.lock().unwrap()[count..].to_vec()
        }
    }

    /// The app's number as the Dock writes it, `0x0 0x123456`.
    fn own_number() -> String {
        let me = format!("pid={}", std::process::id());
        let found = Command::new("lsappinfo").args(["find", &me]).output();
        let found = String::from_utf8(found.expect("lsappinfo").stdout).unwrap();
        // `ASN:0x0-0x123456-"name":`
        let mut parts = found.trim_start_matches("ASN:").split(['-', ':']);
        match (parts.next(), parts.next()) {
            (Some(high), Some(low)) if low.starts_with("0x") => format!("{high} {low}"),
            _ => panic!("the system does not know this app: {found:?}"),
        }
    }

    pub fn run() {
        let mut hidden: Vec<u64> = std::env::args()
            .skip(1)
            .map(|ms| ms.parse().expect("milliseconds"))
            .collect();
        if hidden.is_empty() {
            hidden = HIDDEN.to_vec();
        }
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let settings = Settings {
            data_root: Some(dir.path().join("data")),
            ..Settings::default()
        };
        let event_loop = app::event_loop(Launch::Hidden).unwrap();
        let proxy = event_loop.create_proxy();
        let script = Script(event_loop.create_proxy());
        let notify: Notify = Arc::new(move |message| {
            let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
        });
        let service = Service::new(config.clone()).with_known_ports(Vec::new());
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
        let core = Core::new(backend, config, settings);

        let (tiles, mut log) = Tiles::follow();
        let steps = thread::spawn(move || {
            let after = |command, ms| {
                let before = tiles.count();
                script.send(command);
                thread::sleep(Duration::from_millis(ms));
                tiles.since(before)
            };
            // The Dock takes a picture for an app without a tile, too.
            let has_picture = |tiles: &[Tile]| {
                tiles.contains(&Tile::Inserted) && tiles.last() == Some(&Tile::Picture)
            };
            thread::sleep(Duration::from_secs(2));
            let is_right = |ms: u64| {
                let first = after(AppCommand::Open, 1500);
                assert!(!first.is_empty(), "the Dock's log cannot be read");
                after(AppCommand::Hide, ms);
                let back = after(AppCommand::Open, 1500);
                let gone = after(AppCommand::Hide, 1200);
                let ok = has_picture(&first) && has_picture(&back) && gone == [Tile::Removed];
                println!("hidden for {ms} ms: {}", if ok { "ok" } else { "WRONG" });
                if !ok {
                    println!("  shown {first:?}\n  shown again {back:?}\n  hidden {gone:?}");
                }
                ok
            };
            let wrong = |ms: &u64| !(0..TRIES).any(|_| is_right(*ms));
            hidden.into_iter().filter(wrong).collect::<Vec<_>>()
        });
        let watch = Watch {
            frame: Box::new(|_, _| make_invisible()),
            clock: true,
        };
        app::run_watched(event_loop, core, Launch::Hidden, None, Some(watch)).unwrap();
        let _ = log.kill();
        let _ = log.wait();
        let wrong = steps.join().unwrap();
        assert!(
            wrong.is_empty(),
            "no tile with the picture after {wrong:?} ms"
        );
        println!("pass");
    }

    /// Only the app's window: its item in the menu bar has one, too.
    fn make_invisible() {
        let mtm = MainThreadMarker::new().expect("frames are drawn on the main thread");
        for window in NSApplication::sharedApplication(mtm).windows() {
            if window.canBecomeMainWindow() {
                window.setAlphaValue(0.0);
                window.setIgnoresMouseEvents(true);
            }
        }
    }
}
