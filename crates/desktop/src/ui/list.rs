//! Rows of one height that scroll inside a card, under its fixed header. Only the rows in view
//! are laid out, so a list can have tens of thousands of them.
use super::theme;
use egui::{pos2, vec2, Align, Rect, Ui, UiBuilder};

#[derive(Debug, Clone, Copy)]
pub struct List {
    /// The rows' height, and the space between two of them.
    pub row: f32,
    pub gap: f32,
    /// Space above the first row and below the last one; it scrolls with them.
    pub top: f32,
    pub bottom: f32,
    /// Space left and right of a row.
    pub side: f32,
}

/// A row to bring into view, if it is not fully visible already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    /// In the middle, with its surroundings: the row comes from somewhere else.
    Center(usize),
    /// By the shortest way: the row is next to one in view.
    Nearest(usize),
}

impl List {
    pub fn height(&self, count: usize) -> f32 {
        let gaps = count.saturating_sub(1) as f32 * self.gap;
        self.top + count as f32 * self.row + gaps + self.bottom
    }

    /// Calls `add` with every visible row and its rectangle. `salt` keeps the scroll position.
    pub fn show(
        &self,
        ui: &mut Ui,
        body: Rect,
        salt: impl egui::AsIdSalt,
        count: usize,
        reveal: Option<Reveal>,
        mut add: impl FnMut(&mut Ui, usize, Rect),
    ) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(body));
        scroll_bar(&mut ui);
        // Its track ends above the card's round corner.
        let track = Rect::from_min_max(body.min + vec2(0.0, 4.0), body.max - vec2(0.0, 12.0));
        egui::ScrollArea::vertical()
            .id_salt(salt)
            .auto_shrink(false)
            .min_scrolled_height(0.0)
            .scroll_bar_rect(track)
            .show_viewport(&mut ui, |ui, view| {
                ui.set_height(self.height(count));
                let content = ui.max_rect().min;
                if let Some(offset) = reveal.and_then(|row| self.offset(row, count, view)) {
                    let target = content + vec2(0.0, offset);
                    let target = Rect::from_min_size(target, view.size());
                    ui.scroll_to_rect(target, Some(Align::Center));
                }
                let pitch = self.row + self.gap;
                let index = |y: f32| ((y - self.top) / pitch).max(0.0) as usize;
                for row in index(view.top())..count.min(index(view.bottom()) + 1) {
                    let top = content.y + self.top + row as f32 * pitch;
                    let rect = Rect::from_min_max(
                        pos2(body.left() + self.side, top),
                        pos2(body.right() - self.side, top + self.row),
                    );
                    add(ui, row, rect);
                }
            });
    }

    /// As [`List::show`], for a list of a few rows in a popover: the Tab key also gets to those
    /// out of view, and since nothing else tells that there are more, the bar stays. `track` is
    /// where it runs, with its right edge.
    pub fn show_few(
        &self,
        ui: &mut Ui,
        (body, track): (Rect, Rect),
        salt: impl egui::AsIdSalt,
        count: usize,
        mut add: impl FnMut(&mut Ui, usize, Rect),
    ) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(body));
        steady_bar(&mut ui, body.right() - track.right());
        egui::ScrollArea::vertical()
            .id_salt(salt)
            .auto_shrink(false)
            .min_scrolled_height(0.0)
            .scroll_bar_rect(track)
            .show(&mut ui, |ui| {
                ui.set_height(self.height(count));
                let first = ui.max_rect().top() + self.top;
                for row in 0..count {
                    let top = first + row as f32 * (self.row + self.gap);
                    let rect = Rect::from_min_max(
                        pos2(body.left() + self.side, top),
                        pos2(body.right() - self.side, top + self.row),
                    );
                    add(ui, row, rect);
                }
            });
    }

    /// The scroll offset that shows a row; `None` when nothing has to move.
    fn offset(&self, reveal: Reveal, count: usize, view: Rect) -> Option<f32> {
        let (Reveal::Center(row) | Reveal::Nearest(row)) = reveal;
        let top = self.top + row as f32 * (self.row + self.gap);
        let bottom = top + self.row;
        if top >= view.top() && bottom <= view.bottom() {
            return None;
        }
        let offset = match reveal {
            Reveal::Center(_) => (top + bottom - view.height()) / 2.0,
            Reveal::Nearest(_) if top < view.top() => top - self.top,
            Reveal::Nearest(_) => bottom + self.bottom - view.height(),
        };
        let last = (self.height(count) - view.height()).max(0.0);
        Some(offset.clamp(0.0, last))
    }
}

/// A light thumb beside the rows' text, shown while the pointer is over the list.
fn scroll_bar(ui: &mut Ui) {
    let style = &mut ui.spacing_mut().scroll;
    style.bar_width = 7.0;
    style.floating_width = 4.0;
    style.bar_outer_margin = 3.0;
    style.active_handle_opacity = 0.2;
    style.interact_handle_opacity = 0.35;
    style.active_background_opacity = 0.0;
    style.interact_background_opacity = 0.0;
}

/// A thumb that is there whenever something is out of view.
fn steady_bar(ui: &mut Ui, edge: f32) {
    ui.spacing_mut().scroll = egui::style::ScrollStyle {
        bar_width: 4.0,
        floating_width: 4.0,
        bar_outer_margin: edge,
        foreground_color: false,
        dormant_handle_opacity: 1.0,
        active_handle_opacity: 1.0,
        interact_handle_opacity: 1.0,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.0,
        ..ui.spacing().scroll
    };
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, theme::OFF),
        (&mut widgets.hovered, theme::FAINT),
        (&mut widgets.active, theme::FAINT),
    ] {
        (state.bg_fill, state.corner_radius) = (fill, 2.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: List = List {
        row: 34.0,
        gap: 0.0,
        top: 7.0,
        bottom: 8.0,
        side: 0.0,
    };

    fn view(top: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, top), vec2(260.0, 340.0))
    }

    #[test]
    fn a_visible_row_does_not_move() {
        for reveal in [Reveal::Center(0), Reveal::Nearest(9)] {
            assert_eq!(LIST.offset(reveal, 100, view(7.0)), None);
        }
    }

    #[test]
    fn a_row_out_of_view_is_centered_within_the_content() {
        let middle = LIST.offset(Reveal::Center(50), 100, view(0.0)).unwrap();
        assert_eq!(middle + 170.0, 7.0 + 50.5 * 34.0);
        assert_eq!(LIST.offset(Reveal::Center(0), 100, view(500.0)), Some(0.0));
        let last = LIST.height(100) - 340.0;
        assert_eq!(LIST.offset(Reveal::Center(99), 100, view(0.0)), Some(last));
        assert_eq!(LIST.offset(Reveal::Center(0), 3, view(60.0)), Some(0.0));
    }

    #[test]
    fn the_next_row_moves_the_list_by_a_step() {
        let down = LIST.offset(Reveal::Nearest(10), 100, view(0.0)).unwrap();
        assert_eq!(down, 7.0 + 11.0 * 34.0 + 8.0 - 340.0);
        let up = LIST.offset(Reveal::Nearest(9), 100, view(400.0)).unwrap();
        assert_eq!(up, 9.0 * 34.0);
    }
}
