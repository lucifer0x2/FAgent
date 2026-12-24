//! The board canvas: the Vello texture, pan and zoom, selection, and what egui draws over it
//! (frame names, frames still loading, the selection outline).
use super::{layout::Cards, theme, Action, Shell};
use crate::{
    board::{Area, Camera},
    tab::Tab,
};
use egui::{
    text::{LayoutJob, TextWrapping},
    Color32, FontId, Painter, Rect, Sense, Stroke, StrokeKind,
};

/// A frame narrower than this on screen has no room for its name.
const LABEL_MIN_WIDTH: f32 = 40.0;
const LABEL_HEIGHT: f32 = 18.0;

/// `part` of the board as the camera sees it.
pub(super) fn area(board: Rect, part: Rect) -> Area {
    let at = part.min - board.min;
    Area {
        x: at.x.into(),
        y: at.y.into(),
        width: part.width().into(),
        height: part.height().into(),
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    cards: &Cards,
    index: usize,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let board = shell.board;
    let tab = &mut shell.tabs[index];
    let free = area(rect, cards.free);
    let id = ui.scope_id().with(("board", &tab.project));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Design board"));
    if !tab.placed && tab.document().is_some() {
        tab.fit(free);
    }
    if let Some(node) = tab.take_focus() {
        tab.fit_frame(&node, free);
    }
    navigate(ui, &response, rect, &mut tab.camera);
    if let Some(at) = response.interact_pointer_pos() {
        let at = at - rect.min;
        if response.clicked() {
            tab.select_at(f64::from(at.x), f64::from(at.y));
        }
    }
    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().image(board, rect, uv, Color32::WHITE);
    overlay(ui, rect, tab);
    message(ui, rect, tab, index, actions);
}

fn navigate(ui: &egui::Ui, response: &egui::Response, rect: Rect, camera: &mut Camera) {
    if response.dragged() {
        let moved = response.drag_delta();
        camera.pan(f64::from(moved.x), f64::from(moved.y));
    }
    if !response.hovered() {
        return;
    }
    let (zoom, scroll, pointer) = ui.input(|input| {
        (
            input.zoom_delta(),
            input.smooth_scroll_delta,
            input.pointer.hover_pos(),
        )
    });
    if zoom != 1.0 {
        let at = pointer.unwrap_or(rect.center()) - rect.min;
        camera.zoom_at(f64::from(zoom), f64::from(at.x), f64::from(at.y));
    } else if scroll != egui::Vec2::ZERO {
        camera.pan(f64::from(scroll.x), f64::from(scroll.y));
    }
}

fn on_screen(camera: &Camera, canvas: Rect, [x, y, width, height]: [f64; 4]) -> Rect {
    let (left, top) = camera.canvas(x, y);
    Rect::from_min_size(
        canvas.min + egui::vec2(left as f32, top as f32),
        egui::vec2((width * camera.zoom) as f32, (height * camera.zoom) as f32),
    )
}

fn overlay(ui: &egui::Ui, canvas: Rect, tab: &Tab) {
    let painter = ui.painter_at(canvas);
    let weak = ui.visuals().weak_text_color();
    let frames = tab.page().map_or(&[][..], |page| &page.frames);
    for (frame, at) in frames.iter().zip(&tab.board().frames) {
        let rect = on_screen(&tab.camera, canvas, [at.x, at.y, at.width, at.height]);
        if !rect.expand(LABEL_HEIGHT).intersects(canvas) {
            continue;
        }
        if tab.model.frame(&frame.id).is_none() {
            placeholder(&painter, rect, tab.frame_error(&frame.id), weak);
        }
        if rect.width() >= LABEL_MIN_WIDTH {
            let at = rect.min - egui::vec2(0.0, LABEL_HEIGHT);
            text(&painter, at, &frame.name, rect.width(), weak);
        }
    }
    if let Some(selected) = tab.selected_box() {
        let rect = on_screen(&tab.camera, canvas, selected);
        let stroke = Stroke::new(1.5, theme::ACCENT);
        painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
    }
}

/// A frame that is not computed yet, or cannot be.
fn placeholder(painter: &Painter, rect: Rect, error: Option<&str>, weak: Color32) {
    painter.rect_filled(rect, 0.0, Color32::from_white_alpha(140));
    if let Some(error) = error.filter(|_| rect.width() >= LABEL_MIN_WIDTH) {
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, theme::DANGER),
            StrokeKind::Inside,
        );
        let at = rect.min + egui::vec2(6.0, 6.0);
        text(painter, at, error, rect.width() - 12.0, weak);
    }
}

/// One line cut to `width`.
fn text(painter: &Painter, at: egui::Pos2, text: &str, width: f32, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(12.0), color);
    job.wrap = TextWrapping::truncate_at_width(width);
    let galley = painter.layout_job(job);
    painter.galley(at, galley, color);
}

/// What stands in the way of a board: nothing loaded yet, or an error for the whole tab.
fn message(
    ui: &mut egui::Ui,
    canvas: Rect,
    tab: &mut Tab,
    index: usize,
    actions: &mut Vec<Action>,
) {
    use crate::backend::Live;
    let lost = match &tab.live {
        Live::Lost(error) | Live::Failed(error) => Some(error.message.clone()),
        _ => None,
    };
    let error = tab
        .error
        .clone()
        .or(lost.filter(|_| tab.document().is_none()));
    let empty = tab
        .document()
        .is_some_and(|document| document.pages.is_empty());
    if error.is_none() && tab.document().is_some() && !empty {
        return;
    }
    let area = Rect::from_center_size(canvas.center(), egui::vec2(360.0, 90.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    match error {
        Some(error) => {
            child.colored_label(theme::DANGER, error);
            if child.button("Try again").clicked() {
                actions.push(Action::Reload(index));
            }
        }
        None if empty => {
            child.label("This project is empty. It fills as an agent works on it.");
        }
        None => {
            child.spinner();
            child.label("Loading the project…");
        }
    }
}
