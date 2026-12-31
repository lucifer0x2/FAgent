//! The board: the Vello texture over the dot grid, pan and zoom, selection, and what egui draws
//! over it (frame names, the selection outline, and the states in `states`).
use super::{backdrop, controls, icons::Icon, layout::Cards, theme, widgets, Action, Shell};
use crate::{
    board::{Area, Camera, FrameSpec},
    render::board_picture,
    scroll,
    tab::{Shape, Tab},
};
use egui::{pos2, vec2, Align, CursorIcon, Pos2, Rect, Response, Role, Sense, Ui};
use fagent_engine_wasm::Placement;
use fagent_paint_vello::{
    vello_common::kurbo::{self, PathEl, Size},
    Corners,
};
use menu::{Asked, Clicks};
use std::time::Duration;

mod between;
#[cfg(test)]
mod dev_mode_tests;
mod measure;
mod menu;
mod overlay;
#[cfg(test)]
mod pointer_tests;
mod room;
mod segment;
mod spacing;
mod states;
#[cfg(test)]
mod tests;

const LABEL_HEIGHT: f32 = 19.0;
/// Between a frame's name and the frame; less when the row above is near.
const LABEL_GAP: (f32, f32) = (7.0, 13.0);
/// From the frame's left edge to its name.
const LABEL_TEXT: f32 = 25.0;
/// The shortest name worth showing.
const LABEL_MIN_TEXT: f32 = 24.0;

/// The most lines a rounded corner is drawn with; one of a million points needs about 2,000.
const MAX_STEPS: f32 = 4096.0;

/// The outlines of the selected node and of the one under the pointer, as wide as the web viewer's.
const OUTLINE: f32 = 1.5;

/// `part` of the board as the camera sees it.
fn area(board: Rect, part: Rect) -> Area {
    let at = part.min - board.min;
    Area {
        x: at.x.into(),
        y: at.y.into(),
        width: part.width().into(),
        height: part.height().into(),
    }
}

/// The part of the board no card covers, where Fit and focus put things.
fn free(cards: &Cards) -> Rect {
    cards.free.with_max_y(cards.controls.top())
}

pub(super) fn free_area(board: Rect, cards: &Cards) -> Area {
    area(board, free(cards))
}

pub(super) fn show(
    ui: &mut Ui,
    rect: Rect,
    cards: &Cards,
    index: usize,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let tab = &mut shell.tabs[index];
    tab.set_pixels_per_point(ui.pixels_per_point().into());
    let now = ui.input(|input| input.time);
    let aim = free_area(rect, cards);
    let id = ui.scope_id().with(("board", &tab.project));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    scroll::mark(ui, rect, id);
    response.widget_info(|| egui::WidgetInfo::labeled(Role::Canvas, true, "Design board"));
    controls::keys(ui, id, tab, shell.state, aim, now);
    let hand = controls::is_hand(ui, shell.state.tool);
    navigate(ui, &response, rect, tab, hand);
    // A click beside an open menu only closes it.
    let picks = !hand && !egui::Popup::is_any_open(ui);
    let clicks = Clicks::of(ui);
    let asked = match picks {
        true => pick(&response, rect, tab, clicks),
        false => None,
    };
    tab.steer(now, aim);
    let hovered = match picks && asked.is_none() {
        true => hovered(ui, &response, rect, tab, now),
        false => None,
    };

    backdrop::dots(ui, rect);
    ui.painter().add(board_picture(rect));
    let asked = asked.or(frames(ui, rect, tab, hand, clicks));
    let says = shell.state.dev_mode;
    overlay::show(ui, rect, cards, tab, hovered.as_deref(), says);
    states::notice(ui, free(cards), tab, index, actions);
    menu::show(ui, &response, asked, index, shell, actions);
}

fn navigate(ui: &Ui, response: &Response, canvas: Rect, tab: &mut Tab, hand: bool) {
    if response.dragged() {
        let moved = response.drag_delta();
        if moved != egui::Vec2::ZERO {
            tab.pan(moved.x.into(), moved.y.into());
        }
        ui.set_cursor_icon(CursorIcon::Grabbing);
    } else if hand && response.hovered() {
        ui.set_cursor_icon(CursorIcon::Grab);
    }
    if !response.hovered() {
        return;
    }
    let (zoom, scroll, pointer) = ui.input(|input| {
        (
            input.zoom_delta(),
            input.smooth_scroll_delta(),
            input.pointer.hover_pos(),
        )
    });
    // One frame has both when Cmd was pressed in it: the pan came first.
    if scroll != egui::Vec2::ZERO {
        tab.pan(scroll.x.into(), scroll.y.into());
    }
    if zoom != 1.0 {
        let at = pointer.unwrap_or(canvas.center()) - canvas.min;
        tab.zoom_at(zoom.into(), at.x.into(), at.y.into());
    }
}

/// The place of the pointer on the board, from the canvas' top left corner.
fn on_canvas(canvas: Rect, at: Pos2) -> (f64, f64) {
    ((at.x - canvas.min.x).into(), (at.y - canvas.min.y).into())
}

/// A click selects what is under it; a double click also fits its frame. Answers one that asks for the
/// menu.
fn pick(response: &Response, canvas: Rect, tab: &mut Tab, clicks: Clicks) -> Option<Asked> {
    let is_asked = clicks.ask(response);
    let is_clicked = is_asked || response.clicked();
    let at = response.interact_pointer_pos().filter(|_| is_clicked)?;
    let (x, y) = on_canvas(canvas, at);
    tab.select_at(x, y);
    if is_asked {
        let layers = tab.layers_at(x, y, menu::MOST);
        return Some(Asked { at, layers });
    }
    if response.double_clicked() {
        if let Some(frame) = tab.frame_at(x, y).map(str::to_owned) {
            tab.focus(frame);
        }
    }
    None
}

/// How long the board has to stand still, in seconds, before it says what is under the pointer:
/// fingers on a trackpad rest between two steps.
const REST: f64 = 0.1;

/// The node under the pointer, unless the board moves or something is over it there.
fn hovered(ui: &Ui, response: &Response, canvas: Rect, tab: &mut Tab, now: f64) -> Option<String> {
    let at = ui.input(|input| input.pointer.hover_pos());
    let at = at.filter(|_| response.hovered() && !response.dragged())?;
    if tab.is_moving() {
        return None;
    }
    let left = REST - tab.rested(now);
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left));
        return None;
    }
    let (x, y) = on_canvas(canvas, at);
    tab.hit_at(x, y)
}

/// Scene px on the window.
fn on_screen(camera: &Camera, canvas: Rect, [x, y, width, height]: [f64; 4]) -> Rect {
    let (left, top) = camera.canvas(x, y);
    Rect::from_min_size(
        canvas.min + vec2(left as f32, top as f32),
        vec2((width * camera.zoom) as f32, (height * camera.zoom) as f32),
    )
}

/// Every frame's name, and a placeholder where its picture is missing. A click on a name does what one
/// on the frame does, but only the frame is there: see [`pick`].
fn frames(ui: &mut Ui, canvas: Rect, tab: &mut Tab, hand: bool, clicks: Clicks) -> Option<Asked> {
    let mut picked = None;
    let list = tab.page().map_or(&[][..], |page| &page.frames);
    for (frame, at) in list.iter().zip(&tab.board().frames) {
        let rect = on_screen(&tab.camera, canvas, [at.x, at.y, at.width, at.height]);
        let name = name_rect(ui, canvas, tab, frame, at);
        if name.is_none() && !rect.intersects(canvas) {
            continue;
        }
        let error = tab.frame_error(&frame.id);
        if tab.model.frame(&frame.id).is_none() {
            let points = outline(rect, &tab.empty_shape(at), tab.camera.zoom);
            states::placeholder(&ui.painter_at(canvas), rect, points, error);
        }
        let Some(rect) = name else {
            continue;
        };
        let selected = tab.selection() == Some(&frame.id);
        let label = Label {
            rect,
            name: &frame.name,
            selected,
            error,
        };
        if let Some(response) = label.show(ui, &frame.id, hand) {
            let is_asked = clicks.ask(&response);
            if is_asked || response.clicked() {
                let at = response.interact_pointer_pos().filter(|_| is_asked);
                picked = Some((frame.id.clone(), at, response.double_clicked()));
            }
        }
    }
    // Beside an open menu it only closes that, like any click on the board.
    let (frame, asked, fit) = picked.filter(|_| !egui::Popup::is_any_open(ui))?;
    tab.select(Some(frame.clone()));
    if let Some(at) = asked {
        let layers = vec![frame];
        return Some(Asked { at, layers });
    }
    if fit {
        tab.focus(frame);
    }
    None
}

/// Where the name of a frame is on the window, its icon included, cut at the frame's right edge.
/// `None` when it is not written: the frame is too narrow or too near to the one above it, or
/// neither is on the canvas.
fn name_rect(ui: &Ui, canvas: Rect, tab: &Tab, frame: &FrameSpec, at: &Placement) -> Option<Rect> {
    let gap = label_gap((tab.board().headroom() * tab.camera.zoom) as f32)?;
    let rect = on_screen(&tab.camera, canvas, [at.x, at.y, at.width, at.height]);
    let corner = pos2(rect.left(), rect.top() - gap - LABEL_HEIGHT);
    let row = Rect::from_min_size(corner, vec2(rect.width(), LABEL_HEIGHT));
    if row.width() < LABEL_TEXT + LABEL_MIN_TEXT || !row.union(rect).intersects(canvas) {
        return None;
    }
    let style = widgets::bold(theme::TEXT, theme::MUTED);
    // With a point to spare: a text that has the least bit less than its width is cut.
    let text = widgets::width(ui.painter(), &frame.name, &style).ceil() + 1.0;
    Some(row.with_max_x(row.right().min(row.left() + LABEL_TEXT + text)))
}

/// The gap under a name with `room` points between a frame and the one above it; `None` when
/// a name would run into that one.
fn label_gap(room: f32) -> Option<f32> {
    let gap = room - LABEL_HEIGHT - 4.0;
    (gap >= LABEL_GAP.0).then(|| gap.min(LABEL_GAP.1))
}

struct Label<'a> {
    /// From [`name_rect`].
    rect: Rect,
    name: &'a str,
    selected: bool,
    /// Why the newest version of the frame is not shown.
    error: Option<&'a str>,
}

impl Label<'_> {
    /// `None` while the hand tool is in use: the name is then part of the board.
    fn show(self, ui: &Ui, id: &str, hand: bool) -> Option<Response> {
        let rect = self.rect;
        let style = |color| widgets::bold(theme::TEXT, color);
        let text = rect.with_min_x(rect.left() + LABEL_TEXT);
        let response =
            (!hand).then(|| widgets::hit(ui, rect, ("frame-label", id), Role::Button, self.name));
        let color = if self.selected {
            theme::ACCENT
        } else if self.error.is_some() {
            theme::DANGER
        } else if response.as_ref().is_some_and(Response::hovered) {
            theme::INK
        } else {
            theme::MUTED
        };
        let painter = ui.painter();
        let center = pos2(rect.left() + 10.5, rect.center().y);
        widgets::icon(painter, center, Icon::Tag, 15.0, color);
        widgets::label(painter, text, Align::Min, self.name, &style(color));
        match self.error {
            Some(error) => response.map(|response| response.on_hover_text(error)),
            None => response,
        }
    }
}

fn scaled(shape: &Shape, zoom: f64) -> [f32; 4] {
    shape.radii.map(|radius| (radius * zoom) as f32)
}

/// The points of the outline of `shape`, which is at `rect` on the window, clockwise.
fn outline(rect: Rect, shape: &Shape, zoom: f64) -> Vec<Pos2> {
    let radii = scaled(shape, zoom);
    if shape.smoothing > 0.0 && rect.is_finite() {
        let size = Size::new(rect.width().into(), rect.height().into());
        let corners = Corners::new(size, radii.map(f64::from), shape.smoothing);
        if corners.is_smooth() {
            return smoothed(rect, &corners);
        }
    }
    rounded(rect, radii)
}

fn smoothed(rect: Rect, corners: &Corners) -> Vec<Pos2> {
    let (min, max) = (rect.min, rect.max);
    let whole = kurbo::Rect::new(min.x.into(), min.y.into(), max.x.into(), max.y.into());
    let mut points: Vec<Pos2> = Vec::new();
    // As close as a round corner, but for sizes at which that takes too many lines.
    let close = (1e-6 * corners.largest()).max(0.05);
    kurbo::flatten(corners.path(whole), close, |element| {
        if let PathEl::MoveTo(at) | PathEl::LineTo(at) = element {
            points.push(pos2(at.x as f32, at.y as f32));
        }
    });
    apart(points)
}

/// The points of a rounded rectangle, clockwise. egui's own takes whole radii up to 255 only.
fn rounded(rect: Rect, radii: [f32; 4]) -> Vec<Pos2> {
    use std::f32::consts::FRAC_PI_2;
    let corners = [
        (rect.left_top(), vec2(1.0, 1.0)),
        (rect.right_top(), vec2(-1.0, 1.0)),
        (rect.right_bottom(), vec2(-1.0, -1.0)),
        (rect.left_bottom(), vec2(1.0, -1.0)),
    ];
    // Two corners share a side at most: the box is rounded to pixels, its radii are not.
    let [a, b, c, d] = radii;
    let fit = |side: f32, radii: f32| if radii > side { side / radii } else { 1.0 };
    let share = fit(rect.width(), a + b)
        .min(fit(rect.width(), c + d))
        .min(fit(rect.height(), b + c))
        .min(fit(rect.height(), d + a));
    let radii = radii.map(|radius| radius * share);
    let mut points: Vec<Pos2> = Vec::new();
    for (index, ((corner, inward), radius)) in corners.into_iter().zip(radii).enumerate() {
        if radius < 0.25 {
            points.push(corner);
            continue;
        }
        let center = corner + inward * radius;
        // At most a twentieth of a point off the true arc. A very large radius, for which that is
        // no turn at all in an `f32`, still gets a number of steps.
        let turn = 2.0 * (1.0 - 0.05 / radius).acos();
        let steps = (FRAC_PI_2 / turn).ceil().min(MAX_STEPS) as usize;
        let steps = steps.max(1);
        let start = std::f32::consts::PI + FRAC_PI_2 * index as f32;
        points.extend((0..=steps).map(|step| {
            let angle = start + FRAC_PI_2 * step as f32 / steps as f32;
            center + radius * egui::Vec2::angled(angle)
        }));
    }
    apart(points)
}

/// Without points in one place: where two arcs meet, the line would turn on a point of no length
/// and shoot out.
fn apart(mut points: Vec<Pos2>) -> Vec<Pos2> {
    points.dedup_by(|next, last| next.distance(*last) < 0.05);
    if points.len() > 1 && points[0].distance(points[points.len() - 1]) < 0.05 {
        points.pop();
    }
    points
}
