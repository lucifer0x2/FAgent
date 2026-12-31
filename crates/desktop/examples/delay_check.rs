//! How far a dragged board follows the pointer behind, and whether it moves in every frame after
//! a rest. The real window and app on a temporary project; the pointer's events are put into the
//! app's own queue, so the pointer of the machine stays where it is. macOS only, like the
//! screen's clock it is about.
//!
//! `cargo run --release -p fagent-desktop --example delay_check -- [free]`
//!
//! With `free` the window is drawn without the screen's clock, as before there was one. The window
//! has to stay in sight; it takes about 20 seconds.
#[cfg(target_os = "macos")]
#[path = "support/quit.rs"]
mod quit;
#[cfg(target_os = "macos")]
#[path = "support/screen.rs"]
mod screen;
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
    use super::{quit::Script, screen, support};
    use fagent_desktop::{
        app::{self, Launch, UserEvent, Watch},
        backend::{Backend, Notify},
        board::Camera,
        core::Core,
        secrets::MemorySecrets,
        service::Service,
        session::{SavedTab, Session},
        settings::Settings,
    };
    use fagent_storage::Store;
    use objc2::{msg_send, rc::Retained, runtime::AnyObject, ClassType, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::NSPoint;
    use objc2_quartz_core::CACurrentMediaTime;
    use std::{
        sync::{Arc, Mutex},
        thread,
        time::Duration,
    };

    /// One refresh of a 60 Hz screen, for the steps after a rest.
    const TICK: f64 = 1.0 / 60.0;

    /// The window's number, once the board is loaded.
    static WINDOW: Mutex<Option<isize>> = Mutex::new(None);

    fn now() -> f64 {
        CACurrentMediaTime()
    }

    fn rest(seconds: f64) {
        thread::sleep(Duration::from_secs_f64(seconds.max(0.0)));
    }

    /// The window's own events, `x` points from its left edge.
    struct Hand {
        window: isize,
    }

    impl Hand {
        fn send(&self, kind: NSEventType, x: f64) {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                NSPoint::new(x, 430.0),
                NSEventModifierFlags::empty(),
                now(),
                self.window,
                None,
                0,
                1,
                1.0,
            )
            .unwrap();
            // SAFETY: AppKit takes events for its queue from every thread.
            unsafe {
                let app: Retained<AnyObject> = msg_send![NSApplication::class(), sharedApplication];
                let () = msg_send![&*app, postEvent: &*event, atStart: false];
            }
        }

        /// Presses, rests, and moves from `from` by `steps` of `step` points, `every` seconds,
        /// the first `after` seconds after a refresh. Returns when it was where, and what was
        /// shown until it had rested again.
        fn drag(&self, from: f64, steps: usize, step: f64, every: f64, after: f64) -> Drag {
            self.send(NSEventType::MouseMoved, from);
            self.send(NSEventType::LeftMouseDown, from);
            // egui takes a press for a drag once it has moved some points.
            self.send(
                NSEventType::LeftMouseDragged,
                from + 10.0_f64.copysign(step),
            );
            // Longer than the clock takes to stop.
            rest(0.7);
            let refresh = screen::take().last().map(|shown| shown.0);
            let from = from + 10.0_f64.copysign(step);
            let ago = refresh.map_or(0.0, |refresh| (now() - refresh) % TICK);
            let start = now() - ago + 2.0 * TICK + after;
            rest(start - now());
            let mut sent = Vec::new();
            for index in 1..=steps {
                let x = from + index as f64 * step;
                self.send(NSEventType::LeftMouseDragged, x);
                sent.push((now(), x));
                rest(start + index as f64 * every - now());
            }
            rest(0.25);
            self.send(NSEventType::LeftMouseUp, sent.last().unwrap().1);
            Drag {
                sent,
                shown: screen::take(),
            }
        }
    }

    struct Drag {
        sent: Vec<(f64, f64)>,
        /// Noted with the frames: where the board is.
        shown: Vec<screen::Shown>,
    }

    impl Drag {
        /// By how many ms a step was sent too late at most: sleep is not exact.
        fn unsteady(&self, every: f64) -> f64 {
            let start = self.sent[0].0;
            let late = |(index, sent): (usize, &(f64, f64))| sent.0 - start - index as f64 * every;
            self.sent.iter().enumerate().map(late).fold(0.0, f64::max) * 1e3
        }

        /// For every frame in the middle of the move: ms since the pointer was where it shows it.
        fn delays(&self) -> Vec<f64> {
            let (Some(last), Some(end)) = (self.shown.last(), self.sent.last()) else {
                return Vec::new();
            };
            let sent = &self.sent;
            let middle = &sent[sent.len() / 5..sent.len() * 19 / 20];
            let delay = |&(at, board): &(f64, f64)| {
                // The board rests where the pointer does.
                let x = end.1 + board - last.1;
                let nearest = middle.iter().find(|sent| (sent.1 - x).abs() < 0.5)?;
                Some((at - nearest.0) * 1e3)
            };
            self.shown.iter().filter_map(delay).collect()
        }

        /// How far the board moved in each refresh, from the first that moved it.
        fn moves(&self) -> Vec<f64> {
            let mut moves = Vec::new();
            for pair in self.shown.windows(2) {
                let refreshes = ((pair[1].0 - pair[0].0) / TICK).round().max(1.0);
                let moved = (pair[1].1 - pair[0].1).abs();
                if moves.is_empty() {
                    if moved > 0.0 {
                        moves.push(moved);
                    }
                    continue;
                }
                moves.extend((1..refreshes as usize).map(|_| 0.0));
                moves.push(moved);
            }
            moves
        }
    }

    /// Sleeps end on time only for threads that matter to the user.
    fn matters() {
        extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        // SAFETY: declared as in <pthread/qos.h>; it only concerns this thread.
        unsafe { pthread_set_qos_class_self_np(0x21, 0) };
    }

    fn script() {
        matters();
        let window = loop {
            rest(0.1);
            if let Some(window) = *WINDOW.lock().unwrap() {
                break window;
            }
        };
        rest(1.0);
        let hand = Hand { window };
        let mut delays = Vec::new();
        for turn in 0..6 {
            let (from, step) = if turn % 2 == 0 {
                (500.0, 4.0)
            } else {
                (1000.0, -4.0)
            };
            delays.extend(hand.drag(from, 125, step, 0.004, 0.0).delays());
        }
        delays.sort_by(f64::total_cmp);
        assert!(
            !delays.is_empty(),
            "the board did not move: is the window in sight?"
        );
        let at = |q: f64| delays[((delays.len() - 1) as f64 * q).round() as usize];
        println!(
            "pointer to screen, ms: p10 {:.0}, median {:.0}, p90 {:.0} ({} frames)",
            at(0.1),
            at(0.5),
            at(0.9),
            delays.len()
        );
        println!("points moved in each refresh after a rest, 12 sent for each:");
        let phases = [0.0, 1.0, 2.0, 4.0, 6.0, 10.0, 14.0, 15.5];
        let mut still = 0;
        for (turn, after) in phases.into_iter().enumerate() {
            let (from, step) = if turn % 2 == 0 {
                (600.0, 12.0)
            } else {
                (840.0, -12.0)
            };
            let drag = hand.drag(from, 16, step, TICK, after / 1e3);
            let mut moves = drag.moves();
            moves.truncate(12);
            still += moves.iter().filter(|moved| **moved == 0.0).count();
            let moves: Vec<String> = moves.iter().map(|moved| format!("{moved:2.0}")).collect();
            println!(
                "  {after:4.1} ms after the refresh: {}   (sent up to {:.1} ms late)",
                moves.join(" "),
                drag.unsteady(TICK)
            );
        }
        let still = still as f64 / phases.len() as f64;
        println!("still refreshes in the first 12: {still:.1}");
    }

    /// The window to send events to, once the board is there.
    fn window_number(core: &Core) -> Option<isize> {
        let tab = core.tabs.first()?;
        if tab.board().frames.is_empty() || tab.remaining() > 0 {
            return None;
        }
        let windows = NSApplication::sharedApplication(MainThreadMarker::new()?).windows();
        let window = windows
            .iter()
            .find(|window| window.frame().size.width > 900.0)?;
        Some(window.windowNumber())
    }

    pub fn main() {
        let free = std::env::args().any(|word| word == "free");
        let dir = tempfile::tempdir().unwrap();
        let (config, root) = (dir.path().join("config"), dir.path().join("data"));
        let project = support::seed(&Store::open(&root).unwrap().into(), 60);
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
            window: Some([1440.0, 860.0]),
            ..Session::default()
        };
        session.save(&config).unwrap();
        screen::watch();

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
            let _end = Script(end);
            script();
        });
        let watch = Watch {
            frame: Box::new(|core| {
                screen::note(core.tabs.first().map_or(0.0, |tab| tab.camera.x));
                let mut window = WINDOW.lock().unwrap();
                if window.is_none() {
                    *window = window_number(core);
                }
            }),
            clock: !free,
        };
        let clock = if free { "without" } else { "with" };
        println!("{clock} the screen's clock");
        app::run_watched(event_loop, core, Launch::Window, None, Some(watch)).unwrap();
        steps.join().unwrap();
    }
}
