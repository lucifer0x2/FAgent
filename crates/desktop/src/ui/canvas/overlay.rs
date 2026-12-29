//! What is written over the board about the selected node: its size, and how far it is from the
//! top and left edges of its root frame. The numbers are the inspector's computed bounds. Nothing
//! here takes the pointer, and the board's picture does not change.
use super::{
    free, label_gap,
    measure::{self, Line, Room},
    on_screen, LABEL_HEIGHT, LABEL_MIN_TEXT, LABEL_TEXT,
};
use crate::{
    tab::Tab,
    ui::{
        layout::Cards,
        theme,
        widgets::{self, Type},
    },
};
use egui::{emath::GuiRounding, pos2, vec2, Align, Color32, Rect, Ui, Vec2};

/// Between a label and what is around the free board.
const MARGIN: f32 = 6.0;

/// A text on a surface of its own.
struct Tag {
    style: Type,
    fill: Color32,
    height: f32,
    padding: f32,
}

impl Tag {
    /// The node's size.
    fn badge() -> Self {
        Self {
            style: widgets::bold(theme::SMALL, Color32::WHITE),
            fill: theme::ACCENT,
            height: 18.0,
            padding: 6.0,
        }
    }

    /// A distance, on its line.
    fn distance() -> Self {
        Self {
            style: widgets::bold(theme::SMALL, theme::ACCENT),
            fill: theme::CARD,
            height: 16.0,
            padding: 4.0,
        }
    }

    fn size(&self, ui: &Ui, text: &str) -> Vec2 {
        let width = widgets::width(ui.painter(), text, &self.style).ceil();
        vec2(width + 2.0 * self.padding, self.height)
    }

    fn show(&self, ui: &Ui, canvas: Rect, rect: Rect, text: &str) {
        let painter = ui.painter_at(canvas);
        painter.rect_filled(rect, 4.0, self.fill);
        widgets::label(&painter, rect, Align::Center, text, &self.style);
    }
}

pub(super) fn show(ui: &Ui, canvas: Rect, cards: &Cards, tab: &Tab) {
    // Nothing to measure while its frame is not computed, or draws nothing for it.
    let Some(bounds) = tab.selected_bounds() else {
        return;
    };
    let (Some(node), Some(frame)) = (tab.shape(&bounds.id), tab.shape(&bounds.frame_id)) else {
        return;
    };
    let pixels_per_point = ui.pixels_per_point();
    // As the outline has it.
    let place = |rect| on_screen(&tab.camera, canvas, rect).round_to_pixels(pixels_per_point);
    let (node, frame) = (place(node.rect), place(frame.rect));
    let room = Room {
        areas: areas(cards).into(),
        names: names(ui, canvas, tab),
        pixels_per_point,
    };

    let tag = Tag::distance();
    let mut labels = Vec::new();
    // For a root frame both distances are 0.
    for (line, from_frame) in [
        (Line::up(node, frame), bounds.y),
        (Line::left(node, frame), bounds.x),
    ] {
        let Some(text) = measure::distance(from_frame.into()) else {
            continue;
        };
        for dash in line.dashes(canvas, pixels_per_point) {
            ui.painter_at(canvas).rect_filled(dash, 0.0, theme::ACCENT);
        }
        let label = line.label(tag.size(ui, &text), &room);
        labels.extend(label.map(|rect| (rect, text)));
    }
    let taken: Vec<Rect> = labels.iter().map(|(rect, _)| *rect).collect();
    let text = measure::size(bounds.width.into(), bounds.height.into());
    let badge = Tag::badge();
    if let Some(rect) = measure::badge(node, badge.size(ui, &text), &room, &taken) {
        badge.show(ui, canvas, rect, &text);
    }
    for (rect, text) in labels {
        tag.show(ui, canvas, rect, &text);
    }
}

/// The board between the side cards: above the zoom controls, then left and right of them.
fn areas(cards: &Cards) -> [Rect; 3] {
    let controls = cards.controls;
    let beside = cards.free.with_min_y(controls.top());
    [
        free(cards),
        beside.with_max_x(controls.left()),
        beside.with_min_x(controls.right()),
    ]
    .map(|area| area.shrink(MARGIN))
}

/// The frame names on show, where `frames` paints them.
fn names(ui: &Ui, canvas: Rect, tab: &Tab) -> Vec<Rect> {
    let room = tab.board().headroom() * tab.camera.zoom;
    let (Some(gap), Some(page)) = (label_gap(room as f32), tab.page()) else {
        return Vec::new();
    };
    let style = widgets::bold(theme::TEXT, theme::MUTED);
    let frames = page.frames.iter().zip(&tab.board().frames);
    let names = frames.filter_map(|(frame, at)| {
        let rect = on_screen(&tab.camera, canvas, [at.x, at.y, at.width, at.height]);
        let corner = pos2(rect.left(), rect.top() - gap - LABEL_HEIGHT);
        let whole = Rect::from_min_size(corner, vec2(rect.width(), LABEL_HEIGHT));
        if !whole.intersects(canvas) || whole.width() < LABEL_TEXT + LABEL_MIN_TEXT {
            return None;
        }
        let text = LABEL_TEXT + widgets::width(ui.painter(), &frame.name, &style);
        Some(whole.with_max_x(whole.right().min(whole.left() + text)))
    });
    names.collect()
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
