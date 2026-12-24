//! One-line messages over the page, shown until dismissed.
use super::UiState;
use egui::Rect;

pub(super) fn show(ui: &mut egui::Ui, page: Rect, state: &mut UiState) {
    let _ = (ui, page, &state.notices);
}
