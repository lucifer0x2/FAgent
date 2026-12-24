//! `Local · SQLite · MCP on · 127.0.0.1:… · wgpu …`; every item opens its settings section.
use super::{layout, theme, Action, Section, Shell};

pub(super) fn show(ui: &mut egui::Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    egui::Panel::bottom("status")
        .frame(egui::Frame::NONE.fill(theme::CARD))
        .exact_size(layout::STATUS_BAR)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(&shell.status.mode).clicked() {
                    actions.push(Action::Settings(Section::Connection));
                }
                ui.label(shell.renderer);
            });
        });
}
