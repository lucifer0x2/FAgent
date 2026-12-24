//! The layers card: the page's frames as a tree that opens one level at a time.
use super::widgets;
use crate::tab::Tab;
use egui::Rect;

pub(super) fn show(ui: &mut egui::Ui, card: Rect, tab: &mut Tab) {
    let mut ui = widgets::card_ui(ui, card, "Layers");
    let frames: Vec<_> = tab.page().map_or(Vec::new(), |page| {
        let frame = |frame: &crate::board::FrameSpec| (frame.id.clone(), frame.name.clone());
        page.frames.iter().map(frame).collect()
    });
    for (id, name) in frames {
        if ui.button(name).clicked() {
            tab.select(Some(id.clone()));
            tab.focus(id);
        }
    }
}
