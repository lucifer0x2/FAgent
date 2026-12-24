//! The sections under the inspector's head, painted from top to bottom on the design's grid.
use super::{
    copy, just_copied,
    motion::Motion,
    sheet::{Row, Sheet},
    value::{decimal, Paint, Rgba, Shown, Swatch},
    LEFT, RIGHT,
};
use crate::{
    tab::Tab,
    ui::{
        icons::Icon,
        theme,
        widgets::{self, bold, hit, icon, label, regular, width, Type},
        Action,
    },
};
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, Color32, Id, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};

/// Height of one line of text, and the distance from one row to the next.
const LINE: f32 = 19.0;
const ROW: f32 = 25.0;
/// A paint row starts a group, so it stands a little further off.
const GROUP: f32 = 29.0;
/// The end of the head's buttons, as if they were a row.
const TOP: f32 = 157.0;
/// Room under the last row.
const BOTTOM: f32 = 26.0;
const SWATCH_BORDER: Color32 = Color32::from_rgb(0xd7, 0xdb, 0xdf);

/// Paints everything below the head and returns the content's bottom. `card` is the card's top
/// left corner.
pub(super) fn show(
    ui: &mut Ui,
    card: Pos2,
    tab: &Tab,
    sheet: &Sheet,
    actions: &mut Vec<Action>,
) -> f32 {
    let mut flow = Flow {
        ui,
        card,
        y: TOP,
        next: ROW,
        rule: 34.0,
        rows: 0,
        actions,
    };
    for section in &sheet.sections {
        flow.section(section.title);
        flow.rows(&section.rows);
    }
    bounds(&mut flow, tab);
    if !sheet.motions.is_empty() && flow.toggle("Animations", true) {
        for motion in &sheet.motions {
            flow.motion(motion);
        }
        flow.rule = 35.0;
    }
    scene(&mut flow, tab);
    if !sheet.more.is_empty() && flow.toggle("More properties", false) {
        flow.rows(&sheet.more);
    }
    card.y + flow.y + LINE + BOTTOM
}

/// Where the engine laid the node out, in pixels of its frame.
fn bounds(flow: &mut Flow<'_>, tab: &Tab) {
    flow.section("Computed bounds");
    let Some(bounds) = tab.selected_bounds() else {
        let frame = tab.selected_frame();
        let error = frame.and_then(|frame| tab.frame_error(&frame.id));
        return flow.note(error.unwrap_or("Shown once its frame is loaded."));
    };
    if bounds.hidden {
        return flow.note("Hidden: it takes no layout space.");
    }
    let unit = flow.at(220.0, 0.0, 44.0);
    let style = regular(13.0, theme::MUTED);
    label(flow.ui.painter(), unit, Align::Max, "px", &style);
    let sides = [
        [("X", bounds.x), ("Y", bounds.y)],
        [("W", bounds.width), ("H", bounds.height)],
    ];
    for (index, pair) in sides.into_iter().enumerate() {
        flow.line();
        if index == 0 {
            let top = flow.at(139.5, 1.0, 1.0).min;
            widgets::bar(flow.ui.painter(), top, 42.0);
        }
        for ((name, value), x) in pair.into_iter().zip([LEFT, 149.5]) {
            let rect = flow.at(x, 0.0, 114.5);
            let value = decimal(value.into());
            let painter = flow.ui.painter();
            label(painter, rect, Align::Min, name, &muted());
            label(painter, rect, Align::Max, &value, &ink());
            describe(flow.ui, rect, name, &format!("{name} {value}"), None);
        }
    }
    if bounds.kind == "text" {
        flow.value("Text lines", &bounds.lines.to_string().into());
    }
}

/// The scene the numbers above come from: the web inspector's names for the same values.
fn scene(flow: &mut Flow<'_>, tab: &Tab) {
    let frame = tab.selected_frame();
    let Some(frame) = frame.and_then(|frame| tab.model.frame(&frame.id)) else {
        return;
    };
    flow.section("Scene source");
    flow.value("Revision", &frame.revision.to_string().into());
    flow.value("Renderer", &frame.summary.renderer_version.as_str().into());
    let space = frame.summary.coordinate_space.as_str();
    flow.value("Coordinates", &space.into());
}

fn muted() -> Type {
    regular(14.0, theme::MUTED)
}

fn ink() -> Type {
    bold(14.0, theme::INK)
}

/// Text painted at `rect`, for screen readers and with a tooltip.
pub(super) fn describe(
    ui: &Ui,
    rect: Rect,
    salt: impl std::hash::Hash + std::fmt::Debug,
    text: &str,
    tip: Option<&str>,
) {
    let response = ui.interact(rect, ui.scope_id().with(("text", salt)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    if let Some(tip) = tip {
        response.on_hover_text(tip);
    }
}

struct Flow<'u> {
    ui: &'u mut Ui,
    card: Pos2,
    /// Top of the last line, from the card's top.
    y: f32,
    /// From there to the next line.
    next: f32,
    /// From there to the rule of the next section.
    rule: f32,
    /// Lines so far: what tells one row's ID from another's.
    rows: usize,
    actions: &'u mut Vec<Action>,
}

impl Flow<'_> {
    /// A line's part `width` wide at `x`, moved `down`.
    fn at(&self, x: f32, down: f32, width: f32) -> Rect {
        Rect::from_min_size(self.card + vec2(x, self.y + down), vec2(width, LINE))
    }

    fn line(&mut self) {
        self.y += self.next;
        self.next = ROW;
        self.rows += 1;
    }

    /// A rule and a title under it.
    fn section(&mut self, title: &str) {
        // The first section stands one point closer, as in the design.
        let first = if self.y == TOP { 1.0 } else { 0.0 };
        self.y += self.rule;
        self.rule = 34.0;
        let rule = self.at(LEFT, 0.0, RIGHT - LEFT);
        widgets::line(self.ui.painter(), rule.min, rule.width());
        self.y += 14.0 - first;
        self.next = GROUP - first;
        let rect = self.at(LEFT, 0.0, 199.0);
        label(self.ui.painter(), rect, Align::Min, title, &ink());
    }

    /// A section that opens and closes. Returns whether it is open.
    fn toggle(&mut self, title: &str, open_at_first: bool) -> bool {
        self.section(title);
        let slot = self.ui.scope_id().with(("open", title));
        let mut open = self
            .ui
            .data(|data| data.get_temp(slot))
            .unwrap_or(open_at_first);
        let row = self.at(LEFT, 0.0, RIGHT - LEFT);
        let area = row.expand2(vec2(6.0, 4.0));
        let response = hit(self.ui, area, title, Role::DisclosureTriangle, title);
        if response.clicked() {
            open = !open;
            self.ui.data_mut(|data| data.insert_temp(slot, open));
        }
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        self.ui
            .ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(open));
        let tint = if response.hovered() {
            theme::INK
        } else {
            theme::MUTED
        };
        let glyph = if open {
            Icon::ExpandLess
        } else {
            Icon::ExpandMore
        };
        let center = pos2(row.right() - 9.0, row.top() + 9.0);
        icon(self.ui.painter(), center, glyph, 18.0, tint);
        open
    }

    fn rows(&mut self, rows: &[Row]) {
        for row in rows {
            match row {
                Row::Value { label, value } => self.value(label, value),
                Row::Paint { label, paint } => self.paint(label, paint),
                Row::Change { label, steps, note } => self.change(label, steps, note),
                Row::Block { label, text, whole } => {
                    self.block(label.as_deref(), text, whole.as_deref().unwrap_or(text));
                }
            }
        }
    }

    /// The label of a row; returns what is left for its value.
    fn label(&mut self, text: &str) -> Rect {
        self.line();
        let painter = self.ui.painter();
        let rect = self.at(LEFT, 0.0, 156.0);
        let drawn = label(painter, rect, Align::Min, text, &muted());
        let left = drawn.right().max(rect.left() + 28.0) + 12.0;
        let row = self.at(LEFT, 0.0, RIGHT - LEFT);
        Rect::from_min_max(pos2(left, row.top()), row.max)
    }

    fn value(&mut self, name: &str, value: &Shown) {
        let rect = self.label(name);
        let painter = self.ui.painter();
        label(painter, rect, Align::Max, &value.text, &ink());
        let cut = width(painter, &value.text, &ink()) > rect.width();
        let tip = match (&value.note, cut) {
            (Some(note), false) => Some(note.clone()),
            (Some(note), true) => Some(format!("{}\n{note}", value.text)),
            (None, true) => Some(value.text.clone()),
            (None, false) => None,
        };
        self.describe(&format!("{name}: {}", value.text), tip.as_deref());
    }

    fn describe(&self, text: &str, tip: Option<&str>) {
        let row = self.at(LEFT, 0.0, RIGHT - LEFT);
        describe(self.ui, row, self.rows, text, tip);
    }

    fn paint(&mut self, name: &str, paint: &Paint) {
        self.next = self.next.max(if self.next == ROW { GROUP } else { 0.0 });
        self.line();
        self.next = 28.0;
        let painter = self.ui.painter();
        label(painter, self.at(LEFT, 0.0, 96.0), Align::Min, name, &ink());
        let mut left = 118.0;
        if let Some(color) = &paint.swatch {
            swatch(painter, self.at(left, 0.0, LINE), color);
            left += 26.0;
        }
        let mut right = RIGHT;
        if let Some(opacity) = &paint.opacity {
            let drawn = label(
                painter,
                self.at(217.0, 0.0, 47.0),
                Align::Max,
                opacity,
                &muted(),
            );
            right = drawn.left() - self.card.x - 6.0;
        }
        let text = self.at(left, 0.0, right - left);
        label(painter, text, Align::Min, &paint.text, &ink());
        let cut = width(painter, &paint.text, &ink()) > text.width();
        let tip = paint.note.as_ref().or(cut.then_some(&paint.text));
        let opacity = paint.opacity.as_deref().unwrap_or_default();
        let spoken = format!("{name}: {} {opacity}", paint.text);
        self.describe(spoken.trim_end(), tip.map(String::as_str));
    }

    fn motion(&mut self, motion: &Motion) {
        if self.next == ROW {
            self.next = 35.0;
        }
        self.line();
        self.next = 28.0;
        let painter = self.ui.painter();
        let center = self.at(LEFT, 0.0, 18.0).min + vec2(9.0, 10.0);
        icon(painter, center, Icon::Animation, 18.0, theme::ACCENT);
        let trigger = label(
            painter,
            self.at(169.0, 0.0, 95.0),
            Align::Max,
            &motion.trigger,
            &ink(),
        );
        let room = trigger.left() - self.card.x - 8.0 - 41.0;
        let name = bold(14.0, theme::ACCENT);
        label(
            painter,
            self.at(41.0, 0.0, room),
            Align::Min,
            &motion.name.text,
            &name,
        );
        let spoken = format!("{}, {}", motion.name.text, motion.trigger);
        self.describe(&spoken, motion.name.note.as_deref());
        self.rows(&motion.rows);
    }

    /// Values with arrows between them, as many as fit.
    fn change(&mut self, name: &str, steps: &[String], note: &str) {
        let rect = self.label(name);
        let painter = self.ui.painter();
        let style = ink();
        let ends: Vec<&str> = match steps {
            [first, _, .., last] => vec![first, "…", last],
            _ => Vec::new(),
        };
        let all: Vec<&str> = steps.iter().map(String::as_str).collect();
        let last = all[all.len().saturating_sub(1)..].to_vec();
        // The last value has at least 44 pt, so that arrows line up from row to row.
        let measure = |text: &str| width(painter, text, &style);
        let total = |shown: &[&str]| {
            let texts: f32 = shown.iter().map(|text| measure(text)).sum();
            texts + ARROW * shown.len().saturating_sub(1) as f32
        };
        let shown = [all, ends, last]
            .into_iter()
            .find(|shown| !shown.is_empty() && total(shown) <= rect.width())
            .unwrap_or_default();
        let mut right = rect.right();
        for (index, text) in shown.iter().rev().enumerate() {
            let size = measure(text);
            let at = Rect::from_min_max(
                pos2(right - size - 1.0, rect.top()),
                pos2(right, rect.bottom()),
            );
            label(painter, at, Align::Max, text, &style);
            if index + 1 == shown.len() {
                break;
            }
            let slot = if index == 0 && rect.width() >= total(&shown) + 44.0 {
                size.max(44.0)
            } else {
                size
            };
            // In the middle of the gap, or next to the room the last value keeps free.
            let gap = if slot > size { 11.0 } else { ARROW / 2.0 };
            let center = pos2(right - slot - gap, rect.top() + 10.0);
            icon(painter, center, Icon::ArrowForward, 16.0, theme::MUTED);
            right -= slot + ARROW;
        }
        self.describe(&format!("{name}: {}", steps.join(" to ")), Some(note));
    }

    /// Text over several lines. A click copies all of it.
    fn block(&mut self, name: Option<&str>, text: &str, whole: &str) {
        if let Some(name) = name {
            self.label(name);
            self.next = 22.0;
        }
        self.line();
        let mut format = regular(13.0, theme::INK).format();
        format.line_height = Some(LINE);
        let mut job = LayoutJob::single_section(text.into(), format);
        job.wrap = TextWrapping {
            max_width: RIGHT - LEFT,
            ..TextWrapping::default()
        };
        let galley = self.ui.painter().layout_job(job);
        let rect = Rect::from_min_size(
            self.at(LEFT, 0.0, 0.0).min,
            vec2(RIGHT - LEFT, galley.size().y),
        );
        let control: Id = self.ui.scope_id().with(("block", self.rows));
        let area = rect.expand2(vec2(6.0, 2.0));
        let spoken = format!("Copy {}", name.unwrap_or("text"));
        let response = hit(self.ui, area, control, Role::Button, &spoken);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        let painter = self.ui.painter();
        if response.hovered() {
            painter.rect_filled(area, 6.0, theme::TAB);
        }
        painter.galley(rect.min, galley, theme::INK);
        let tip = if just_copied(self.ui, control) {
            "Copied"
        } else {
            "Click to copy"
        };
        if response.on_hover_text(tip).clicked() {
            copy(self.ui, control, whole.to_owned(), self.actions);
        }
        self.y += rect.height() - LINE;
    }

    /// One sentence in place of rows.
    fn note(&mut self, text: &str) {
        self.line();
        let mut format = regular(13.0, theme::MUTED).format();
        format.line_height = Some(LINE);
        let mut job = LayoutJob::single_section(text.into(), format);
        job.wrap.max_width = RIGHT - LEFT;
        let galley = self.ui.painter().layout_job(job);
        let rect = Rect::from_min_size(self.at(LEFT, 0.0, 0.0).min, galley.size());
        self.ui.painter().galley(rect.min, galley, theme::MUTED);
        describe(self.ui, rect, self.rows, text, None);
        self.y += rect.height() - LINE;
    }
}

/// An arrow with the room around it.
const ARROW: f32 = 27.0;

fn swatch(painter: &egui::Painter, frame: Rect, swatch: &Swatch) {
    // Under the middle of the border, so that its outer edge stays clean.
    let rect = frame.shrink(0.5);
    const RADIUS: f32 = 4.5;
    let color = |[r, g, b, a]: Rgba| Color32::from_rgba_unmultiplied(r, g, b, a);
    match swatch {
        Swatch::Solid(rgba) => {
            painter.rect_filled(rect, RADIUS, color(*rgba));
        }
        Swatch::Gradient(stops) => {
            // Bands of half a point, shorter where the corners are round.
            let bands = (rect.height() * 2.0) as usize;
            for band in 0..bands {
                let y = (band as f32 + 0.5) / 2.0;
                let edge = y.min(rect.height() - y);
                let from_center = (RADIUS - edge).max(0.0);
                let inset = RADIUS - (RADIUS * RADIUS - from_center * from_center).sqrt();
                let band = Rect::from_min_max(
                    pos2(rect.left() + inset, rect.top() + y - 0.25),
                    pos2(rect.right() - inset, rect.top() + y + 0.25),
                );
                painter.rect_filled(band, 0.0, color(at(stops, y / rect.height())));
            }
        }
    }
    let border = Stroke::new(1.0, SWATCH_BORDER);
    painter.rect_stroke(frame, 5.0, border, StrokeKind::Inside);
}

/// The color of a gradient at `t`, 0–1.
fn at(stops: &[(f32, Rgba)], t: f32) -> Rgba {
    let after = stops.iter().position(|(stop, _)| *stop >= t);
    match after {
        Some(0) => stops[0].1,
        Some(index) => {
            let ((from, a), (to, b)) = (stops[index - 1], stops[index]);
            let share = ((t - from) / (to - from).max(f32::EPSILON)).clamp(0.0, 1.0);
            std::array::from_fn(|channel| {
                egui::lerp(f32::from(a[channel])..=f32::from(b[channel]), share).round() as u8
            })
        }
        None => stops.last().map_or([0; 4], |(_, color)| *color),
    }
}

#[cfg(test)]
mod tests {
    use super::at;

    #[test]
    fn a_gradient_blends_between_its_stops() {
        let stops = [(0.2, [0, 0, 0, 255]), (0.6, [200, 100, 0, 55])];
        assert_eq!(at(&stops, 0.0), [0, 0, 0, 255]);
        assert_eq!(at(&stops, 0.4), [100, 50, 0, 155]);
        assert_eq!(at(&stops, 1.0), [200, 100, 0, 55]);
        assert_eq!(at(&[], 0.5), [0; 4]);
    }
}
