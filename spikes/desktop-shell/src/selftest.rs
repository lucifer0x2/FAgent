//! `--self-test`: a scripted run of the window through the same `hide` / `show` / `quit`
//! paths the close button and the tray menu use. Prints `selftest <check> pass|fail …`
//! and `phase <name>` lines (an external RSS sampler aligns on them); the process exit
//! code is the number of failed checks.
use crate::app::App;
use crate::parity;
use crate::session::Session;
use crate::tabs::Camera;
use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow};

const PROBE: Camera = Camera {
    zoom: 0.37,
    x: -123.0,
    y: 45.0,
};

#[derive(Default)]
pub struct SelfTest {
    step: usize,
    at: Option<Instant>,
    before: Option<(Session, usize, usize)>,
    /// The session file found at launch (applied before the first draw).
    pub saved: Option<Session>,
    pub failures: usize,
}

impl SelfTest {
    fn check(&mut self, name: &str, ok: bool, detail: &str) {
        if !ok {
            self.failures += 1;
        }
        println!(
            "selftest {name} {} {detail}",
            if ok { "pass" } else { "fail" }
        );
    }
}

fn phase(app: &App, name: &str) {
    println!(
        "phase {name} t_ms={} pid={}",
        app.started.elapsed().as_millis(),
        std::process::id()
    );
}

impl App {
    pub fn tick_self_test(&mut self, event_loop: &ActiveEventLoop) {
        let Some(mut test) = self.self_test.take() else {
            return;
        };
        let now = Instant::now();
        let pause = Duration::from_millis(self.args.pause_ms);
        if test.at.is_some_and(|at| now < at) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(test.at.unwrap_or(now)));
            self.self_test = Some(test);
            return;
        }
        test.at = None;
        let draws = self.painter.as_ref().map_or(0, |p| p.draws);
        match test.step {
            0 if draws == 0 && !self.tabs.list.is_empty() => {
                test.at = Some(now + Duration::from_millis(50))
            }
            0 => {
                // After the first draw, so a Fit applied by the UI shows up as a mismatch.
                match test.saved.take() {
                    Some(saved) => {
                        let now = Session::of(&self.tabs);
                        let detail = format!("after first draw: {now:?}");
                        test.check("session_restore", now == saved, &detail);
                    }
                    None => println!("selftest session_restore skip no saved session"),
                }
                phase(self, "loaded");
                // `--empty`: nothing to draw or hide-check; hold the idle phase, then quit.
                test.step = if self.tabs.list.is_empty() { 8 } else { 2 };
                test.at = Some(now + pause);
            }
            2 => {
                let other = (self.tabs.active + 1) % self.tabs.list.len().max(1);
                self.tabs.select(other);
                if let Some(tab) = self.tabs.active_mut() {
                    tab.camera = PROBE;
                    tab.placed = true;
                }
                self.request_redraw();
                test.before = Some((Session::of(&self.tabs), self.computes, draws));
                test.step = 3;
            }
            3 if test.before.as_ref().is_some_and(|b| draws <= b.2) => {
                test.at = Some(now + Duration::from_millis(20));
            }
            3 => {
                test.before = Some((Session::of(&self.tabs), self.computes, draws));
                phase(self, "before_hide");
                self.hide();
                let win = self.win.as_ref();
                let invisible = win.is_some_and(|w| w.window.is_visible() == Some(false));
                let released = win.is_some_and(|w| w.surface.is_none());
                let target = self.painter.as_ref().and_then(|p| p.vello.size());
                test.check(
                    "hide",
                    invisible && released && target == Some((1, 1)),
                    &format!("visible=false:{invisible} surface_released:{released} board_target={target:?}"),
                );
                phase(self, "hidden");
                test.step = 4;
                test.at = Some(now + pause.max(Duration::from_secs(1)));
            }
            4 => {
                test.check(
                    "alive_while_hidden",
                    self.hidden,
                    "event loop still running",
                );
                self.show();
                test.step = 5;
            }
            5 if test.before.as_ref().is_some_and(|b| draws <= b.2) => {
                test.at = Some(now + Duration::from_millis(20));
            }
            5 => {
                let (session, computes, _) = test.before.take().expect("state before hide");
                let now_session = Session::of(&self.tabs);
                test.check(
                    "restore_after_show",
                    now_session == session && self.computes == computes,
                    &format!(
                        "active={} camera={:?} computes_delta={}",
                        now_session.active,
                        self.tabs.active().map(|t| t.camera),
                        self.computes - computes
                    ),
                );
                phase(self, "shown");
                test.step = 6;
                test.at = Some(now + pause);
            }
            // Gate 1 in the window, last so the CPU reference does not inflate the RSS
            // phases above: the first tab at Fit, drawn, then read back.
            6 => {
                phase(self, "parity");
                self.tabs.select(0);
                if let Some(tab) = self.tabs.active_mut() {
                    tab.placed = false;
                }
                self.request_redraw();
                test.before = Some((Session::of(&self.tabs), self.computes, draws));
                test.step = 7;
            }
            7 if test.before.as_ref().is_some_and(|b| draws <= b.2) => {
                test.at = Some(now + Duration::from_millis(20));
            }
            7 => {
                self.window_parity(&mut test);
                test.step = 8;
            }
            8 => {
                println!("selftest done failures={}", test.failures);
                test.step = 9;
                self.self_test = Some(test);
                return self.quit(event_loop);
            }
            _ => {}
        }
        if let Some(at) = test.at {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        } else {
            event_loop.set_control_flow(ControlFlow::Poll);
        }
        self.self_test = Some(test);
    }

    /// Gate 1 in the window: the board texture egui shows, read back, against
    /// `vello_cpu` for the same view and size.
    fn window_parity(&mut self, test: &mut SelfTest) {
        let (Some(gpu), Some(painter)) = (&self.gpu, &self.painter) else {
            return;
        };
        let (Some(shown), Some(tab)) = (painter.shown, self.tabs.list.get(self.tabs.active)) else {
            return test.check("window_parity", false, "nothing drawn");
        };
        let Some(gpu_px) = painter.vello.read_straight(&gpu.device, &gpu.queue) else {
            return test.check("window_parity", false, "readback failed");
        };
        let mut cpu = match parity::cpu_board(tab.screens) {
            Ok(cpu) => cpu,
            Err(e) => return test.check("window_parity", false, &e),
        };
        let cpu_px = parity::cpu_render(&mut cpu, &shown.view(), shown.size);
        let straight = parity::compare(&gpu_px, &cpu_px, false);
        let white = parity::compare(&gpu_px, &cpu_px, true);
        test.check(
            "window_parity",
            straight.pass() && white.pass(),
            &format!(
                "tab={:?} size={:?} scale={:.4} over8_straight={:.4}% (alpha<128: {}) max={} over8_white={:.4}% max={}",
                tab.title,
                shown.size,
                shown.view().scale,
                straight.fraction() * 100.0,
                straight.translucent,
                straight.max,
                white.fraction() * 100.0,
                white.max
            ),
        );
        if let Some(dir) = &self.args.out {
            let _ = std::fs::create_dir_all(dir);
            let _ = parity::write_png(&dir.join("window-gpu.png"), &gpu_px, shown.size);
            let _ = parity::write_png(&dir.join("window-cpu.png"), &cpu_px, shown.size);
        }
    }
}
