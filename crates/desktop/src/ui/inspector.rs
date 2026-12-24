//! The read-only inspector card.
use super::{layout::Cards, widgets, Action, Shell};

pub(super) fn show(
    ui: &mut egui::Ui,
    cards: &Cards,
    index: usize,
    shell: &mut Shell<'_>,
    _actions: &mut Vec<Action>,
) {
    let Some(card) = cards.inspector else {
        return;
    };
    let mut ui = widgets::card_ui(ui, card, "Inspect");
    ui.label(shell.tabs[index].selection().unwrap_or("Nothing selected"));
}
