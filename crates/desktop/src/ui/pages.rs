//! The project and pages card.
use super::{widgets, Action, Shell};
use egui::Rect;

pub(super) fn show(
    ui: &mut egui::Ui,
    card: Rect,
    index: usize,
    shell: &mut Shell<'_>,
    _actions: &mut Vec<Action>,
) {
    let mut ui = widgets::card_ui(ui, card, "Project and pages");
    let tab = &mut shell.tabs[index];
    let pages: Vec<_> = tab.document().map_or(Vec::new(), |document| {
        let page = |page: &crate::board::Page| (page.id.clone(), page.name.clone());
        document.pages.iter().map(page).collect()
    });
    for (id, name) in pages {
        if ui.button(name).clicked() {
            tab.show_page(&id);
        }
    }
}
