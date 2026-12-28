//! Cancel and Apply, with what Apply is about to do or why it failed. They stand below the last
//! card, or on a bar at the bottom of the page when the cards do not fit.
use super::{
    form::SettingsForm,
    parts::{connect_buttons, connect_width, take_right, text, wrapped},
};
use crate::ui::{
    press::Change,
    theme,
    widgets::{self, bold, regular, Button, Look},
    Action, Shell,
};
use egui::{pos2, vec2, Event, Key, Popup, Rect, Sense, Ui};

const ROW: f32 = 42.0;
const MARGIN: f32 = 16.0;
/// The bar at the bottom of the page.
pub const HEIGHT: f32 = MARGIN + ROW + MARGIN;

pub struct Place {
    row: Rect,
    /// The bar behind the row while cards scroll under it.
    bar: Option<Rect>,
}

/// `content`: where the cards would end without scrolling.
pub fn place(page: Rect, content: f32, left: f32, width: f32) -> Place {
    let bar = Rect::from_min_max(pos2(page.left(), page.bottom() - HEIGHT), page.max);
    let top = (content + super::GAP).min(bar.top() + MARGIN);
    Place {
        row: Rect::from_min_size(pos2(left, top), vec2(width, ROW)),
        bar: (content > bar.top()).then_some(bar),
    }
}

/// Returns true when the page closes.
pub fn show(
    ui: &mut Ui,
    place: Place,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) -> bool {
    if let Some(bar) = place.bar {
        // Also keeps the pointer from the cards below.
        let id = ui.scope_id().with("settings-bar");
        ui.interact(bar, id, Sense::CLICK | Sense::DRAG);
        ui.painter().rect_filled(bar, 0.0, theme::BOARD);
        widgets::line(ui.painter(), bar.min, bar.width());
    }
    // An edit withdraws the question, so this comes before the buttons.
    let note = form.note(shell.settings, shell.tabs.len());
    let (applying, confirming) = (form.is_applying(), form.is_confirming());
    let mut row = place.row.shrink2(vec2(0.0, 1.0));

    let label = if confirming {
        "Close tabs and apply"
    } else {
        "Apply changes"
    };
    let wide = widgets::width(ui.painter(), label, &bold(theme::TEXT, theme::INK)) + 32.0;
    let apply = take_right(&mut row, wide.ceil().max(142.0), 10.0);
    let cancel = take_right(&mut row, 94.0, 16.0);
    // The question changes what both buttons do: the press that raised or withdrew it is no
    // answer to what stands there now, neither as a double click nor as a key that is held.
    let turned = form.turned;
    let mut button = Button::new(
        if confirming { "Keep tabs" } else { "Cancel" },
        Look::Outlined,
    );
    button.id = Some("cancel");
    button.enabled = !applying;
    // An open popover takes the key for itself.
    let free = !applying && !Popup::is_any_open(ui);
    let escape = free && ui.input(|input| input.events.iter().any(is_escape));
    let mut close = false;
    let button = button.show(ui, cancel);
    if turned.clicked(ui, &button) || escape {
        close = !confirming;
        if confirming {
            form.keep_tabs();
            form.turned = Change::now(ui);
        }
    }
    let mut button = Button::new(label, Look::Primary);
    button.id = Some("apply");
    button.enabled = !applying;
    let button = button.show(ui, apply);
    if turned.clicked(ui, &button) {
        submit(ui, form, shell, actions);
    }

    if let Some(failure) = &form.error {
        let (message, servers) = (failure.text.clone(), failure.servers.clone());
        let room = row.width() - connect_width(ui, &servers);
        let galley = wrapped(ui, &message, &bold(theme::TEXT, theme::DANGER), room, 2);
        let chosen = connect_buttons(ui, &mut row, &servers);
        text(ui, row, galley);
        if let Some(port) = chosen {
            connect(ui, form, port, shell, actions);
        }
    } else {
        if applying {
            let center = pos2(row.left() + 8.0, row.center().y);
            let spinner = Rect::from_center_size(center, vec2(16.0, 16.0));
            egui::Spinner::new()
                .color(theme::MUTED)
                .paint_at(ui, spinner);
            row.min.x += 26.0;
        }
        let style = if confirming {
            bold(theme::TEXT, theme::INK)
        } else {
            regular(theme::TEXT, theme::MUTED)
        };
        let galley = wrapped(ui, &note, &style, row.width(), 2);
        text(ui, row, galley);
    }
    close
}

/// Escape went down. While it is held it only repeats itself.
fn is_escape(event: &Event) -> bool {
    matches!(
        event,
        Event::Key {
            key: Key::Escape,
            pressed: true,
            repeat: false,
            ..
        }
    )
}

fn submit(ui: &Ui, form: &mut SettingsForm, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    if let Some(sent) = form.submit(shell.settings, shell.tabs.len()) {
        actions.push(Action::Apply {
            draft: sent.draft,
            login: sent.login,
        });
    } else if form.is_confirming() {
        form.turned = Change::now(ui);
    }
}

/// "Connect to it": the FAgent server on this loopback port, applied at once unless tabs would
/// close.
pub fn connect(
    ui: &Ui,
    form: &mut SettingsForm,
    port: u16,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    form.point_at(port);
    submit(ui, form, shell, actions);
}
