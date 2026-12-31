//! The "Agents" card: FAgent in Claude Code and Codex. Unlike the rest of the page it has nothing
//! to do with Apply: it works with the settings that run, and a press changes the agent's own
//! config file at once.
use super::{
    form::{Section, SettingsForm},
    parts::{button_width, note, take_right, text, wrapped, Card, CONTROL, GAP, INDENT, PAD},
};
use crate::{
    agents::{Agent, Place, Press, Reach, Row, Step},
    paths::abbreviate,
    settings::Mode,
    ui::{
        icons::Icon,
        press::{self, Change},
        prose::LINE,
        theme,
        widgets::{self, bold, regular, Button, Look},
        Action, Pick, Shell,
    },
};
use egui::{pos2, vec2, Align, Pos2, Rect, Response, Ui};
use std::collections::HashMap;

mod offer;

use offer::{address_line, buttons, offer, said, state, Does, Offer, Tone, View, DOUBT};

/// How long "Copied" stands on a button, in seconds.
const COPIED: f64 = 1.5;
/// The line with an agent's name.
const TITLE: f32 = 38.0;
/// A folder's state and the line below it.
const ROW: f32 = 44.0;
/// Left of the text beside a dot or a spinner.
const DOT: f32 = 18.0;

/// What the card keeps from one pass to the next.
#[derive(Default)]
pub struct Presses {
    /// What the buttons of a folder did, and when that last changed.
    offered: HashMap<Place, (Offer, Change)>,
    /// What was copied, and when, in egui's time.
    copied: Option<(Place, f64)>,
    /// The folder whose button the keyboard is on, or was on when its work began.
    focused: Option<(Place, bool)>,
}

pub fn show(
    ui: &mut Ui,
    at: Pos2,
    width: f32,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) -> Rect {
    let mut card = Card::new(ui, at, width);
    let agents = shell.agents;
    let mut header = card.header(ui, Icon::Link, "Agents", 60.0);
    if let Some(reason) = agents.unavailable_reason() {
        card.rule(ui);
        card.space(16.0);
        note(ui, &mut card, reason);
        card.space(18.0);
        return card.end(ui);
    }
    let check = "Check again";
    let button = take_right(&mut header, button_width(ui, check), GAP);
    let mut again = Button::new(check, Look::Quiet);
    again.name = Some("Check the agents again");
    again.enabled = !agents.is_looking();
    if again.show(ui, middle(button)).clicked() {
        actions.push(Action::Agents(Press::Check));
    }
    card.rule(ui);
    card.space(16.0);
    let reach = Reach::of(shell.settings, shell.status);
    let look = View {
        agents,
        reach: &reach,
        is_local: shell.settings.mode == Mode::Local,
        is_moving: form.moves_address(shell.settings),
    };
    note(
        ui,
        &mut card,
        "These buttons change the agent’s own settings at once, without Apply; Cancel does not \
         undo it.",
    );
    let (address, is_blocked) = address_line(&look);
    let ink = if is_blocked { theme::INK } else { theme::MUTED };
    let address = wrapped(
        ui,
        &address,
        &regular(theme::TEXT, ink),
        width - INDENT - PAD,
        2,
    );
    let line = card.inner(INDENT, address.size().y);
    text(ui, line, address);
    let Some(seen) = agents.seen() else {
        card.space(14.0);
        message(
            ui,
            &mut card,
            "Looking for Claude Code and Codex…",
            Tone::Busy,
        );
        card.space(18.0);
        return card.end(ui);
    };
    if !seen.is_sure {
        card.space(12.0);
        message(ui, &mut card, DOUBT, Tone::Doubt);
    }
    for agent in Agent::ALL {
        card.space(12.0);
        let line = card.inner(INDENT, 1.0);
        widgets::line(ui.painter(), line.min, line.width());
        card.space(8.0);
        let has_program = seen.programs.contains(&agent);
        let rows = seen.rows.iter().filter(|row| row.place.agent == agent);
        // The buttons of both, and of every folder, have the same names inside.
        ui.push_id(agent, |ui| {
            title(ui, &mut card, agent, has_program, shell, actions);
            for (index, row) in rows.enumerate() {
                ui.push_id(index, |ui| {
                    folder(ui, &mut card, row, has_program, &look, form, actions);
                });
            }
        });
    }
    card.space(16.0);
    let card = card.end(ui);
    if form.scroll == Some(Section::Agents) {
        form.scroll = None;
        ui.scroll_to_rect(card, Some(Align::Min));
    }
    card
}

/// The agent's name, and where else to look for it.
fn title(
    ui: &mut Ui,
    card: &mut Card,
    agent: Agent,
    has_program: bool,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let mut row = card.inner(INDENT, TITLE);
    let is_chosen = shell.settings.agents.of(agent).program.is_some();
    let folder = ("Other folder…", "config folder", Pick::AgentFolder(agent));
    let program = ("Choose program…", "program", Pick::AgentProgram(agent));
    let program = (is_chosen || !has_program).then_some(program);
    // Placed from the right, reached from the left.
    let picks: Vec<_> = [Some(folder), program]
        .into_iter()
        .flatten()
        .map(|pick| (take_right(&mut row, button_width(ui, pick.0), GAP), pick))
        .collect();
    for (rect, (label, what, pick)) in picks.into_iter().rev() {
        let name = format!("Choose another {what} for {}…", agent.name());
        let mut button = Button::new(label, Look::Outlined);
        button.name = Some(&name);
        let mut button = button.show(ui, middle(rect));
        if cfg!(target_os = "macos") {
            // Most of these folders are hidden, and the dialog cannot be told to show them.
            button = button.on_hover_text("Cmd + Shift + . shows hidden folders in the dialog");
        }
        if button.clicked() {
            actions.push(Action::Pick(pick));
        }
    }
    let name = wrapped(
        ui,
        agent.name(),
        &bold(theme::LARGE, theme::INK),
        row.width(),
        1,
    );
    text(ui, row, name);
}

fn folder(
    ui: &mut Ui,
    card: &mut Card,
    row: &Row,
    has_program: bool,
    look: &View<'_>,
    form: &mut SettingsForm,
    actions: &mut Vec<Action>,
) {
    let step = look.agents.step(&row.place);
    let offer = offer(row, has_program, look.reach, step);
    let change = turned(ui, &mut form.agents, &row.place, offer);
    let file = abbreviate(&row.file, look.agents.home());
    card.space(4.0);
    let mut line = card.inner(INDENT, ROW);
    let who = match row.is_added {
        true => format!("{}, {file}", row.place.agent.name()),
        false => row.place.agent.name().to_owned(),
    };
    let close = row.is_added.then(|| take_right(&mut line, 28.0, GAP - 4.0));
    let is_busy = matches!(step, Some(Step::Working(_)));
    // Placed from the right, reached from the left.
    let mut specs: Vec<_> = buttons(offer, look, row)
        .into_iter()
        .map(|spec| {
            let width = button_width(ui, spec.label);
            (take_right(&mut line, width, GAP - 4.0), spec)
        })
        .collect();
    specs.reverse();
    let mut shown = Vec::new();
    for (rect, spec) in specs {
        let is_copied = matches!(spec.does, Does::Copy(_)) && copied(ui, &form.agents, &row.place);
        let label = if is_copied { "Copied" } else { spec.label };
        let name = format!("{}: {who}", spec.label);
        let mut button = Button::new(label, spec.look);
        button.id = Some(spec.id);
        button.name = Some(&name);
        button.enabled = spec.is_enabled && !is_busy;
        let button = button.show(ui, middle(rect));
        // An answer can come within a double click, and put another button under the pointer.
        let is_pressed = press::clicked(ui, &button) && !change.is_fresh(ui);
        shown.push(button);
        match spec.does {
            _ if !is_pressed => {}
            Does::Press(press) => actions.push(Action::Agents(press)),
            Does::Copy(copy) => {
                let now = ui.input(|input| input.time);
                form.agents.copied = Some((row.place.clone(), now));
                actions.push(Action::Copy(copy));
            }
        }
    }
    keep_focus(ui, &mut form.agents, &row.place, &shown, is_busy);
    if let Some(rect) = close {
        let rect = Rect::from_center_size(rect.center(), vec2(28.0, 28.0));
        let name = format!("Take off this list: {who}");
        let close = widgets::icon_button(ui, rect, Icon::Close, 16.0, &name);
        if press::clicked(ui, &close) && !is_busy {
            actions.push(Action::Agents(Press::Forget(row.place.clone())));
        }
    }
    let (state, color) = state(row, has_program, look.reach.address());
    let center = pos2(line.left() + 4.0, line.top() + 11.0);
    ui.painter().circle_filled(center, 4.0, color);
    let line = line.with_min_x(line.left() + DOT);
    let (upper, lower) = line.split_top_bottom_at_y(line.top() + 22.0);
    let title = wrapped(ui, state, &bold(theme::TEXT, theme::INK), line.width(), 1);
    text(ui, upper, title);
    let detail = match &row.entry {
        Ok(Some(entry)) => format!("{} · {file}", entry.shown),
        Ok(None) | Err(_) => file.clone(),
    };
    let style = regular(theme::SMALL, theme::MUTED);
    text(ui, lower, wrapped(ui, &detail, &style, line.width(), 1));
    if let Some((said, tone)) = said(row, offer, has_program, step, &file) {
        card.space(2.0);
        message(ui, card, &said, tone);
        card.space(4.0);
    }
}

/// When the buttons of a folder last became others.
fn turned(ui: &Ui, presses: &mut Presses, place: &Place, offer: Offer) -> Change {
    match presses.offered.get(place) {
        Some((last, change)) if *last == offer => *change,
        last => {
            let change = match last {
                Some(_) => Change::now(ui),
                // The card has just opened.
                None => Change::default(),
            };
            presses.offered.insert(place.clone(), (offer, change));
            change
        }
    }
}

/// egui takes the focus from a button that cannot be used. When the work is done, the button at
/// the right gets it back, unless the user went elsewhere.
fn keep_focus(ui: &Ui, presses: &mut Presses, place: &Place, buttons: &[Response], is_busy: bool) {
    if buttons.iter().any(Response::has_focus) {
        presses.focused = Some((place.clone(), false));
        return;
    }
    let Some((focused, was_busy)) = &mut presses.focused else {
        return;
    };
    if focused != place {
        return;
    }
    if is_busy {
        *was_busy = true;
        return;
    }
    let is_free = ui.memory(|memory| memory.focused()).is_none();
    if let Some(right) = buttons.last().filter(|_| *was_busy && is_free) {
        right.request_focus();
    }
    presses.focused = None;
}

/// A few lines below a folder's state, level with it.
fn message(ui: &mut Ui, card: &mut Card, said: &str, tone: Tone) {
    let width = card.inner(INDENT, 0.0).width() - DOT;
    let color = match tone {
        Tone::Plain => theme::ICON,
        Tone::Busy => theme::MUTED,
        Tone::Bad => theme::DANGER,
        Tone::Doubt => theme::INK,
    };
    let galley = wrapped(ui, said, &regular(theme::TEXT, color), width, 6);
    let row = card.inner(INDENT, galley.size().y);
    if tone == Tone::Busy {
        let center = pos2(row.left() + 4.0, row.center().y);
        let spinner = Rect::from_center_size(center, vec2(12.0, 12.0));
        egui::Spinner::new()
            .color(theme::MUTED)
            .paint_at(ui, spinner);
    }
    if tone == Tone::Doubt {
        let center = pos2(row.left() + 4.0, row.top() + LINE / 2.0);
        ui.painter().circle_filled(center, 4.0, theme::WARN);
    }
    text(ui, row.with_min_x(row.left() + DOT), galley);
}

/// "Copied" still stands there; it goes by itself.
fn copied(ui: &Ui, presses: &Presses, place: &Place) -> bool {
    let now = ui.input(|input| input.time);
    let since = presses
        .copied
        .as_ref()
        .filter(|(copied, _)| copied == place);
    let is_fresh = since.is_some_and(|(_, at)| now - at < COPIED);
    if is_fresh {
        let rest = std::time::Duration::from_secs_f64(COPIED);
        ui.ctx().request_repaint_after(rest);
    }
    is_fresh
}

/// The place of a button in a row that may be higher.
fn middle(row: Rect) -> Rect {
    Rect::from_center_size(row.center(), vec2(row.width(), CONTROL.min(34.0)))
}
