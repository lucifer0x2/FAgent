//! The spike's egui UI: tab bar with Fit / 100%, one IME text field, the IME event
//! overlay, a bottom bar, and the board canvas (the Vello texture, panned by dragging and
//! zoomed by pinch or Ctrl/Cmd + scroll).
use crate::ime_log::{code_points, ImeLog};
use crate::tabs::{Camera, Tabs};
use egui::{Color32, Rect, Sense, TextureId};

const BOARD_BG: Color32 = Color32::from_rgb(0xe9, 0xed, 0xf2);

pub struct Status {
    pub backend: String,
    pub draws: usize,
    /// Encode + render + submit of the last board draw (CPU; GPU completion not waited for).
    pub last_draw_ms: f64,
    pub computes: usize,
}

pub struct Shell<'a> {
    pub tabs: &'a mut Tabs,
    pub text: &'a mut String,
    pub ime: &'a ImeLog,
    pub board: TextureId,
    pub status: &'a Status,
}

#[derive(Clone, Copy, PartialEq)]
enum Fit {
    None,
    All,
    Hundred,
}

/// Builds one pass; returns the canvas rect in points.
pub fn build(ui: &mut egui::Ui, shell: Shell<'_>) -> Option<Rect> {
    let Shell {
        tabs,
        text,
        ime,
        board,
        status,
    } = shell;
    let mut fit = Fit::None;
    egui::Panel::top("tabs").show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut select = None;
            for (i, tab) in tabs.list.iter().enumerate() {
                let label = format!("{} ({} frames)", tab.title, tab.frames);
                if ui.selectable_label(i == tabs.active, label).clicked() {
                    select = Some(i);
                }
            }
            if let Some(i) = select {
                tabs.select(i);
            }
            ui.separator();
            if ui.button("Fit").clicked() {
                fit = Fit::All;
            }
            if ui.button("100%").clicked() {
                fit = Fit::Hundred;
            }
            if let Some(tab) = tabs.active() {
                ui.label(format!("zoom {:.1}%", tab.camera.zoom * 100.0));
            }
        });
    });
    egui::Panel::top("input").show(ui, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label("Text field (IME)");
            ui.add(
                egui::TextEdit::singleline(text)
                    .id_salt("ime-field")
                    .hint_text("Type Vietnamese with Telex, e.g. tieesng Vieetj")
                    .desired_width(320.0),
            )
            .labelled_by(label.id);
            ui.monospace(code_points(text));
        });
    });
    egui::Panel::bottom("status").show(ui, |ui| {
        ui.label(format!(
            "Local · Spike · MCP Off · wgpu {} · draws {} · last board draw {:.1} ms CPU · computes {}",
            status.backend, status.draws, status.last_draw_ms, status.computes
        ));
    });
    egui::Panel::right("ime-log")
        .default_size(300.0)
        .show(ui, |ui| {
            ui.heading("IME events");
            ui.label(format!("preedit {} · commit {}", ime.preedits, ime.commits));
            for line in ime.lines() {
                ui.small(line);
            }
        });
    let mut canvas = None;
    egui::CentralPanel::no_frame().show(ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        ui.painter().rect_filled(rect, 0.0, BOARD_BG);
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(board, rect, uv, Color32::WHITE);
        if let Some(tab) = tabs.active_mut() {
            let size = (f64::from(rect.width()), f64::from(rect.height()));
            if !tab.placed || fit == Fit::All {
                tab.camera = Camera::fit(tab.extent, size);
                tab.placed = true;
            } else if fit == Fit::Hundred {
                tab.camera = Camera::hundred(tab.first_frame);
            }
            navigate(ui, &response, rect, &mut tab.camera);
        }
        canvas = Some(rect);
    });
    canvas
}

fn navigate(ui: &egui::Ui, response: &egui::Response, rect: Rect, camera: &mut Camera) {
    if response.dragged() {
        let d = response.drag_delta();
        camera.pan(f64::from(d.x), f64::from(d.y));
    }
    if !response.hovered() {
        return;
    }
    let (zoom, scroll, pointer) =
        ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
    if zoom != 1.0 {
        let at = pointer.unwrap_or(rect.center()) - rect.min;
        camera.zoom_at(f64::from(zoom), f64::from(at.x), f64::from(at.y));
    } else if scroll != egui::Vec2::ZERO {
        camera.pan(f64::from(scroll.x), f64::from(scroll.y));
    }
}
