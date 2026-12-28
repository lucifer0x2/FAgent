//! `--auto-zoom`: the window zooms the first tab from Fit to 400% around the canvas
//! center, one step per drawn board, then quits. With `--frame-log` it gives the
//! in-window cost per zoom step (board, egui, surface) without a human on the trackpad.
//! It neither reads nor saves the session (`App::create`, `App::save_session`), so every
//! run starts at Fit on the large board and no session file is touched.
use crate::app::App;
use winit::event_loop::{ActiveEventLoop, ControlFlow};

/// Zoom factor per step (a trackpad pinch gives about 1–4% per event).
const STEP: f64 = 1.03;
const MAX_ZOOM: f64 = 4.0;

#[derive(Default)]
pub struct AutoZoom {
    /// Board draws already seen; the next step waits for a new one.
    seen: usize,
}

impl App {
    pub fn tick_auto_zoom(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        let Some(seen) = self.auto_zoom.as_ref().map(|a| a.seen) else {
            return;
        };
        if self.tabs.list.is_empty() {
            println!("info auto-zoom: no board (--empty)");
            return self.quit(event_loop);
        }
        let shown = self
            .painter
            .as_ref()
            .and_then(|p| p.shown.map(|s| (p.draws, s)));
        let Some((draws, shown)) = shown.filter(|(draws, _)| *draws > seen) else {
            return;
        };
        if let Some(auto) = &mut self.auto_zoom {
            auto.seen = draws;
        }
        let center = (
            f64::from(shown.size.0) / shown.ppp / 2.0,
            f64::from(shown.size.1) / shown.ppp / 2.0,
        );
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        if tab.camera.zoom >= MAX_ZOOM {
            println!("info auto-zoom done");
            return self.quit(event_loop);
        }
        tab.camera.zoom_at(STEP, center.0, center.1);
        self.request_redraw();
    }
}
