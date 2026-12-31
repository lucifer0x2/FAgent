//! The controls the design repeats, painted at exact rectangles. Every control that reacts goes
//! through [`hit`], which gives it an accessible name, keyboard focus and a hand cursor.
use super::{
    fonts,
    icons::{Icon, Source},
    outlines, theme,
};
use crate::{platform, scroll};
use egui::{
    epaint::{text::VariationCoords, RectShape},
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, Color32, CornerRadius, FontId, Galley, Id, Painter, Pos2, Rect, Response, Role,
    Sense, Shape, Stroke, StrokeKind, TextFormat, Ui, WidgetInfo,
};

/// Size, weight and color of one line of text.
#[derive(Debug, Clone)]
pub struct Type {
    font: FontId,
    color: Color32,
    /// Besides what the font asks for at this size.
    spacing: f32,
}

pub fn regular(size: f32, color: Color32) -> Type {
    Type {
        font: FontId::proportional(size),
        color,
        spacing: 0.0,
    }
}

pub fn bold(size: f32, color: Color32) -> Type {
    Type {
        font: fonts::bold(size),
        color,
        spacing: 0.0,
    }
}

impl Type {
    pub fn spacing(self, spacing: f32) -> Self {
        Self { spacing, ..self }
    }

    pub fn font(&self) -> FontId {
        self.font.clone()
    }

    pub fn format(&self) -> TextFormat {
        let size = self.font.size;
        TextFormat {
            extra_letter_spacing: self.spacing + platform::ui_tracking(size),
            // The cut of the letters for this size, in fonts that have it.
            coords: VariationCoords::new([("opsz", size)]),
            ..TextFormat::simple(self.font.clone(), self.color)
        }
    }
}

/// One line inside `rect`, centered vertically and cut with an ellipsis at its width. Returns
/// where the text is.
pub fn label(painter: &Painter, rect: Rect, align: Align, text: &str, style: &Type) -> Rect {
    let mut job = LayoutJob::single_section(text.into(), style.format());
    job.break_on_newline = false;
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    let galley = painter.layout_job(job);
    let x = match align {
        Align::Min => rect.left(),
        Align::Center => rect.center().x - galley.size().x / 2.0,
        Align::Max => rect.right() - galley.size().x,
    };
    let at = pos2(x, line_top(rect, &galley));
    let drawn = Rect::from_min_size(at, galley.size());
    painter.galley(at, galley, style.color);
    drawn
}

/// The top of `galley` centered in `rect`, with its baseline where the design's renderer has it:
/// as in a browser, a font's ascent and descent and the space above them are whole points.
pub fn line_top(rect: Rect, galley: &Galley) -> f32 {
    let first = galley.rows.first();
    let Some((row, glyph)) = first.and_then(|row| Some((row, row.glyphs.first()?))) else {
        return rect.center().y - galley.size().y / 2.0;
    };
    let ascent = glyph.font_ascent.round();
    let descent = (glyph.font_height - glyph.font_ascent).round();
    let more_rows = galley.size().y - row.size.y;
    let above = ((rect.height() - more_rows - ascent - descent) / 2.0).floor();
    rect.top() + above + ascent - glyph.pos.y
}

/// The width `text` takes on one line.
pub fn width(painter: &Painter, text: &str, style: &Type) -> f32 {
    let job = LayoutJob::single_section(text.into(), style.format());
    painter.layout_job(job).size().x
}

pub fn icon(painter: &Painter, center: Pos2, icon: Icon, size: f32, color: Color32) {
    // Whole sizes keep the glyph in the middle of its line.
    let size = (size * icon.share()).round();
    let glyph = match icon.source() {
        Source::Glyph(glyph) => glyph,
        Source::Outline(outline) => return outlines::show(painter, outline, center, size, color),
    };
    let galley = painter.layout_no_wrap(glyph.into(), fonts::icons(size), color);
    painter.galley(center - galley.size() / 2.0, galley, color);
}

/// The surface of a floating card, with its shadows and hairline.
pub fn card(painter: &Painter, rect: Rect) {
    painter.add(card_shape(rect));
}

/// [`card`] over other cards, where the hairline alone would not tell them apart.
pub fn popover(painter: &Painter, rect: Rect) {
    painter.add(surface(rect, Stroke::new(1.0, theme::OUTLINE)));
}

/// The surface alone, for a card whose height is known only after its content.
pub fn card_shape(rect: Rect) -> Shape {
    surface(rect, theme::card_outline())
}

fn surface(rect: Rect, outline: Stroke) -> Shape {
    let radius = CornerRadius::same(theme::CARD_RADIUS);
    let surface = RectShape::new(rect, radius, theme::CARD, outline, StrokeKind::Outside);
    let shadows = theme::card_shadows().map(|shadow| shadow.as_shape(rect, radius).into());
    Shape::Vec(shadows.into_iter().chain([surface.into()]).collect())
}

/// A floating card over the board: draws the surface, keeps the pointer and the wheel from
/// reaching the board, and returns a `Ui` clipped to it. `name` tells it from the other cards.
/// It is no stop for the Tab key, which has nothing to do there.
pub fn card_ui(ui: &mut Ui, rect: Rect, name: &str) -> Ui {
    card(ui.painter(), rect);
    let id = ui.scope_id().with(("card", name));
    ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    scroll::mark(ui, rect, id);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("card-content", name))
            .max_rect(rect)
            .layout(egui::Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

pub fn line(painter: &Painter, from: Pos2, length: f32) {
    painter.rect_filled(
        Rect::from_min_size(from, vec2(length, 1.0)),
        0.0,
        theme::LINE,
    );
}

pub fn bar(painter: &Painter, from: Pos2, length: f32) {
    painter.rect_filled(
        Rect::from_min_size(from, vec2(1.0, length)),
        0.0,
        theme::LINE,
    );
}

/// A clickable area. The caller paints it; the focus ring is painted here.
pub fn hit(
    ui: &Ui,
    rect: Rect,
    salt: impl std::hash::Hash + std::fmt::Debug,
    role: Role,
    name: &str,
) -> Response {
    hit_as(ui, rect, hit_id(ui, salt), Sense::click(), role, name)
}

fn hit_id(ui: &Ui, salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    ui.scope_id().with(("hit", salt))
}

/// [`hit`] with its own ID and sense: one of many rows takes clicks without a stop for the Tab
/// key.
pub fn hit_as(ui: &Ui, rect: Rect, id: Id, sense: Sense, role: Role, name: &str) -> Response {
    let response = area(ui, rect, id, sense, role, name);
    if response.has_focus() {
        focus_ring(ui, rect);
    }
    response
}

fn focus_ring(ui: &Ui, rect: Rect) {
    let ring = Stroke::new(2.0, theme::ACCENT.gamma_multiply(0.6));
    ui.painter()
        .rect_stroke(rect.expand(2.0), 10.0, ring, StrokeKind::Outside);
}

fn area(ui: &Ui, rect: Rect, id: Id, sense: Sense, role: Role, name: &str) -> Response {
    let enabled = ui.is_enabled();
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(role, enabled, name));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A square icon button without a surface until it is hovered.
pub fn icon_button(ui: &Ui, rect: Rect, glyph: Icon, size: f32, name: &str) -> Response {
    let response = hit(ui, rect, name, Role::Button, name);
    if response.hovered() {
        ui.painter().rect_filled(rect, 8.0, theme::TAB);
    }
    icon(ui.painter(), rect.center(), glyph, size, theme::MUTED);
    response.on_hover_text(name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one main action.
    Primary,
    /// Blue on a pale blue surface.
    Soft,
    Quiet,
    Outlined,
    /// The one main action, where it takes something away.
    Danger,
}

pub struct Button<'a> {
    pub text: &'a str,
    /// What a screen reader says, where `text` alone does not tell it from another button.
    pub name: Option<&'a str>,
    /// One name for a button whose `text` changes: to egui it is another button otherwise, and
    /// the keyboard loses its place.
    pub id: Option<&'static str>,
    /// An icon left of the text, and its size.
    pub icon: Option<(Icon, f32)>,
    /// Between the icon and the text.
    pub gap: f32,
    pub look: Look,
    pub size: f32,
    pub radius: f32,
    pub enabled: bool,
    /// Show the keyboard focus. Off for a button that has it before any key was pressed.
    pub ring: bool,
}

impl<'a> Button<'a> {
    /// The settings page's buttons; other places change `size` and `radius`.
    pub fn new(text: &'a str, look: Look) -> Self {
        Self {
            text,
            name: None,
            id: None,
            icon: None,
            gap: 5.0,
            look,
            size: theme::TEXT,
            radius: 9.0,
            enabled: true,
            ring: true,
        }
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        ui.add_enabled_ui(self.enabled, |ui| {
            let id = hit_id(ui, self.id.unwrap_or(self.text));
            let name = self.name.unwrap_or(self.text);
            let response = area(ui, rect, id, Sense::click(), Role::Button, name);
            if self.ring && response.has_focus() {
                focus_ring(ui, rect);
            }
            let hovered = response.hovered() && self.enabled;
            let (fill, ink, glyph) = match self.look {
                Look::Primary => (theme::ACCENT, Color32::WHITE, Color32::WHITE),
                Look::Soft => (theme::ACCENT_SOFT, theme::ACCENT, theme::ACCENT),
                Look::Quiet => (theme::QUIET, theme::INK, theme::MUTED),
                Look::Outlined => (theme::CARD, theme::INK, theme::MUTED),
                Look::Danger => (theme::DANGER, Color32::WHITE, Color32::WHITE),
            };
            let fill = if hovered {
                fill.lerp_to_gamma(theme::INK, 0.06)
            } else {
                fill
            };
            let painter = ui.painter();
            painter.rect_filled(rect, self.radius, fill);
            if self.look == Look::Outlined {
                let border = Stroke::new(1.0, theme::BORDER);
                painter.rect_stroke(rect, self.radius, border, StrokeKind::Inside);
            }
            let style = bold(self.size, ink);
            let text = width(painter, self.text, &style);
            let lead = self.icon.map_or(0.0, |(_, size)| size + self.gap);
            let left = (rect.center().x - (text + lead) / 2.0).max(rect.left() + 4.0);
            if let Some((name, size)) = self.icon {
                let center = pos2(left + size / 2.0, rect.center().y);
                icon(painter, center, name, size, glyph);
            }
            let text = Rect::from_min_max(
                pos2(left + lead, rect.top()),
                pos2(rect.right() - 2.0, rect.bottom()),
            );
            label(painter, text, Align::Min, self.text, &style);
            response
        })
        .inner
    }
}

/// The 38 × 22 switch. Returns true when it was flipped.
pub fn switch(ui: &mut Ui, at: Pos2, on: &mut bool, name: &str) -> bool {
    let rect = Rect::from_min_size(at, vec2(38.0, 22.0));
    let response = hit(ui, rect, name, Role::CheckBox, name);
    let (enabled, value) = (ui.is_enabled(), *on);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, value, name));
    let clicked = response.clicked();
    if clicked {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(response.id, *on);
    let track = theme::OFF.lerp_to_gamma(theme::ACCENT, t);
    ui.painter().rect_filled(rect, 11.0, track);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    let thumb = Rect::from_center_size(pos2(x, rect.center().y), vec2(16.0, 16.0));
    ui.painter()
        .add(theme::thumb_shadow().as_shape(thumb, CornerRadius::same(8)));
    ui.painter()
        .circle_filled(thumb.center(), 8.0, Color32::WHITE);
    clicked
}

/// A segmented control: one of `options` is in front. Returns the one clicked.
pub fn segmented(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    options: &[&str],
    selected: usize,
) -> Option<usize> {
    ui.painter().rect_filled(rect, 10.0, theme::QUIET);
    let inner = rect.shrink(3.0);
    let gap = 2.0;
    let count = options.len() as f32;
    let side = (inner.width() - gap * (count - 1.0)) / count;
    let mut clicked = None;
    for (index, option) in options.iter().enumerate() {
        let left = inner.left() + index as f32 * (side + gap);
        let segment = Rect::from_min_size(pos2(left, inner.top()), vec2(side, inner.height()));
        let response = hit(ui, segment, (name, index), Role::RadioButton, option);
        let front = index == selected;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, front, *option));
        if front {
            let shadow = theme::segment_shadow();
            ui.painter().add(shadow.as_shape(segment, 8));
            ui.painter().rect_filled(segment, 8.0, theme::CARD);
        }
        let color = if front { theme::ACCENT } else { theme::MUTED };
        label(
            ui.painter(),
            segment,
            Align::Center,
            option,
            &bold(theme::TEXT, color),
        );
        if response.clicked() && !front {
            clicked = Some(index);
        }
    }
    clicked
}

/// Options of [`text_field`].
#[derive(Default)]
pub struct Field<'a> {
    pub hint: &'a str,
    pub password: bool,
    /// Room kept free at the right, for an icon.
    pub right: f32,
}

/// A bordered one-line text field. `name` is its accessible name.
pub fn text_field(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    text: &mut String,
    options: Field<'_>,
) -> Response {
    let painter = ui.painter().clone();
    let radius = 8.0;
    painter.rect_filled(rect, radius, theme::CARD);
    // 12 points inside the border, and half a point up as in [`label`].
    let inner = Rect::from_min_max(
        rect.min + vec2(13.0, 0.0),
        rect.max - vec2(13.0 + options.right, 1.0),
    );
    let edit = egui::TextEdit::singleline(text)
        .id_salt(("field", name))
        .frame(egui::Frame::NONE)
        .hint_text(egui::RichText::new(options.hint).color(theme::FAINT))
        .password(options.password)
        .font(FontId::proportional(theme::TEXT))
        .text_color(theme::INK)
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let response = ui.put(inner, edit);
    let accessible = name.to_owned();
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(accessible);
    });
    let border = if response.has_focus() {
        Stroke::new(1.5, theme::ACCENT)
    } else {
        Stroke::new(1.0, theme::BORDER)
    };
    painter.rect_stroke(rect, radius, border, StrokeKind::Inside);
    response
}

/// The `#` of the FAgent mark, for a square `side` around `center`.
pub fn hash(painter: &Painter, center: Pos2, side: f32, color: Color32) {
    // The proportions of `web/public/favicon.svg`.
    let (reach, offset) = (side * 0.5, side * 0.2);
    let stroke = Stroke::new(side * 0.12, color);
    for at in [-offset, offset] {
        for (from, to) in [
            (vec2(at, -reach), vec2(at, reach)),
            (vec2(-reach, at), vec2(reach, at)),
        ] {
            painter.line_segment([center + from, center + to], stroke);
            painter.circle_filled(center + from, stroke.width / 2.0, color);
            painter.circle_filled(center + to, stroke.width / 2.0, color);
        }
    }
}

/// The FAgent mark, a dark square with round corners.
pub fn brand(painter: &Painter, rect: Rect) {
    outlines::show_mark(painter, rect.center(), rect.width());
}

/// Surface and glyph colors of a project's badge and generated cover.
const PROJECT_COLORS: [(u32, u32); 6] = [
    (0x0d392f, 0xd5ff74),
    (0xffe3d8, 0xac5130),
    (0x2a2150, 0xc9a7ff),
    (0xffd968, 0x23201c),
    (0xd3e8e6, 0x0f6a5c),
    (0x2f4db8, 0xdfe8ff),
];

/// Two colors that stay with a project ID: a surface and what is drawn on it.
pub fn project_colors(project: &str) -> (Color32, Color32) {
    // FNV-1a, so a project keeps its colors between runs.
    let hash = project
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let (surface, glyph) = PROJECT_COLORS[(hash % PROJECT_COLORS.len() as u64) as usize];
    let color = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    (color(surface), color(glyph))
}

/// The small square that stands for a project in tabs and cards.
pub fn project_badge(painter: &Painter, rect: Rect, project: &str) {
    let (surface, glyph) = project_colors(project);
    painter.rect_filled(rect, 6.0, surface);
    icon(
        painter,
        rect.center(),
        Icon::Layers,
        rect.width() * 0.7,
        glyph,
    );
}
