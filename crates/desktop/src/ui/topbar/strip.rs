//! The open projects: tabs of one width, in a strip that scrolls sideways when they do not fit,
//! and `+` for another project.
use super::{press::pressed, PILL};
use crate::{
    scroll,
    tab::Tab,
    ui::{
        icons::Icon,
        theme,
        widgets::{bar, bold, hit, icon, icon_button, label, project_badge, regular, width},
        Action, Shell,
    },
};
use egui::{
    pos2, scroll_area::ScrollBarVisibility, style::ScrollFadeStyle, vec2, Align, Rect, Role,
    ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetInfo,
};

/// Tabs do not shrink to make room for more of them, so after a close the next one is where the
/// closed one was.
const TAB: f32 = 196.0;
/// The width in the narrowest windows, where the name still has its first letters.
const TAB_MIN: f32 = 140.0;
const GAP: f32 = 9.0;
/// The right end of a tab, which closes it.
const CLOSE: f32 = 36.0;
/// Where the strip goes on, it fades into the bar.
const FADE: f32 = 24.0;
/// What stays free on both sides of a tab that is brought into view: enough of its neighbors,
/// a close button or a badge, to see that there are more.
const PEEK: f32 = 40.0;
/// The divider and `+` stay visible after the tabs.
const TAIL: f32 = 58.0;

/// What the strip knows from the last pass.
#[derive(Clone, Default)]
struct Memory {
    /// The project in front, its place, and the width the tabs had.
    front: Option<String>,
    index: usize,
    room: f32,
    /// A part of the tab in front was in view.
    visible: bool,
    /// The user has not scrolled since the tab in front was brought into view.
    follow: bool,
    /// The tab in front has to come into view.
    reveal: bool,
    /// The pointer closed a tab: how many remain, and where the strip is scrolled to then.
    closing: Option<(usize, f32)>,
    /// Nothing moves under the pointer after that until it leaves the strip.
    held: bool,
    /// Empty space after the last tab that this takes.
    slack: f32,
}

pub fn show(ui: &mut Ui, strip: Rect, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    let count = shell.tabs.len();
    if count == 0 {
        return;
    }
    let id = ui.scope_id().with("tab-strip");
    scroll::mark(ui, strip, id);
    let mut memory: Memory = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let room = (strip.width() - TAIL).floor().max(CLOSE);
    let side = (room - 2.0 * PEEK).clamp(TAB_MIN, TAB).min(room);
    let total = count as f32 * (side + GAP) - GAP;
    let over = ui.rect_contains_pointer(strip);
    let page = shell.state.settings.is_some();
    let front = shell.active.filter(|index| !page && *index < count);
    memory.turn_to(front.map(|index| (index, &shell.tabs[index])), room);
    if over && ui.input(|input| input.smooth_scroll_delta()) != Vec2::ZERO {
        (memory.follow, memory.reveal) = (false, false);
    }
    let jump = memory.settle(ui, over, count, room - total);

    let content = total + memory.slack;
    let shown = Rect::from_min_size(strip.min, vec2(content.min(room), strip.height()));
    let mut child = ui.new_child(UiBuilder::new().id_salt("tabs").max_rect(shown));
    child.set_clip_rect(shown.intersect(ui.clip_rect()));
    let style = child.style_mut();
    // A wheel or two fingers up and down scroll the strip too.
    style.always_scroll_the_only_direction = true;
    style.spacing.item_spacing.x = 0.0;
    style.spacing.scroll.fade = ScrollFadeStyle {
        strength: 1.0,
        size: FADE,
    };
    let mut area = ScrollArea::horizontal()
        .id_salt("tab-strip")
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    if let Some(offset) = jump {
        area = area.horizontal_scroll_offset(offset);
    }
    let reveal = !memory.held && std::mem::take(&mut memory.reveal);
    let output = area.show(&mut child, |ui| {
        let (area, _) = ui.allocate_exact_size(vec2(content, strip.height()), Sense::hover());
        let pill = |index: usize| {
            let left = area.left() + index as f32 * (side + GAP);
            Rect::from_min_size(pos2(left, area.top() + 9.0), vec2(side, PILL))
        };
        let tabs = pill(0).union(pill(count - 1));
        // A press between two tabs is a near miss, not a drag of the window.
        ui.interact(tabs, id.with("gaps"), Sense::CLICK | Sense::DRAG);
        let margin = vec2(((shown.width() - side) / 2.0).clamp(0.0, PEEK), 0.0);
        let mut closed = None;
        for (index, tab) in shell.tabs.iter().enumerate() {
            let pill = pill(index);
            let used = project(ui, pill, tab, front == Some(index));
            if used.focused || reveal && front == Some(index) {
                ui.scroll_to_rect(pill.expand2(margin).intersect(tabs), None);
            }
            if used.closed {
                closed = Some(index);
                actions.push(Action::Close(index));
            } else if used.selected {
                actions.push(Action::Select(Some(index)));
            }
        }
        memory.visible = front.is_some_and(|index| pill(index).intersects(shown));
        closed
    });
    if let Some(index) = output.inner {
        let mut offset = output.state.clamped_offset().x;
        if index + 1 == count {
            // No next tab: the one before it comes here.
            offset = (offset - side - GAP).max(0.0);
        }
        memory.closing = Some((count - 1, offset));
    }
    ui.data_mut(|data| data.insert_temp(id, memory));

    if output.state.clamped_offset().x > 0.0 {
        // Tabs go on under the left edge.
        bar(ui.painter(), pos2(shown.left(), strip.top() + 19.0), 20.0);
    }
    let after = shown.right() + GAP;
    bar(ui.painter(), pos2(after, strip.top() + 19.0), 20.0);
    let add = Rect::from_min_size(pos2(after + 11.0, strip.top() + 13.0), vec2(32.0, 32.0));
    let add = icon_button(ui, add, Icon::Add, 18.0, "Open another project");
    if pressed(ui, &add) {
        actions.push(Action::Select(None));
    }
}

impl Memory {
    /// The tab in front has to be in view when it is another one, when a neighbor's closing
    /// moved it, and when the strip's width changed before the user scrolled elsewhere.
    fn turn_to(&mut self, front: Option<(usize, &Tab)>, room: f32) {
        let (index, project) = front.unzip();
        let (index, project) = (index.unwrap_or_default(), project.map(|tab| &tab.project));
        if self.front.as_ref() != project
            || self.index != index && self.visible
            || self.room != room && self.follow
        {
            (self.follow, self.reveal) = (true, project.is_some());
            self.front = project.cloned();
        }
        (self.index, self.room) = (index, room);
    }

    /// Keeps the strip still under a pointer that closed a tab, and closes the space this left
    /// at its end when the pointer goes. `empty` is what the tabs leave free of the strip's
    /// width. Returns where to scroll to.
    fn settle(&mut self, ui: &Ui, over: bool, count: usize, empty: f32) -> Option<f32> {
        self.held &= over;
        let closed = self.closing.take_if(|(left, _)| *left == count);
        if let Some((_, offset)) = closed {
            self.held = over;
            let needed = (offset + empty).max(0.0);
            self.slack = if offset > 0.0 { needed } else { 0.0 };
        } else if self.slack > 0.0 && !self.held {
            let dt = ui.input(|input| input.stable_dt).min(0.1);
            self.slack *= 1.0 - egui::emath::exponential_smooth_factor(0.9, 0.15, dt);
            if self.slack < 0.5 {
                self.slack = 0.0;
            }
            ui.ctx().request_repaint();
        }
        closed.map(|(_, offset)| offset)
    }
}

/// What the user did with a tab.
struct Used {
    selected: bool,
    closed: bool,
    /// The keyboard reached it.
    focused: bool,
}

fn project(ui: &Ui, pill: Rect, tab: &Tab, front: bool) -> Used {
    let response = hit(ui, pill, ("tab", tab.id()), Role::Tab, tab.name());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, front, tab.name()));
    // Before the next control: asking again after it would lead the Tab key back here.
    let selected = pressed(ui, &response);
    let close = Rect::from_min_max(pos2(pill.right() - CLOSE, pill.top()), pill.max);
    let name = format!("Close {}", tab.name());
    let closing = hit(ui, close, ("close", tab.id()), Role::Button, &name);
    let painter = ui.painter();
    if front || response.hovered() || closing.hovered() {
        painter.rect_filled(pill, 10.0, theme::TAB);
    }
    let badge = Rect::from_min_size(pill.min + vec2(11.0, 10.0), vec2(20.0, 20.0));
    project_badge(painter, badge, &tab.project);
    let text = Rect::from_min_max(pill.min + vec2(41.0, 0.0), close.left_bottom());
    let style = if front {
        bold(theme::TEXT, theme::INK)
    } else {
        regular(theme::TEXT, theme::MUTED)
    };
    label(painter, text, Align::Min, tab.name(), &style);
    let cross = pos2(pill.right() - 21.0, pill.center().y);
    if closing.hovered() && closing.contains_pointer() {
        let shade = theme::INK.gamma_multiply(0.08);
        painter.rect_filled(Rect::from_center_size(cross, vec2(24.0, 24.0)), 7.0, shade);
    }
    let color = if front { theme::MUTED } else { theme::FAINT };
    icon(painter, cross, Icon::Close, 14.0, color);

    let used = Used {
        selected,
        closed: pressed(ui, &closing) || response.middle_clicked() || closing.middle_clicked(),
        focused: response.gained_focus() || closing.gained_focus(),
    };
    if width(painter, tab.name(), &style) > text.width() {
        response.on_hover_text(tab.name());
    }
    closing.on_hover_text("Close tab");
    used
}
