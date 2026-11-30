//! One window redraw: egui's pass (the panels and the board canvas), the board drawn into
//! its target when what it shows changed, then egui painted into the surface; with
//! `--frame-log`, one timing line per redraw.
use super::App;
use crate::frame_log::{self, FrameTimes};
use crate::ui;
use crate::vello_target::ms as vello_ms;
use std::time::Instant;

impl App {
    pub(super) fn redraw(&mut self) {
        let (Some(win), Some(gpu), Some(painter)) = (&mut self.win, &self.gpu, &mut self.painter)
        else {
            return;
        };
        let Some(surface) = &win.surface else {
            return;
        };
        let started = Instant::now();
        painter.times = FrameTimes::default();
        let input = win.egui.take_egui_input(&win.window);
        let status = ui::Status {
            backend: gpu.describe(),
            draws: painter.draws,
            last_draw_ms: painter.last_draw_ms,
            computes: self.computes,
        };
        let board_tex = painter.board_texture();
        let mut canvas = None;
        let output = self.egui_ctx.run_ui(input, |ui| {
            canvas = ui::build(
                ui,
                ui::Shell {
                    tabs: &mut self.tabs,
                    text: &mut self.text,
                    ime: &self.ime,
                    board: board_tex,
                    status: &status,
                },
            );
        });
        painter.times.ui_ms = vello_ms(started.elapsed());
        win.egui
            .handle_platform_output(&win.window, output.platform_output);
        let ppp = output.pixels_per_point;
        if let Some(rect) = canvas {
            painter.update_board(gpu, &mut self.tabs, rect, f64::from(ppp));
        }
        let t = Instant::now();
        let jobs = self.egui_ctx.tessellate(output.shapes, ppp);
        painter.times.tessellate_ms = vello_ms(t.elapsed());
        let skipped = painter
            .paint(
                gpu,
                surface,
                &win.config,
                &jobs,
                &output.textures_delta,
                ppp,
            )
            .unwrap_or_else(|e| {
                eprintln!("paint: {e}");
                false
            });
        if let Some(log) = &mut self.frame_log {
            let cx = frame_log::Context {
                zoom: self.tabs.active().map_or(0.0, |t| t.camera.zoom),
                reallocs: painter.reallocs,
                computes: self.computes,
                total_ms: vello_ms(started.elapsed()),
            };
            log.record(&painter.times, &cx);
        }
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay);
        self.repaint_at = None;
        if skipped || delay.is_some_and(|d| d.is_zero()) {
            win.window.request_redraw();
        } else if let Some(d) = delay {
            // egui asks for a later repaint (cursor blink, tooltips); `Duration::MAX` = never.
            self.repaint_at = Instant::now().checked_add(d);
        }
    }
}
