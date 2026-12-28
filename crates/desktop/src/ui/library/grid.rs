//! The cards of all projects: three beside each other in the design's window, fewer in a
//! narrower one. Only the rows in view are laid out.
use super::{
    art,
    generated::{self, RADIUS},
    list,
};
use crate::{
    covers::{self, Shown},
    source::ProjectRef,
    ui::{theme, widgets},
};
use egui::{
    pos2, vec2, Align, Color32, Rect, Response, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind,
    Ui, WidgetInfo,
};

const CARD: egui::Vec2 = vec2(360.0, 282.0);
const GAP: egui::Vec2 = vec2(24.0, 26.0);
const MOST_COLUMNS: usize = 3;
/// Kept free at both sides of the cards.
const SIDE: f32 = 24.0;
/// Below the last row.
const BOTTOM: f32 = 48.0;
/// Between the title row and the edge the cards scroll under.
const EDGE: f32 = 10.0;

/// The columns that fit a page, and where they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    pub count: usize,
    pub left: f32,
    pub width: f32,
}

impl Columns {
    pub fn new(page: Rect) -> Self {
        let room = page.width() - 2.0 * SIDE + GAP.x;
        let count = (room / (CARD.x + GAP.x)).floor() as usize;
        let count = count.clamp(1, MOST_COLUMNS);
        let width = count as f32 * (CARD.x + GAP.x) - GAP.x;
        Self {
            count,
            left: (page.center().x - width / 2.0).round(),
            width,
        }
    }

    fn card(&self, index: usize, top: f32) -> Rect {
        let (row, column) = (index / self.count, index % self.count);
        let from = pos2(
            self.left + column as f32 * (CARD.x + GAP.x),
            top + row as f32 * (CARD.y + GAP.y),
        );
        Rect::from_min_size(from, CARD)
    }
}

/// One project as its card shows it.
pub struct Card {
    pub shown: Shown,
    /// The project has a tab.
    pub open: bool,
    pub detail: String,
}

/// Shows `projects` in `area`, whose top is 26 pt under the title row. `card` is asked for
/// each one in view; the project clicked is returned.
pub fn show<'a>(
    ui: &mut Ui,
    area: Rect,
    columns: Columns,
    projects: &[&'a ProjectRef],
    mut card: impl FnMut(&Ui, usize, &ProjectRef) -> Card,
) -> Option<&'a ProjectRef> {
    let view = Rect::from_min_max(area.min - vec2(0.0, GAP.y - EDGE), area.max);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(view).id_salt("projects"));
    let rows = projects.len().div_ceil(columns.count);
    let height = GAP.y - EDGE + rows as f32 * (CARD.y + GAP.y) - GAP.y + BOTTOM;
    let mut clicked = None;
    let scrolled = ScrollArea::vertical()
        .id_salt("projects")
        .auto_shrink([false, false])
        .show_viewport(&mut ui, |ui, viewport| {
            ui.set_height(height);
            let top = ui.min_rect().top() + GAP.y - EDGE;
            let step = CARD.y + GAP.y;
            let row = |y: f32| ((y - (GAP.y - EDGE)) / step).floor().max(0.0) as usize;
            let (first, last) = (row(viewport.top()), row(viewport.bottom()));
            // One more row on both sides, so the keyboard can move on to it.
            for row in first.saturating_sub(1)..=last + 1 {
                for index in row * columns.count..(row + 1) * columns.count {
                    let Some(&project) = projects.get(index) else {
                        break;
                    };
                    let rect = columns.card(index, top);
                    let response = if (first..=last).contains(&row) {
                        let card = card(ui, index, project);
                        self::card(ui, rect, project, &card)
                    } else {
                        control(ui, rect, project, "")
                    };
                    if response.gained_focus() {
                        ui.scroll_to_rect(rect.expand(16.0), None);
                    }
                    if response.clicked() {
                        clicked = Some(project);
                    }
                }
            }
        });
    // Cards fade out below the title row instead of ending at a line.
    let fade = (scrolled.state.clamped_offset().y / 24.0).clamp(0.0, 1.0);
    if fade > 0.0 {
        let strip = Rect::from_min_size(view.min, vec2(view.width(), 14.0));
        let colors = [theme::BOARD.gamma_multiply(fade), Color32::TRANSPARENT];
        let outline = art::rounded(strip, [0.0; 4]);
        art::gradient(ui.painter(), outline, strip, 180.0, colors);
    }
    clicked
}

/// Where the cards will be, while the list is read.
pub fn placeholder(ui: &Ui, area: Rect, columns: Columns) {
    let painter = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(area.expand(24.0)));
    for index in 0..columns.count {
        let rect = columns.card(index, area.top());
        widgets::card(&painter, rect);
        let place = |place| art::at(rect.min, place);
        painter.rect_filled(cover(rect), RADIUS, theme::QUIET);
        painter.rect_filled(place([20.0, 220.0, 132.0, 14.0]), 7.0, theme::QUIET);
        painter.rect_filled(place([20.0, 248.0, 196.0, 11.0]), 5.5, theme::QUIET);
    }
}

fn cover(card: Rect) -> Rect {
    let [width, height] = covers::SIZE;
    art::at(card.min, [10.0, 10.0, width, height])
}

/// The clickable area of a card, over all of it.
fn control(ui: &Ui, rect: Rect, project: &ProjectRef, detail: &str) -> Response {
    let id = ui.scope_id().with(("project", &project.project_id));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let name = format!("{}, {detail}", project.name);
        let name = name.trim_end_matches(", ");
        WidgetInfo::labeled(Role::Button, true, name)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn card(ui: &Ui, rect: Rect, project: &ProjectRef, card: &Card) -> Response {
    let response = control(ui, rect, project, &card.detail);
    let context = ui.ctx();
    let over = response.hovered() || response.has_focus();
    let lift = context.animate_bool_with_time(response.id.with("lift"), over, 0.12);
    let rect = rect.translate(vec2(0.0, -2.0 * lift));
    let painter = ui.painter();
    if lift > 0.0 {
        let mut shadow = theme::card_shadows()[0];
        shadow.offset = [0, 14];
        shadow.color = shadow.color.gamma_multiply(lift);
        painter.add(shadow.as_shape(rect, theme::CARD_RADIUS));
    }
    widgets::card(painter, rect);
    if response.has_focus() {
        let ring = Stroke::new(2.0, theme::ACCENT.gamma_multiply(0.6));
        let radius = theme::CARD_RADIUS + 2;
        painter.rect_stroke(rect.expand(2.0), radius, ring, StrokeKind::Outside);
    }
    let cover = cover(rect);
    match card.shown.picture {
        Some(picture) => {
            generated::ground(painter, cover, &project.project_id);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.add(Shape::image(picture, cover, whole, Color32::WHITE));
        }
        None => generated::poster(painter, cover, &project.project_id, &project.name),
    }
    let place = |place| art::at(rect.min, place);
    let right = if card.open { 216.0 + 36.0 } else { 320.0 };
    widgets::label(
        painter,
        place([20.0, 215.0, right, 23.0]),
        Align::Min,
        &project.name,
        &widgets::bold(18.0, theme::INK).spacing(-0.3),
    );
    if card.open {
        chip(painter, place([280.0, 216.0, 60.0, 23.0]));
    }
    widgets::label(
        painter,
        place([20.0, 244.0, 320.0, 19.0]),
        Align::Min,
        &card.detail,
        &widgets::regular(theme::TEXT, theme::MUTED),
    );
    response
}

/// "Open": the project has a tab.
fn chip(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 7.0, theme::ACCENT_SOFT);
    painter.circle_filled(rect.min + vec2(12.5, 11.5), 2.5, theme::ACCENT);
    widgets::label(
        painter,
        art::at(rect.min, [20.0, 2.0, 38.0, 18.0]),
        Align::Min,
        "Open",
        &widgets::bold(12.0, theme::ACCENT),
    );
}

/// The line under a project's name.
pub fn detail(pages: Option<usize>, project: &ProjectRef, at: Option<u64>, now: u64) -> String {
    list::detail(pages, project.revision, at.map(|at| list::ago(now, at)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 58.0), vec2(width, 806.0))
    }

    #[test]
    fn the_design_window_has_three_columns_and_a_wider_one_no_more() {
        let columns = Columns::new(page(1440.0));
        let expected = Columns {
            count: 3,
            left: 156.0,
            width: 1128.0,
        };
        assert_eq!(columns, expected);
        assert_eq!(Columns::new(page(3000.0)).width, 1128.0);
        let card = columns.card(4, 100.0);
        assert_eq!(card.min, pos2(156.0 + 384.0, 100.0 + 308.0));
    }

    #[test]
    fn a_narrower_window_has_fewer_columns() {
        for (width, count) in [(1176.0, 3), (1175.0, 2), (980.0, 2), (400.0, 1), (100.0, 1)] {
            assert_eq!(Columns::new(page(width)).count, count, "{width}");
        }
    }
}
