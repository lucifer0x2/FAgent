//! What the cards of the settings page share: a card that grows row by row, its header, labeled
//! fields, and test results.
use super::form::Tested;
use crate::ui::{
    icons::Icon,
    theme,
    widgets::{self, bold, regular, Button, Field, Look, Type},
};
use egui::{
    pos2, text::LayoutJob, vec2, Align, Color32, Galley, Pos2, Rect, Response, Role, Sense, Shape,
    Ui, WidgetInfo,
};
use std::sync::Arc;

/// Left and right padding of a card.
pub const PAD: f32 = 24.0;
/// Left padding of what belongs to a header or row with an icon.
pub const INDENT: f32 = 56.0;
/// Between controls of one row.
pub const GAP: f32 = 12.0;
/// A field with its label.
pub const FIELD: f32 = 65.0;
/// Fields and buttons.
pub const CONTROL: f32 = 38.0;
/// "Test port", "Browse…" and the wider button beside each.
pub const SMALL_BUTTON: f32 = 109.0;
pub const WIDE_BUTTON: f32 = 158.0;
const LINE: f32 = 20.0;

/// A card filled from its top. Its surface is painted when its height is known.
pub struct Card {
    surface: egui::layers::ShapeIdx,
    rect: Rect,
}

impl Card {
    pub fn new(ui: &Ui, at: Pos2, width: f32) -> Self {
        Self {
            surface: ui.painter().add(Shape::Noop),
            rect: Rect::from_min_size(at, vec2(width, 0.0)),
        }
    }

    /// The next `height` points, over the card's whole width.
    pub fn row(&mut self, height: f32) -> Rect {
        let top = self.rect.bottom();
        self.rect.max.y += height;
        Rect::from_min_max(pos2(self.rect.left(), top), self.rect.max)
    }

    /// As [`Card::row`], from `left` to the card's right padding.
    pub fn inner(&mut self, left: f32, height: f32) -> Rect {
        let row = self.row(height);
        Rect::from_min_max(row.min + vec2(left, 0.0), row.max - vec2(PAD, 0.0))
    }

    pub fn space(&mut self, height: f32) {
        self.row(height);
    }

    pub fn rule(&mut self, ui: &Ui) {
        let row = self.row(1.0);
        widgets::line(ui.painter(), row.min, row.width());
    }

    /// Icon and title. Returns the row, for a control at its right.
    pub fn header(&mut self, ui: &Ui, icon: Icon, title: &str, height: f32) -> Rect {
        let row = self.inner(PAD, height);
        row_icon(ui, row, icon);
        let text = row.with_min_x(row.left() + INDENT - PAD);
        let style = bold(17.0, theme::INK);
        widgets::label(ui.painter(), text, Align::Min, title, &style);
        row
    }

    /// A header with a choice of two at its right. Returns the one clicked.
    pub fn choice(
        &mut self,
        ui: &mut Ui,
        icon: Icon,
        title: &str,
        options: [&str; 2],
        selected: usize,
    ) -> Option<usize> {
        let row = self.header(ui, icon, title, 76.0);
        let control = Rect::from_center_size(
            pos2(row.right() - 140.0, row.center().y),
            vec2(280.0, CONTROL),
        );
        let clicked = widgets::segmented(ui, control, title, &options, selected);
        self.rule(ui);
        clicked
    }

    pub fn end(self, ui: &Ui) -> Rect {
        ui.painter()
            .set(self.surface, widgets::card_shape(self.rect));
        self.rect
    }
}

/// The icon in the left column of a row.
pub fn row_icon(ui: &Ui, row: Rect, icon: Icon) {
    let center = pos2(row.left() + 10.0, row.center().y);
    widgets::icon(ui.painter(), center, icon, 20.0, theme::MUTED);
}

/// Cuts `width` from the right of `row`, and the gap before it.
pub fn take_right(row: &mut Rect, width: f32, gap: f32) -> Rect {
    let cut = row.with_min_x(row.right() - width);
    row.max.x -= width + gap;
    cut
}

/// The part of a field's row that is level with the field itself.
pub fn control(row: Rect) -> Rect {
    row.with_min_y(row.bottom() - CONTROL)
}

pub fn field_label(ui: &Ui, row: Rect, name: &str) {
    let line = Rect::from_min_size(row.min, vec2(row.width(), LINE));
    let style = bold(theme::SMALL, theme::MUTED);
    widgets::label(ui.painter(), line, Align::Min, name, &style);
}

/// A field under its label, which is also its accessible name.
pub fn field(
    ui: &mut Ui,
    row: Rect,
    name: &str,
    text: &mut String,
    options: Field<'_>,
) -> Response {
    field_label(ui, row, name);
    widgets::text_field(ui, control(row), name, text, options)
}

pub fn quiet_button(ui: &mut Ui, rect: Rect, text: &str) -> bool {
    Button::new(text, Look::Quiet).show(ui, rect).clicked()
}

/// A test's button; it waits while the test runs.
pub fn test_button(ui: &mut Ui, rect: Rect, text: &str, tested: &Tested) -> bool {
    let mut button = Button::new(text, Look::Quiet);
    button.enabled = !matches!(tested, Tested::Running(_));
    button.show(ui, rect).clicked()
}

/// Text of a few lines, cut with an ellipsis after `rows`.
pub fn wrapped(ui: &Ui, text: &str, style: &Type, width: f32, rows: usize) -> Arc<Galley> {
    let mut format = style.format();
    format.line_height = Some(LINE);
    let mut job = LayoutJob::single_section(text.into(), format);
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = rows;
    ui.painter().layout_job(job)
}

/// Paints `galley` in the vertical center of `rect`, readable by a screen reader; what was cut
/// shows on hover.
pub fn text(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let at = pos2(rect.left(), widgets::line_top(rect, &galley));
    let area = Rect::from_min_size(at, galley.size());
    let full = galley.job.text.clone();
    let id = ui.scope_id().with(("text", &full));
    let response = ui.interact(area, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &full));
    if galley.elided {
        response.on_hover_text(full);
    }
    ui.painter().galley(at, galley, theme::INK);
}

/// A test's answer, laid out before its row is made: a dot and a text.
pub struct Answer {
    galley: Arc<Galley>,
    /// `None` while the test runs.
    dot: Option<Color32>,
}

impl Answer {
    const TEXT: f32 = 20.0;

    /// `None` before the first test. `width` is the room for dot and text.
    pub fn new(ui: &Ui, tested: &Tested, width: f32) -> Option<Self> {
        let (text, ink, dot) = match tested {
            Tested::No => return None,
            Tested::Running(_) => ("Testing…", theme::ICON, None),
            Tested::Done { ok: true, text } => (text.as_str(), theme::ICON, Some(theme::OK)),
            Tested::Done { ok: false, text } => (text.as_str(), theme::DANGER, Some(theme::DANGER)),
        };
        let galley = wrapped(ui, text, &bold(theme::TEXT, ink), width - Self::TEXT, 3);
        Some(Self { galley, dot })
    }

    pub fn height(&self) -> f32 {
        self.galley.size().y
    }

    pub fn show(self, ui: &Ui, rect: Rect) {
        let center = pos2(rect.left() + 4.0, rect.center().y);
        match self.dot {
            Some(color) => {
                ui.painter().circle_filled(center, 4.0, color);
            }
            None => {
                let area = Rect::from_center_size(center, vec2(12.0, 12.0));
                egui::Spinner::new().color(theme::MUTED).paint_at(ui, area);
            }
        }
        text(ui, rect.with_min_x(rect.left() + Self::TEXT), self.galley);
    }
}

/// The answer of a test below its fields, with "Connect to it" for each of `servers`. Returns
/// the server chosen.
pub fn answer_row(ui: &mut Ui, card: &mut Card, tested: &Tested, servers: &[u16]) -> Option<u16> {
    let width = card.rect.width() - INDENT - PAD;
    let buttons = connect_width(ui, servers);
    let answer = Answer::new(ui, tested, width - buttons)?;
    card.space(GAP);
    let least = if servers.is_empty() { LINE } else { CONTROL };
    let mut row = card.inner(INDENT, answer.height().max(least));
    let chosen = connect_buttons(ui, &mut row, servers);
    answer.show(ui, row);
    chosen
}

pub fn note(ui: &Ui, card: &mut Card, content: &str) {
    let width = card.rect.width() - INDENT - PAD;
    let galley = wrapped(ui, content, &regular(theme::TEXT, theme::MUTED), width, 4);
    let row = card.inner(INDENT, galley.size().y);
    text(ui, row, galley);
}

fn connect_label(port: u16, only: bool) -> String {
    if only {
        "Connect to it".into()
    } else {
        format!("Connect to {port}")
    }
}

fn connect_button_width(ui: &Ui, label: &str) -> f32 {
    (widgets::width(ui.painter(), label, &bold(theme::TEXT, theme::INK)) + 32.0).ceil()
}

/// The room [`connect_buttons`] takes, with the gaps before them.
pub fn connect_width(ui: &Ui, servers: &[u16]) -> f32 {
    servers
        .iter()
        .map(|port| connect_button_width(ui, &connect_label(*port, servers.len() == 1)) + GAP)
        .sum()
}

/// Cuts a button for each of `servers` from the right of `row`. Returns the one clicked.
pub fn connect_buttons(ui: &mut Ui, row: &mut Rect, servers: &[u16]) -> Option<u16> {
    let mut chosen = None;
    for port in servers {
        let label = connect_label(*port, servers.len() == 1);
        let width = connect_button_width(ui, &label);
        let cut = take_right(row, width, GAP);
        let rect = Rect::from_center_size(cut.center(), vec2(width, CONTROL));
        let button = Button::new(&label, Look::Soft).show(ui, rect);
        if button
            .on_hover_text(format!("Read the FAgent server on 127.0.0.1:{port}"))
            .clicked()
        {
            chosen = Some(*port);
        }
    }
    chosen
}
