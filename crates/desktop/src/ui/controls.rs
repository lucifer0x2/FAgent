//! The pill under the board: select, hand, zoom, fit and full screen.
use super::{layout::Cards, widgets, Action, Shell};
use egui::Rect;

pub(super) fn show(
    ui: &mut egui::Ui,
    cards: &Cards,
    board: Rect,
    index: usize,
    shell: &mut Shell<'_>,
    _actions: &mut Vec<Action>,
) {
    let mut ui = widgets::card_ui(ui, cards.controls, "Canvas controls");
    let tab = &mut shell.tabs[index];
    if ui.button("Fit").clicked() {
        tab.fit(super::canvas::area(board, cards.free));
    }
}
