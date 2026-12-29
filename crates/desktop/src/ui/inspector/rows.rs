//! The rows of a section. Each copies its value when it is clicked and then says so for a moment,
//! in the value's place.
use super::{
    flow::{ink, muted, Flow, GROUP, LINE, ROW},
    motion::Motion,
    sheet::Row,
    swatch::swatch,
    value::{Paint, Shown},
    view::describe,
    LEFT, RIGHT,
};
use crate::ui::{
    icons::Icon,
    theme,
    widgets::{bold, icon, label, regular, width},
};
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, Rect,
};

const COPIED: &str = "Copied";
/// The least room between a row's label and its value.
const GAP: f32 = 8.0;
/// Where a paint's swatch stands, unless its name needs the room before it.
const SWATCH: f32 = 118.0;
/// The swatch and the space after it.
const SWATCH_STEP: f32 = 26.0;
/// An arrow with the room around it.
const ARROW: f32 = 27.0;
/// How much of a longer text a screen reader gets with its row.
const SPOKEN: usize = 100;

impl Flow<'_> {
    pub fn rows(&mut self, rows: &[Row]) {
        for row in rows {
            match row {
                Row::Value { label, value } => self.value(label, value),
                Row::Paint { label, paint } => self.paint(label, paint, None),
                Row::Entry { label, paint, data } => self.paint(label, paint, Some(data)),
                Row::Change { label, steps, note } => self.change(label, steps, note),
                Row::Node { name, kind } => self.node(name, kind),
                Row::Block {
                    label,
                    aside,
                    text,
                    whole,
                } => {
                    let whole = whole.as_deref().unwrap_or(text);
                    self.block(label.as_deref(), aside.as_deref(), text, whole);
                }
            }
        }
    }

    /// The name of a node with its icon, above the rows about it.
    fn node(&mut self, name: &str, kind: &str) {
        self.next = self.next.max(if self.next == ROW { GROUP } else { 0.0 });
        self.line();
        let row = self.row();
        let text = row.with_min_x(row.left() + 20.0);
        if self.is_in_view(row) {
            let center = row.min + vec2(7.0, 10.0);
            let painter = self.ui.painter();
            icon(painter, center, Icon::of_kind(kind), 15.0, theme::MUTED);
            label(painter, text, Align::Min, name, &ink());
        }
        describe(self.ui, text, (self.section, self.y as i32), name, None);
    }

    pub fn value(&mut self, name: &str, value: &Shown) {
        self.line();
        self.pair(self.row(), name, value);
    }

    /// A label at the left of `rect` and its value at the right.
    pub fn pair(&mut self, rect: Rect, name: &str, value: &Shown) {
        let area = self.copies(rect, &format!("{name}: {}", value.spelled()));
        if !self.is_in_view(rect) {
            return self.copied(area, None, value.copied());
        }
        let needed = width(self.ui.painter(), &value.text, &ink()).ceil() + 1.0;
        let (room, cut) = self.label(rect, name, needed);
        let text = if area.done { COPIED } else { &value.text };
        label(self.ui.painter(), room, Align::Max, text, &ink());
        let more = area.response.hovered().then(|| {
            let name = cut.then(|| name.to_owned());
            let more = self.more(value, room.width());
            name.into_iter().chain(more).collect::<Vec<_>>().join("\n")
        });
        let more = more.filter(|more| !more.is_empty());
        self.copied(area, more, value.copied());
    }

    /// A row's label, which leaves its value the room that `needed` says, but has half of the row at
    /// least. Returns what is left for the value, and whether the label is cut.
    fn label(&self, rect: Rect, name: &str, needed: f32) -> (Rect, bool) {
        let painter = self.ui.painter();
        let most = (rect.width() - GAP - needed).max(rect.width() / 2.0);
        let place = rect.with_max_x(rect.left() + most);
        let drawn = label(painter, place, Align::Min, name, &muted());
        let cut = width(painter, name, &muted()) > most;
        (rect.with_min_x(drawn.right() + GAP), cut)
    }

    /// Every row reacts and has its name for screen readers, but texts are laid out only for those
    /// that are seen: an instance can have a thousand rows.
    fn is_in_view(&self, rect: Rect) -> bool {
        self.ui.is_rect_visible(rect)
    }

    /// What a value in `room` points does not say: the rest of it, and what is behind it.
    fn more(&self, value: &Shown, room: f32) -> Option<String> {
        let cut = width(self.ui.painter(), &value.text, &ink()) > room;
        let whole = value.value.as_ref().filter(|whole| !whole.is_empty());
        let more = value.note.as_ref().or(whole);
        match more {
            Some(more) if cut && !more.starts_with(&value.text) => {
                Some(format!("{}\n{more}", value.text))
            }
            None => cut.then(|| value.text.clone()),
            more => more.cloned(),
        }
    }

    /// A click copies the paint, or the `data` that is painted.
    fn paint(&mut self, name: &str, paint: &Paint, data: Option<&str>) {
        self.next = self.next.max(if self.next == ROW { GROUP } else { 0.0 });
        self.line();
        self.next = 28.0;
        let row = self.row();
        let shown = &paint.shown;
        let opacity = paint.opacity.as_deref().unwrap_or_default();
        let spoken = format!("{name}: {} {opacity}", shown.spelled());
        let mut area = self.copies(row, spoken.trim_end());
        let copied = data.unwrap_or(shown.copied());
        if !self.is_in_view(row) {
            return self.copied(area, None, copied);
        }
        if data.is_some() {
            area.tip = "Click to copy the path data";
        }
        let painter = self.ui.painter();
        let title = label(painter, self.at(LEFT, 0.0, 96.0), Align::Min, name, &ink());
        let mut right = row.right();
        if let Some(opacity) = &paint.opacity {
            let drawn = label(painter, row, Align::Max, opacity, &muted());
            right = drawn.left() - 6.0;
        }
        // The swatches stand in one column; a name that needs more room moves its own.
        let step = paint.swatch.as_ref().map_or(0.0, |_| SWATCH_STEP);
        let needed = width(painter, &shown.text, &ink()).ceil() + 1.0;
        let left = (right - needed - step)
            .max(title.right() + GAP + 4.0)
            .min(self.card.x + SWATCH)
            .floor();
        if let Some(color) = &paint.swatch {
            let frame = Rect::from_min_size(pos2(left, row.top()), vec2(LINE, LINE));
            swatch(painter, frame, color);
        }
        let room = Rect::from_min_max(pos2(left + step, row.top()), pos2(right, row.bottom()));
        let text = if area.done { COPIED } else { &shown.text };
        label(painter, room, Align::Min, text, &ink());
        let hovered = area.response.hovered();
        let more = hovered.then(|| self.more(shown, room.width())).flatten();
        self.copied(area, more, copied);
    }

    /// An animation: what it is called and what starts it, then its rows.
    pub fn motion(&mut self, motion: &Motion) {
        if self.next == ROW {
            self.next = 35.0;
        }
        self.line();
        self.next = 28.0;
        let row = self.row();
        let name = &motion.name;
        let spoken = format!("animation name: {}, {}", name.spelled(), motion.trigger);
        let area = self.copies(row, &spoken);
        if !self.is_in_view(row) {
            self.copied(area, None, name.copied());
            return self.rows(&motion.rows);
        }
        let painter = self.ui.painter();
        let center = row.min + vec2(9.0, 10.0);
        icon(painter, center, Icon::Animation, 18.0, theme::ACCENT);
        let half = self.at(169.0, 0.0, RIGHT - 169.0);
        let trigger = label(painter, half, Align::Max, &motion.trigger, &ink());
        let room = Rect::from_min_max(
            row.min + vec2(25.0, 0.0),
            pos2(trigger.left() - 8.0, row.bottom()),
        );
        let text = if area.done { COPIED } else { &name.text };
        let style = bold(theme::TEXT, theme::ACCENT);
        label(painter, room, Align::Min, text, &style);
        let hovered = area.response.hovered();
        let more = hovered.then(|| self.more(name, room.width())).flatten();
        self.copied(area, more, name.copied());
        self.rows(&motion.rows);
    }

    /// Values with arrows between them, as many as fit; the last one is cut when it is alone too long.
    fn change(&mut self, name: &str, steps: &[Shown], note: &str) {
        self.line();
        let row = self.row();
        let all = |part: fn(&Shown) -> String, between: &str| {
            let steps: Vec<_> = steps.iter().map(part).collect();
            steps.join(between)
        };
        let area = self.copies(row, &format!("{name}: {}", all(Shown::spelled, " to ")));
        let value = all(|step| step.copied().to_owned(), " → ");
        if !self.is_in_view(row) {
            return self.copied(area, None, &value);
        }
        let (room, _) = self.label(row, name, 0.0);
        if area.done {
            label(self.ui.painter(), room, Align::Max, COPIED, &ink());
        } else {
            self.steps(room, steps);
        }
        self.copied(area, Some(note.to_owned()), &value);
    }

    fn steps(&self, rect: Rect, steps: &[Shown]) {
        let painter = self.ui.painter();
        let style = ink();
        let all: Vec<&str> = steps.iter().map(|step| &*step.text).collect();
        let ends: Vec<&str> = match all[..] {
            [first, _, .., last] => vec![first, "…", last],
            _ => Vec::new(),
        };
        let last = all[all.len().saturating_sub(1)..].to_vec();
        // The last value has at least 44 pt, so that arrows line up from row to row.
        let measure = |text: &str| width(painter, text, &style);
        let total = |shown: &[&str]| {
            let texts: f32 = shown.iter().map(|text| measure(text)).sum();
            texts + ARROW * shown.len().saturating_sub(1) as f32
        };
        let shown = [all, ends, last.clone()]
            .into_iter()
            .find(|shown| !shown.is_empty() && total(shown) <= rect.width())
            .unwrap_or(last);
        let mut right = rect.right();
        for (index, text) in shown.iter().rev().enumerate() {
            let size = measure(text).min(rect.width() - 1.0);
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
    }

    /// Text over several lines, under its label. `text` may be only the start of `whole`.
    fn block(&mut self, name: Option<&str>, aside: Option<&str>, text: &str, whole: &str) {
        self.line();
        let first = self.row();
        if name.is_some() {
            self.next = 22.0;
            self.line();
        }
        let mut format = regular(theme::SMALL, theme::INK).format();
        format.line_height = Some(LINE);
        let mut job = LayoutJob::single_section(text.into(), format);
        job.wrap = TextWrapping {
            max_width: RIGHT - LEFT,
            ..TextWrapping::default()
        };
        let galley = self.ui.painter().layout_job(job);
        let rect = Rect::from_min_size(self.row().min, vec2(RIGHT - LEFT, galley.size().y));
        let start: String = text.chars().take(SPOKEN).collect();
        let more = aside.map_or(String::new(), |aside| format!(", {aside}"));
        let spoken = format!("{}{more}: {start}", name.unwrap_or("text"));
        let area = self.copies(first.union(rect), &spoken);
        let painter = self.ui.painter();
        if let Some(name) = name {
            label(painter, first, Align::Min, name, &muted());
        }
        if let Some(aside) = aside.filter(|_| !area.done) {
            label(painter, first, Align::Max, aside, &muted());
        }
        painter.galley(rect.min, galley, theme::INK);
        if area.done {
            // At the end of the first line, over the text where there is no label.
            let style = ink();
            let behind = first.with_min_x(first.right() - width(painter, COPIED, &style) - 8.0);
            let fill = match area.response.hovered() {
                true => theme::TAB,
                false => theme::CARD,
            };
            painter.rect_filled(behind, 0.0, fill);
            label(painter, first, Align::Max, COPIED, &style);
        }
        self.copied(area, None, whole);
        self.y += rect.height() - LINE;
    }
}
