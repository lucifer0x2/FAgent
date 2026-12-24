//! The dot grid behind the board and the pages.
use super::theme;
use egui::{pos2, Rect, Ui};

/// Paints the dots over `rect`.
pub fn dots(ui: &Ui, rect: Rect) {
    let painter = ui.painter().with_clip_rect(rect);
    let mut y = rect.top() + 14.75;
    while y < rect.bottom() {
        let mut x = rect.left() + 32.0;
        while x < rect.right() {
            painter.circle_filled(pos2(x, y), 0.9, theme::DOT);
            x += 25.0;
        }
        y += 25.0;
    }
}
