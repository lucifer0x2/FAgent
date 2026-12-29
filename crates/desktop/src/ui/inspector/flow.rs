//! The design's grid under the inspector's head: sections one under the other, and the areas in
//! them that copy a value.
use super::{copy, just_copied, view::describe, LEFT, RIGHT};
use crate::ui::{
    icons::Icon,
    theme,
    widgets::{self, bold, hit, hit_as, icon, label, regular, Type},
    Action,
};
use egui::{
    pos2, text::LayoutJob, vec2, Align, EventFilter, Id, Key, Modifiers, Pos2, Rect, Response,
    Role, Sense, Ui,
};

/// Height of one line of text, and the distance from one row to the next.
pub(super) const LINE: f32 = 19.0;
pub(super) const ROW: f32 = 25.0;
/// A paint row starts a group, so it stands a little further off.
pub(super) const GROUP: f32 = 29.0;
/// The end of the head's buttons, as if they were a row.
const TOP: f32 = 157.0;
/// Room under the last row.
const BOTTOM: f32 = 26.0;
/// How far a row's surface reaches around its text. The surfaces of two rows touch.
const AROUND: egui::Vec2 = vec2(6.0, 3.0);

pub(super) fn muted() -> Type {
    regular(theme::TEXT, theme::MUTED)
}

pub(super) fn ink() -> Type {
    bold(theme::TEXT, theme::INK)
}

pub(super) struct Flow<'u> {
    pub ui: &'u mut Ui,
    pub card: Pos2,
    /// Top of the last line, from the card's top.
    pub y: f32,
    /// From there to the next line.
    pub next: f32,
    /// From there to the rule of the next section.
    rule: f32,
    actions: &'u mut Vec<Action>,
    /// What the IDs of this node's rows start with; those of a section continue with its title.
    node: Id,
    pub section: Id,
    /// Areas that copy in the sections before.
    before: usize,
    /// The areas that copy, from top to bottom.
    copies: Vec<Id>,
    /// The one of them that the Tab key stops at.
    front: Option<Id>,
}

impl<'u> Flow<'u> {
    pub fn new(ui: &'u mut Ui, card: Pos2, node: Id, actions: &'u mut Vec<Action>) -> Self {
        let front: Option<(Id, Id)> = ui.data(|data| data.get_temp(front_slot(ui)));
        Self {
            card,
            y: TOP,
            next: ROW,
            rule: 34.0,
            actions,
            node,
            section: node,
            before: 0,
            copies: Vec::new(),
            front: front.filter(|(of, _)| *of == node).map(|(_, row)| row),
            ui,
        }
    }

    /// A line's part `width` wide at `x`, moved `down`.
    pub fn at(&self, x: f32, down: f32, width: f32) -> Rect {
        Rect::from_min_size(self.card + vec2(x, self.y + down), vec2(width, LINE))
    }

    /// The last line, from margin to margin.
    pub fn row(&self) -> Rect {
        self.at(LEFT, 0.0, RIGHT - LEFT)
    }

    pub fn line(&mut self) {
        self.y += self.next;
        self.next = ROW;
    }

    /// A rule and a title under it.
    pub fn section(&mut self, title: &str) {
        self.section = self.node.with(title);
        self.before = self.copies.len();
        // The first section stands one point closer, as in the design.
        let first = if self.y == TOP { 1.0 } else { 0.0 };
        self.y += self.rule;
        self.rule = 34.0;
        let rule = self.row();
        widgets::line(self.ui.painter(), rule.min, rule.width());
        self.y += 14.0 - first;
        self.next = GROUP - first;
        let rect = self.at(LEFT, 0.0, 199.0);
        label(self.ui.painter(), rect, Align::Min, title, &ink());
    }

    /// A section that opens and closes. Returns whether it is open.
    pub fn toggle(&mut self, title: &str, open_at_first: bool) -> bool {
        self.section(title);
        let slot = self.ui.scope_id().with(("open", title));
        let mut open = self
            .ui
            .data(|data| data.get_temp(slot))
            .unwrap_or(open_at_first);
        let row = self.row();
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

    /// The rows of the animations end a little further from the next section.
    pub fn end_motions(&mut self) {
        self.rule = 35.0;
    }

    /// One sentence in place of rows.
    pub fn note(&mut self, text: &str) {
        self.line();
        let mut format = regular(theme::SMALL, theme::MUTED).format();
        format.line_height = Some(LINE);
        let mut job = LayoutJob::single_section(text.into(), format);
        job.wrap.max_width = RIGHT - LEFT;
        let galley = self.ui.painter().layout_job(job);
        let rect = Rect::from_min_size(self.row().min, galley.size());
        self.ui.painter().galley(rect.min, galley, theme::MUTED);
        describe(self.ui, rect, self.section, text, None);
        self.y += rect.height() - LINE;
    }

    /// Makes a part of the card copy a value: its surface, painted here under what the caller
    /// paints, and its name for screen readers, `Copy <what>`. Ends with [`Flow::copied`].
    pub fn copies(&mut self, content: Rect, what: &str) -> Copying {
        let area = content.expand2(AROUND);
        let id = self.section.with(self.copies.len() - self.before);
        // One stop for the Tab key, as in the layers card; the arrow keys go to the others.
        let sense = match self.front {
            Some(front) if front != id => Sense::CLICK,
            None if !self.copies.is_empty() => Sense::CLICK,
            _ => Sense::click(),
        };
        self.copies.push(id);
        let name = format!("Copy {what}");
        let response = hit_as(self.ui, area, id, sense, Role::Button, &name);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        if response.hovered() {
            self.ui.painter().rect_filled(area, 6.0, theme::TAB);
        }
        Copying {
            done: just_copied(self.ui, id),
            tip: "Click to copy",
            response,
        }
    }

    /// `more` is what the row does not say about its value, for the tooltip.
    pub fn copied(&mut self, area: Copying, more: Option<String>, value: &str) {
        let response = area.response;
        if response.clicked() {
            self.front = Some(response.id);
            copy(self.ui, response.id, value.to_owned(), self.actions);
        }
        if response.hovered() {
            let more = more.map_or(String::new(), |more| more + "\n");
            response.on_hover_text(more + area.tip);
        }
    }

    /// Returns the bottom of the content.
    pub fn end(mut self) -> f32 {
        self.keys();
        let front = self.front.filter(|front| self.copies.contains(front));
        let slot = front_slot(self.ui);
        self.ui.data_mut(|data| match front {
            Some(front) => {
                data.insert_temp(slot, (self.node, front));
            }
            None => data.remove::<(Id, Id)>(slot),
        });
        self.card.y + self.y + LINE + BOTTOM
    }

    /// The arrow keys while a row has the focus.
    fn keys(&mut self) {
        let focused = self.ui.memory(|memory| memory.focused());
        let Some(at) = self.copies.iter().position(|id| Some(*id) == focused) else {
            return;
        };
        let arrows = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        let settled = self.ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(self.copies[at], arrows);
            memory.had_focus_last_frame(self.copies[at])
        });
        if !settled {
            // egui keeps the arrow keys for itself until a second pass with the focus.
            self.ui.ctx().request_repaint();
        }
        let pressed = |keys: [Key; 2]| {
            let mut take = |key| self.ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            keys.into_iter().any(&mut take)
        };
        let mut to = at;
        if pressed([Key::ArrowDown, Key::ArrowRight]) {
            to = (at + 1).min(self.copies.len() - 1);
        }
        if pressed([Key::ArrowUp, Key::ArrowLeft]) {
            to = at.saturating_sub(1);
        }
        self.front = Some(self.copies[to]);
        if to != at {
            // It takes the focus in the next pass, when it is the row in front, and by then egui no
            // longer says that it gained it.
            let to = self.copies[to];
            self.ui.memory_mut(|memory| memory.request_focus(to));
            if let Some(row) = self.ui.ctx().read_response(to) {
                row.scroll_to_me(None);
            }
            self.ui.ctx().request_repaint();
        }
    }
}

/// Where the row that the Tab key stops at is kept, with the node it belongs to.
fn front_slot(ui: &Ui) -> Id {
    ui.scope_id().with("row-in-front")
}

/// An area that copies, between its surface and its tooltip.
pub(super) struct Copying {
    pub response: Response,
    /// It says so in place of its value.
    pub done: bool,
    /// The last line of its tooltip.
    pub tip: &'static str,
}
