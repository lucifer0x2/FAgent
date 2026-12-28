//! What the board says when it has no picture: a frame that is still loading or failed, and a
//! project that is loading, empty or cannot be opened.
use super::super::{
    theme,
    widgets::{self, Button, Look},
    Action,
};
use crate::{backend::Live, tab::Tab};
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, Color32, Galley, Painter, Pos2, Rect, Shape, Stroke, Ui,
};
use std::sync::Arc;

/// A placeholder smaller than this has no room for words.
const WORDS: egui::Vec2 = vec2(88.0, 48.0);

const CARD_WIDTH: f32 = 320.0;
const CARD_PADDING: f32 = 24.0;
const BUTTON: egui::Vec2 = vec2(112.0, 36.0);

/// A frame that is not computed yet, or cannot be. `points` is its rounded box.
pub(super) fn placeholder(painter: &Painter, rect: Rect, points: Vec<Pos2>, error: Option<&str>) {
    let border = match error {
        Some(_) => Stroke::new(1.0, theme::DANGER.gamma_multiply(0.5)),
        None => Stroke::new(1.0, theme::LINE),
    };
    painter.add(Shape::convex_polygon(points, theme::CARD, border));
    if rect.width() < WORDS.x || rect.height() < WORDS.y {
        return;
    }
    let inner = rect.shrink2(vec2(16.0, 8.0));
    let Some(error) = error else {
        let style = widgets::regular(theme::SMALL, theme::FAINT);
        widgets::label(painter, inner, Align::Center, "Loading…", &style);
        return;
    };
    let title = widgets::bold(theme::TEXT, theme::DANGER);
    let title = paragraph(painter, "Not drawn", &title, inner.width(), 1);
    let room = ((inner.height() - title.size().y) / 18.0) as usize;
    let text = widgets::regular(theme::SMALL, theme::MUTED);
    let text = paragraph(painter, error, &text, inner.width(), room.clamp(1, 6));
    let height = title.size().y + 4.0 + text.size().y;
    let top = inner.center().y - height / 2.0;
    let below = top + title.size().y + 4.0;
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.galley(pos2(inner.center().x, top), title, theme::DANGER);
    painter.galley(pos2(inner.center().x, below), text, theme::MUTED);
}

/// Centered lines, to be painted at their top center.
fn paragraph(
    painter: &Painter,
    text: &str,
    style: &widgets::Type,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.into(), style.format());
    job.halign = Align::Center;
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: rows,
        ..TextWrapping::default()
    };
    painter.layout_job(job)
}

#[derive(Debug, Clone, PartialEq)]
enum Notice {
    Loading,
    Empty(&'static str, &'static str),
    Failed(&'static str, String),
}

/// What stands in the way of a board.
fn state(tab: &Tab) -> Option<Notice> {
    if let Some(error) = &tab.error {
        let title = match tab.document() {
            Some(_) => "The latest revision cannot be shown",
            None => "This project cannot be shown",
        };
        return Some(Notice::Failed(title, error.clone()));
    }
    let Some(document) = tab.document() else {
        return Some(match &tab.live {
            Live::Lost(error) | Live::Failed(error) => {
                Notice::Failed("This project did not load", error.message.clone())
            }
            _ => Notice::Loading,
        });
    };
    if document.pages.is_empty() {
        let text = "It fills as an agent works on it.";
        return Some(Notice::Empty("This project is empty", text));
    }
    let blank = tab.page().is_none_or(|page| page.frames.is_empty());
    let text = "Frames appear here as an agent adds them.";
    blank.then_some(Notice::Empty("No frames on this page", text))
}

/// The card for [`state`], in the middle of `free`; at its top while an older board is behind.
pub(super) fn notice(ui: &mut Ui, free: Rect, tab: &Tab, index: usize, actions: &mut Vec<Action>) {
    let (title, text, failed) = match state(tab) {
        None => return,
        Some(Notice::Loading) => return loading(ui, free),
        Some(Notice::Empty(title, text)) => (title, text.to_owned(), false),
        Some(Notice::Failed(title, text)) => (title, text, true),
    };
    let width = CARD_WIDTH.min(free.width() - 16.0);
    let inner = width - 2.0 * CARD_PADDING;
    let color = if failed { theme::DANGER } else { theme::INK };
    let title_style = widgets::bold(theme::LARGE, color);
    let heading = paragraph(ui.painter(), title, &title_style, inner, 2);
    let text_style = widgets::regular(theme::TEXT, theme::MUTED);
    let text = paragraph(ui.painter(), &text, &text_style, inner, 8);
    let words = heading.size().y + 6.0 + text.size().y;
    let button = if failed { 18.0 + BUTTON.y } else { 0.0 };
    let size = vec2(width, 2.0 * CARD_PADDING + words + button);
    let mut rect = Rect::from_center_size(free.center(), size);
    if failed && tab.document().is_some() {
        rect = Rect::from_min_size(pos2(rect.left(), free.top() + 20.0), size);
    }
    let mut card = widgets::card_ui(ui, rect, title);
    let top = rect.top() + CARD_PADDING;
    let below = top + heading.size().y + 6.0;
    let painter = card.painter();
    painter.galley(pos2(rect.center().x, top), heading, color);
    painter.galley(pos2(rect.center().x, below), text, Color32::PLACEHOLDER);
    if failed {
        let at = pos2(
            rect.center().x,
            rect.bottom() - CARD_PADDING - BUTTON.y / 2.0,
        );
        let button = Rect::from_center_size(at, BUTTON);
        if Button::new("Try again", Look::Soft)
            .show(&mut card, button)
            .clicked()
        {
            actions.push(Action::Reload(index));
        }
    }
}

fn loading(ui: &mut Ui, free: Rect) {
    let rect = Rect::from_center_size(free.center(), vec2(196.0, 52.0));
    let mut card = widgets::card_ui(ui, rect, "Loading the project");
    let spinner =
        Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(18.0, 18.0));
    card.put(
        spinner,
        egui::Spinner::new().size(18.0).color(theme::ACCENT),
    );
    let text = Rect::from_min_max(pos2(rect.left() + 46.0, rect.top()), rect.max);
    let style = widgets::regular(theme::TEXT, theme::MUTED);
    let name = "Loading the project…";
    widgets::label(card.painter(), text, Align::Min, name, &style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::fixture::{self, node};
    use fagent_server::ApiError;
    use serde_json::json;

    fn tab(nodes: serde_json::Value) -> Tab {
        let mut tab = fixture::tab(nodes);
        fixture::load(&mut tab);
        tab
    }

    #[test]
    fn a_board_without_frames_says_why() {
        let page = node("home", None, "page", json!({}));
        let frame = node("f", Some("home"), "frame", json!({"width":10,"height":10}));
        let title = |tab: &Tab| match state(tab) {
            Some(Notice::Empty(title, _) | Notice::Failed(title, _)) => Some(title),
            _ => None,
        };
        assert_eq!(title(&tab(json!([]))), Some("This project is empty"));
        let blank = tab(json!([page.clone()]));
        assert_eq!(title(&blank), Some("No frames on this page"));
        assert_eq!(state(&tab(json!([page, frame]))), None);

        let mut waiting = Tab::new("p".into(), "P".into());
        assert_eq!(state(&waiting), Some(Notice::Loading));
        waiting.live = Live::Lost(ApiError::new("PROJECT_NOT_FOUND", "No such project").into());
        assert_eq!(title(&waiting), Some("This project did not load"));
    }
}
