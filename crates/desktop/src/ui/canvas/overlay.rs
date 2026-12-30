//! What is drawn over the board about the selected node and the one under the pointer: their
//! outlines, and in Dev Mode the size of the selected one, and distances. With the pointer elsewhere those from the
//! top and left edges of its root frame, with it on another node of that frame those between the
//! two, and with it on a selected row or column its padding and gaps too. The numbers are those
//! of the computed layout. A turned node has the size it was given, and distances are those of the
//! box around it: of what is seen. Nothing here takes the pointer, and the board's picture does not
//! change.
use super::{
    between, free,
    measure::{self, Line},
    name_rect, on_screen,
    room::Room,
    segment::Segment,
    spacing, OUTLINE,
};
use crate::{
    session::DevMode,
    tab::{Stack, Tab},
    ui::{
        layout::Cards,
        theme,
        widgets::{self, Type},
    },
};
use egui::{
    emath::GuiRounding, vec2, Align, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui,
    Vec2,
};

/// How much the tint of a padding covers, and that of a gap, which may be right beside it.
const PADDING_TINT: f32 = 0.16;
const GAP_TINT: f32 = 0.3;

/// A text on a surface of its own.
#[derive(Clone)]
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

    /// A distance from the frame, on its line.
    fn distance() -> Self {
        Self {
            style: widgets::bold(theme::SMALL, theme::ACCENT),
            fill: theme::CARD,
            height: 16.0,
            padding: 4.0,
        }
    }

    /// A distance between two nodes, a padding or a gap.
    fn measure() -> Self {
        Self {
            style: widgets::bold(theme::SMALL, Color32::WHITE),
            fill: theme::MEASURE,
            ..Self::distance()
        }
    }

    fn size(&self, ui: &Ui, text: &str) -> Vec2 {
        let width = widgets::width(ui.painter(), text, &self.style).ceil();
        vec2(width + 2.0 * self.padding, self.height)
    }

    fn show(&self, painter: &Painter, rect: Rect, text: &str) {
        painter.rect_filled(rect, 4.0, self.fill);
        widgets::label(painter, rect, Align::Center, text, &self.style);
    }
}

/// The board's part of the window, and the way there from the scene.
struct Sheet<'a> {
    ui: &'a Ui,
    canvas: Rect,
    tab: &'a Tab,
    painter: Painter,
}

impl Sheet<'_> {
    /// On whole pixels, as the outlines are.
    fn place(&self, rect: [f64; 4]) -> Rect {
        let rect = on_screen(&self.tab.camera, self.canvas, rect);
        rect.round_to_pixels(self.ui.pixels_per_point())
    }

    fn point(&self, x: f64, y: f64) -> Pos2 {
        self.place([x, y, 0.0, 0.0]).min
    }

    /// Of a node of the page: on the edge of its box as in the web viewer, with no gap, and square
    /// whatever the node's corners are (owner's decision, 2026-12-24). That of a turned node is
    /// turned.
    fn outline(&self, node: &str, color: Color32) {
        let is_frame = self.tab.board().frames.iter().any(|at| at.id == node);
        let shape = match is_frame {
            true => self.tab.frame_shape(node),
            false => self.tab.shape(node),
        };
        let Some(shape) = shape else {
            return;
        };
        let stroke = Stroke::new(OUTLINE, color);
        if let Some(corners) = shape.quad {
            let at = |[x, y]: [f64; 2]| on_screen(&self.tab.camera, self.canvas, [x, y, 0., 0.]);
            let corners = corners.map(|corner| at(corner).min);
            self.painter.add(Shape::closed_line(corners.into(), stroke));
            return;
        }
        let rect = self.place(shape.rect);
        self.painter
            .rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
    }

    fn dashes(&self, line: &Segment, color: Color32) {
        for dash in line.dashes(self.canvas, self.ui.pixels_per_point()) {
            self.painter.rect_filled(dash, 0.0, color);
        }
    }
}

/// The labels that have their place, painted over everything else.
type Labels = Vec<(Tag, Rect, String)>;

/// `hovered` is the node under the pointer. Without Dev Mode there are the outlines alone, and nothing
/// else is looked up.
pub(super) fn show(
    ui: &Ui,
    canvas: Rect,
    cards: &Cards,
    tab: &mut Tab,
    hovered: Option<&str>,
    DevMode(is_on): DevMode,
) {
    let is_selected = hovered.is_some() && hovered == tab.selection();
    let stack = (is_on && is_selected).then(|| tab.selected_stack());
    let stack = stack.flatten();
    let hovered = hovered.filter(|_| !is_selected);
    let sheet = Sheet {
        ui,
        canvas,
        tab,
        painter: ui.painter_at(canvas),
    };
    let bands = stack.map(|stack| bands(&sheet, &stack)).unwrap_or_default();
    for band in &bands {
        band.tint(&sheet.painter);
    }
    if let Some(node) = hovered {
        sheet.outline(node, theme::HOVER);
    }
    if let Some(node) = sheet.tab.selection() {
        sheet.outline(node, theme::ACCENT);
    }
    if is_on {
        measures(&sheet, cards, hovered, &bands);
    }
}

fn measures(sheet: &Sheet<'_>, cards: &Cards, hovered: Option<&str>, bands: &[Tinted]) {
    let Sheet { ui, tab, .. } = *sheet;
    // Nothing to measure while its frame is not computed, or draws nothing for it.
    let Some(bounds) = tab.selected_bounds() else {
        return;
    };
    let Some(node) = tab.shape(&bounds.id) else {
        return;
    };
    let mut room = Room {
        areas: areas(cards).into(),
        names: names(ui, sheet.canvas, tab),
        labels: Vec::new(),
        lines: Vec::new(),
        pixels_per_point: ui.pixels_per_point(),
    };
    let mut labels = Labels::new();
    // Where frames are on the board is the viewer's choice: a distance between two means nothing.
    let other = hovered.filter(|other| {
        let other = tab.bounds(other);
        other.is_some_and(|other| other.frame_id == bounds.frame_id)
    });
    match other.and_then(|other| tab.shape(other)) {
        Some(other) => to_node(sheet, node.rect, other.rect, &mut room, &mut labels),
        None => {
            let Some(frame) = tab.shape(&bounds.frame_id) else {
                return;
            };
            let from_frame = match node.quad {
                Some(_) => [0, 1].map(|k| (node.rect[k] - frame.rect[k]) as f32),
                None => [bounds.x, bounds.y],
            };
            let boxes = [node.rect, frame.rect];
            to_frame(sheet, boxes, from_frame, &mut room, &mut labels);
        }
    }
    let text = measure::size(bounds.width.into(), bounds.height.into());
    let badge = Tag::badge();
    let place = measure::badge(sheet.place(node.rect), badge.size(ui, &text), &room);
    if let Some(rect) = place {
        room.labels.push(rect);
        badge.show(&sheet.painter, rect, &text);
    }
    let tag = Tag::measure();
    for band in bands {
        let size = tag.size(ui, &band.text);
        if let Some(rect) = room.on(band.area, size, band.is_gap) {
            room.labels.push(rect);
            labels.push((tag.clone(), rect, band.text.clone()));
        }
    }
    for (tag, rect, text) in labels {
        tag.show(&sheet.painter, rect, &text);
    }
}

/// Dashed lines from a node to the top and left edges of its root frame.
fn to_frame(
    sheet: &Sheet<'_>,
    [node, frame]: [[f64; 4]; 2],
    [x, y]: [f32; 2],
    room: &mut Room,
    labels: &mut Labels,
) {
    let (node, frame) = (sheet.place(node), sheet.place(frame));
    let tag = Tag::distance();
    // For a root frame both distances are 0.
    for (line, from_frame) in [(Line::up(node, frame), y), (Line::left(node, frame), x)] {
        let Some(text) = measure::distance(from_frame.into()) else {
            continue;
        };
        sheet.dashes(line.segment(), theme::ACCENT);
        if let Some(label) = line.label(tag.size(sheet.ui, &text), room) {
            room.labels.push(label);
            labels.push((tag.clone(), label, text));
        }
    }
}

/// Lines between the edges of the selected node and those of another one.
fn to_node(
    sheet: &Sheet<'_>,
    node: [f64; 4],
    other: [f64; 4],
    room: &mut Room,
    labels: &mut Labels,
) {
    let spans = between::spans(node, other).into_iter();
    let spans = spans.filter_map(|span| {
        let (line, edge) = span.lines(|x, y| sheet.point(x, y));
        Some((line, edge, measure::distance(span.length())?))
    });
    let spans: Vec<_> = spans.collect();
    for (line, edge, _) in &spans {
        if let Some(edge) = edge {
            sheet.dashes(edge, theme::MEASURE);
        }
        for line in edge.iter().chain([line]) {
            room.lines.push(line.rect(room.pixels_per_point));
        }
        let line = line.rect(room.pixels_per_point);
        sheet.painter.rect_filled(line, 0.0, theme::MEASURE);
    }
    let tag = Tag::measure();
    for (line, _, text) in spans {
        if let Some(label) = between::label(&line, tag.size(sheet.ui, &text), room) {
            room.labels.push(label);
            labels.push((tag.clone(), label, text));
        }
    }
}

/// A padding or a gap as it is seen on the board.
struct Tinted {
    corners: [Pos2; 4],
    is_turned: bool,
    is_gap: bool,
    /// The box around it.
    area: Rect,
    text: String,
}

impl Tinted {
    fn tint(&self, painter: &Painter) {
        let share = if self.is_gap { GAP_TINT } else { PADDING_TINT };
        let tint = theme::MEASURE.gamma_multiply(share);
        match self.is_turned {
            true => painter.add(Shape::convex_polygon(
                self.corners.into(),
                tint,
                Stroke::NONE,
            )),
            false => painter.rect_filled(self.area, 0.0, tint),
        };
    }
}

/// Those in view. A turned stack has them turned: they are parts of its box.
fn bands(sheet: &Sheet<'_>, stack: &Stack) -> Vec<Tinted> {
    let bands = spacing::bands(&stack.rule, stack.bounds, &stack.children).into_iter();
    let bands = bands.filter_map(|band| {
        let text = measure::distance(band.size)?;
        let corners = stack.corners(band.rect).map(|[x, y]| {
            let at = on_screen(&sheet.tab.camera, sheet.canvas, [x, y, 0.0, 0.0]);
            match stack.is_turned() {
                true => at.min,
                false => at.round_to_pixels(sheet.ui.pixels_per_point()).min,
            }
        });
        let area = Rect::from_points(&corners);
        // Less than a pixel of it is none.
        let is_seen = area.is_positive() && area.intersects(sheet.canvas);
        is_seen.then_some(Tinted {
            corners,
            is_turned: stack.is_turned(),
            is_gap: band.is_gap,
            area,
            text,
        })
    });
    bands.collect()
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
}

/// The frame names on show, which `frames` paints.
fn names(ui: &Ui, canvas: Rect, tab: &Tab) -> Vec<Rect> {
    let frames = tab.page().map_or(&[][..], |page| &page.frames);
    let frames = frames.iter().zip(&tab.board().frames);
    let names = frames.filter_map(|(frame, at)| name_rect(ui, canvas, tab, frame, at));
    names.collect()
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
pub(super) mod tests;
