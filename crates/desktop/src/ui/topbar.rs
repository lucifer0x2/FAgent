//! The tab bar on top; on macOS it is the window's title bar too.
use super::{layout, theme, widgets, Action, Section, Shell};
use egui::Align;

pub(super) fn show(ui: &mut egui::Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    egui::Panel::top("tabs")
        .frame(egui::Frame::NONE.fill(theme::CARD))
        .exact_size(layout::TOP_BAR)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(96.0);
                if ui.button("Projects").clicked() {
                    actions.push(Action::Select(None));
                }
                for (index, tab) in shell.tabs.iter().enumerate() {
                    if ui.button(tab.name()).clicked() {
                        actions.push(Action::Select(Some(index)));
                    }
                }
                if ui.button("Settings").clicked() {
                    actions.push(Action::Settings(Section::Connection));
                }
            });
            let _ = (Align::Min, widgets::brand);
        });
}
