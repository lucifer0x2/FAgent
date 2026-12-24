//! The bars that are always there: tabs on top, notices under them, the state at the bottom.
use super::{theme, Action, Section, Shell, UiState};
use crate::backend::Live;
use egui::{Align, Layout, RichText};

pub(super) fn tab_bar(ui: &mut egui::Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    egui::Panel::top("tabs").show(ui, |ui| {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let home = ui.selectable_label(shell.active.is_none(), "Projects");
            if home.clicked() {
                actions.push(Action::Select(None));
            }
            ui.separator();
            egui::ScrollArea::horizontal()
                .id_salt("tab-strip")
                .show(ui, |ui| {
                    for (index, tab) in shell.tabs.iter().enumerate() {
                        ui.push_id(&tab.project, |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let label =
                                ui.selectable_label(shell.active == Some(index), tab.name());
                            if label.clicked() {
                                actions.push(Action::Select(Some(index)));
                            }
                            let close = ui
                                .add(egui::Button::new(RichText::new("×").weak()).frame(false))
                                .on_hover_text("Close tab");
                            if close.clicked() || label.middle_clicked() {
                                actions.push(Action::Close(index));
                            }
                            ui.add_space(6.0);
                        });
                    }
                });
        });
        ui.add_space(3.0);
    });
}

pub(super) fn notices(ui: &mut egui::Ui, state: &mut UiState) {
    if state.notices.is_empty() {
        return;
    }
    egui::Panel::top("notices").show(ui, |ui| {
        let mut dismissed = None;
        for (index, notice) in state.notices.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("×").on_hover_text("Dismiss").clicked() {
                    dismissed = Some(index);
                }
                ui.label(notice);
            });
        }
        if let Some(index) = dismissed {
            state.notices.remove(index);
        }
    });
}

/// `Local · SQLite · MCP Off · Metal …`; every item opens its settings section.
pub(super) fn bottom_bar(ui: &mut egui::Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    egui::Panel::bottom("status").show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut item = |ui: &mut egui::Ui, text: &str, section: Section| {
                let button = egui::Button::new(RichText::new(text).small()).frame(false);
                if ui.add(button).clicked() {
                    actions.push(Action::Settings(section));
                }
            };
            let status = shell.status;
            item(ui, &status.mode, Section::Connection);
            if let Some(database) = &status.database {
                item(ui, database, Section::Database);
                item(ui, &status.mcp(), Section::Mcp);
            }
            if status.listener.is_some() && ui.small_button("Copy MCP URL").clicked() {
                actions.push(Action::CopyMcpUrl);
            }
            ui.label(RichText::new(shell.renderer).small().weak());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(index) = shell.active.filter(|index| *index < shell.tabs.len()) {
                    tab_state(ui, shell, index, actions);
                }
            });
        });
    });
}

/// How current the tab in front is, right to left.
fn tab_state(ui: &mut egui::Ui, shell: &Shell<'_>, index: usize, actions: &mut Vec<Action>) {
    let tab = &shell.tabs[index];
    let small = |text: String| RichText::new(text).small();
    if let Some(document) = tab.document() {
        ui.label(small(format!("Revision {}", document.revision)).weak());
    }
    let frames = tab.page().map_or(0, |page| page.frames.len());
    if tab.remaining() > 0 {
        ui.label(small(format!(
            "Loading {} of {frames}",
            frames.saturating_sub(tab.remaining())
        )));
        ui.add(egui::Spinner::new().size(12.0));
    }
    let mut reload = |ui: &mut egui::Ui| {
        if ui.small_button("Reload").clicked() {
            actions.push(Action::Reload(index));
        }
    };
    match &tab.live {
        Live::On => {}
        Live::Reconnecting => {
            ui.label(small("Reconnecting…".into()).color(theme::DANGER));
        }
        Live::Off => {
            reload(ui);
            ui.label(small("No live updates: reload for latest".into()));
        }
        Live::Failed(error) | Live::Lost(error) => {
            reload(ui);
            ui.label(small(error.message.clone()).color(theme::DANGER));
        }
    }
}
