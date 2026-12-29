//! "Unload … from memory?": which tabs close with it. It covers the window until it is answered,
//! and follows the tabs and the memory meanwhile.
use super::{name_of, tabs_of, MemoryState};
use crate::ui::{
    list::List,
    press::{clicked, DOUBLE_CLICK},
    prose::{text, wrapped},
    theme,
    widgets::{self, bold, regular, Button, Look},
    Action, Shell,
};
use egui::{
    vec2, Align, Align2, Area, Event, Frame, Id, Key, Modal, Modifiers, Order, Rect, Role, Sense,
    Ui, Vec2, WidgetInfo,
};
use std::time::Duration;

const WIDTH: f32 = 440.0;
const PAD: f32 = 24.0;
/// From the top to the list of tabs, and from there to the bottom.
const ABOVE: f32 = 142.0;
const BELOW: f32 = 88.0;
const LIST: List = List {
    row: 40.0,
    gap: 0.0,
    top: 4.0,
    bottom: 4.0,
    side: 0.0,
};
/// More tabs scroll; the half row at the end tells of them.
const ROWS: usize = 4;
const MORE: f32 = 184.0;

const CANCEL: f32 = 94.0;
const BUTTON: f32 = 40.0;
/// Between the buttons.
const GAP: f32 = 10.0;
/// The side of the square around a click in which another one belongs to it.
const SECOND_PRESS: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Cancel,
    Unload,
}

struct Facts {
    project: String,
    name: String,
    amount: String,
    /// The name of each tab, and its page once that is known.
    tabs: Vec<(String, Option<String>)>,
}

/// Comes first in a pass and leaves no key to what is below. True while the clicks are its.
pub fn show(ui: &Ui, shell: &mut Shell<'_>, actions: &mut Vec<Action>) -> bool {
    let Some(asked) = &shell.state.memory.question else {
        return second_press(ui, &mut shell.state.memory);
    };
    let Some(facts) = facts(shell, &asked.project) else {
        // The project left, or its last tab: there is nothing to ask any more.
        shell.state.memory.question = None;
        return false;
    };
    let answer = modal(ui, &facts, shell);
    ui.input_mut(|input| {
        input.events.clear();
        // These two answer it. While one is held, egui has to know that it only repeats itself.
        let answers = |key: &Key| matches!(key, Key::Enter | Key::Space);
        input.keys_down.retain(answers);
    });
    if let Some(answer) = answer {
        let memory = &mut shell.state.memory;
        memory.answered = ui.input(|input| {
            let click = input.pointer.primary_clicked();
            let at = input.pointer.interact_pos().filter(|_| click)?;
            Some((at, input.time))
        });
        let asked = memory.question.take().filter(|asked| asked.keyboard);
        match answer {
            Answer::Unload => actions.push(Action::Unload(facts.project)),
            Answer::Cancel => memory.back = asked.map(|asked| asked.from),
        }
        ui.ctx().request_repaint();
    }
    true
}

/// Keeps the second press of a double click on an answer from what is there now. True when it
/// came.
fn second_press(ui: &Ui, memory: &mut MemoryState) -> bool {
    let Some((at, since)) = memory.answered else {
        return false;
    };
    let left = since + DOUBLE_CLICK - ui.input(|input| input.time);
    if left <= 0.0 {
        memory.answered = None;
        return false;
    }
    // Then the place is free again, also for a pointer that did not move.
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(left));
    let place = Rect::from_center_size(at, Vec2::splat(SECOND_PRESS));
    let cover = Area::new(Id::unique("unload-answered"))
        .order(Order::Foreground)
        .fixed_pos(place.min)
        .constrain(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            ui.allocate_exact_size(place.size(), Sense::CLICK | Sense::DRAG)
        });
    cover.inner.1.clicked()
}

fn facts(shell: &Shell<'_>, project: &str) -> Option<Facts> {
    let mut residents = shell.memory?.projects.iter();
    let resident = residents.find(|resident| resident.project == project)?;
    let tabs: Vec<_> = tabs_of(shell.tabs, project)
        .map(|tab| {
            let page = tab.page().map(|page| page.name.clone());
            (tab.name().to_owned(), page)
        })
        .collect();
    (!tabs.is_empty()).then(|| Facts {
        name: name_of(shell, project).to_owned(),
        project: project.to_owned(),
        amount: resident.amount.to_string(),
        tabs,
    })
}

fn modal(ui: &Ui, facts: &Facts, shell: &mut Shell<'_>) -> Option<Answer> {
    let list = match facts.tabs.len() {
        count if count > ROWS => MORE,
        count => LIST.height(count),
    };
    let size = vec2(WIDTH, ABOVE + list + BELOW);
    let window = ui.ctx().content_rect();
    let at = ((window.size() - size) / 2.0).max(Vec2::ZERO).round();
    let area = Modal::default_area(Id::unique("unload"))
        .anchor(Align2::LEFT_TOP, at)
        .accessible_name(format!("Unload {} from memory?", facts.name));
    let modal = Modal::new(Id::unique("unload"))
        .area(area)
        .frame(Frame::NONE)
        .backdrop_color(theme::scrim());
    let escape = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let shown = modal.show(ui.ctx(), |ui| {
        let (card, _) = ui.allocate_exact_size(size, Sense::hover());
        widgets::card(ui.painter(), card);
        content(ui, card, list, facts, shell)
    });
    let beside = shown.backdrop_response.clicked() && !shell.state.memory.changed.is_fresh(ui);
    let cancelled = escape || beside;
    shown.inner.or(cancelled.then_some(Answer::Cancel))
}

fn content(
    ui: &mut Ui,
    card: Rect,
    list: f32,
    facts: &Facts,
    shell: &mut Shell<'_>,
) -> Option<Answer> {
    let at = |top: f32, height: f32| {
        let size = vec2(WIDTH - 2.0 * PAD, height);
        Rect::from_min_size(card.min + vec2(PAD, top), size)
    };
    title(ui, at(24.0, 24.0), &facts.name);
    let count = facts.tabs.len();
    let tabs = match count {
        1 => "tab".to_owned(),
        _ => format!("{count} tabs"),
    };
    let what = format!(
        "This closes its {tabs} and frees {}. Nothing is lost: every change is saved, and opening \
         the project loads it back.",
        facts.amount
    );
    let galley = wrapped(
        ui,
        &what,
        &regular(theme::TEXT, theme::MUTED),
        WIDTH - 2.0 * PAD,
        2,
    );
    text(ui, at(56.0, 40.0), galley);
    let will = match count {
        1 => "1 tab will close".to_owned(),
        _ => format!("{tabs} will close"),
    };
    let style = bold(theme::SMALL, theme::MUTED);
    widgets::label(ui.painter(), at(116.0, 18.0), Align::Min, &will, &style);
    rows(ui, at(ABOVE, list), facts);
    buttons(ui, at(ABOVE + list + PAD, BUTTON), &tabs, shell)
}

/// On one line, whatever the project is called: only the name is cut.
fn title(ui: &Ui, rect: Rect, name: &str) {
    let painter = ui.painter();
    let style = bold(17.0, theme::INK);
    let put = |rect, text: &str| widgets::label(painter, rect, Align::Min, text, &style);
    let (before, after) = ("Unload ", " from memory?");
    let whole = format!("{before}{name}{after}");
    let side = |text: &str| widgets::width(painter, text, &style);
    if side(&whole) <= rect.width() {
        put(rect, &whole);
        return;
    }
    let left = rect.left() + side(before);
    let right = rect.right() - side(after) - 1.0;
    put(rect, before);
    let name = put(rect.with_min_x(left).with_max_x(right), name);
    put(rect.with_min_x(name.right()), after);
}

fn rows(ui: &mut Ui, rect: Rect, facts: &Facts) {
    ui.painter().rect_filled(rect, 10.0, theme::QUIET);
    let track = rect.shrink(4.0);
    let steps = ui.input(|input| {
        let pressed = |key| f32::from(u8::from(input.key_pressed(key)));
        pressed(Key::ArrowUp) - pressed(Key::ArrowDown)
    });
    let count = facts.tabs.len();
    LIST.show_few(ui, (rect, track), "tabs", count, |ui, index, row| {
        // No key gets into the list, since it has no controls: the arrows move it.
        if index == 0 && steps != 0.0 {
            ui.scroll_with_delta(vec2(0.0, steps * LIST.row));
        }
        tab(ui, row, index, &facts.project, &facts.tabs[index]);
    });
}

/// Badge, the tab's name and its page.
fn tab(ui: &Ui, row: Rect, index: usize, project: &str, tab: &(String, Option<String>)) {
    let (name, page) = (tab.0.as_str(), tab.1.as_deref().unwrap_or_default());
    let told = [name, page].join(" ").trim_end().to_owned();
    ui.interact(row, ui.scope_id().with(("tab", index)), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &told));
    let badge = Rect::from_min_size(row.min + vec2(12.0, 10.0), vec2(20.0, 20.0));
    widgets::project_badge(ui.painter(), badge, project);
    let line = Rect::from_min_max(
        badge.min + vec2(30.0, 0.0),
        egui::pos2(row.right() - 16.0, badge.bottom()),
    );
    let (strong, plain) = (
        bold(theme::TEXT, theme::INK),
        regular(theme::TEXT, theme::INK),
    );
    // A long name leaves the page a part of the row.
    let page_side = widgets::width(ui.painter(), page, &plain) + 1.0;
    let most = line.width() - GAP - page_side.min(line.width() * 0.4);
    let name = line.with_max_x(line.left() + most);
    let name = widgets::label(ui.painter(), name, Align::Min, tab.0.as_str(), &strong);
    let page_at = line.with_min_x(name.right() + GAP);
    widgets::label(ui.painter(), page_at, Align::Min, page, &plain);
}

fn buttons(ui: &mut Ui, row: Rect, tabs: &str, shell: &mut Shell<'_>) -> Option<Answer> {
    let asked = shell.state.memory.question.as_mut()?;
    asked.keyboard |= ui.input(|input| {
        let key = |event: &Event| matches!(event, Event::Key { pressed: true, .. });
        input.events.iter().any(key)
    });
    let text = format!("Close {tabs} and unload");
    let style = bold(theme::TEXT, theme::INK);
    let side = (widgets::width(ui.painter(), &text, &style) + 44.0).ceil();
    let unload = row.with_min_x(row.right() - side.max(182.0));
    let right = unload.left() - GAP;
    let cancel = row.with_min_x(right - CANCEL).with_max_x(right);

    let mut button = Button::new("Cancel", Look::Outlined);
    button.ring = asked.keyboard;
    let cancel = button.show(ui, cancel);
    if asked.fresh {
        cancel.request_focus();
        // Invisible controls do not keep the focus.
        asked.fresh = ui.is_sizing_pass();
    }
    let mut button = Button::new(&text, Look::Danger);
    // A tab may close meanwhile.
    button.id = Some("unload");
    let unload = button.show(ui, unload);
    if clicked(ui, &cancel) {
        Some(Answer::Cancel)
    } else {
        clicked(ui, &unload).then_some(Answer::Unload)
    }
}
