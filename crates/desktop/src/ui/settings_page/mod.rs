//! The settings page, between the top bar and the status bar. It edits a copy; nothing changes
//! until Apply, and a failed Apply leaves what runs as it is. Only the "Agents" card acts at once.
//!
//! `form` holds the copy, `connection`, `agents`, `database` and `startup` are the cards, `footer` has
//! Cancel and Apply, `parts` what the cards share, and `secrets` forgets typed passwords.
use super::{theme, widgets::bold, Action, Shell};
use egui::{pos2, text::LayoutJob, vec2, Align, Rect, ScrollArea, Sense, Ui};

mod agents;
#[cfg(test)]
mod agents_tests;
mod connection;
mod database;
mod footer;
mod form;
mod parts;
mod secrets;
mod startup;
#[cfg(test)]
mod tests;

pub use form::{Section, SettingsForm};

const COLUMN: f32 = 832.0;
/// Below this the page would cut its buttons; the window is never that narrow.
const COLUMN_MIN: f32 = 560.0;
const SIDE: f32 = 24.0;
const TOP: f32 = 30.0;
const HEADING: f32 = 38.0;
const GAP: f32 = 18.0;

pub(super) fn show(ui: &mut Ui, page: Rect, shell: &mut Shell<'_>, actions: &mut Vec<Action>) {
    let Some(mut form) = shell.state.settings.take() else {
        return;
    };
    let width = (page.width() - 2.0 * SIDE).clamp(COLUMN_MIN, COLUMN);
    let left = (page.center().x - width / 2.0).max(page.left()).round();
    let viewport = Rect::from_min_max(page.min, page.max - vec2(0.0, footer::HEIGHT));
    let mut view = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("settings")
            .max_rect(viewport),
    );
    if form.is_applying() {
        // What was sent must not change any more; it keeps its look, as this is mostly short.
        view.visuals_mut().disabled_alpha = 1.0;
        view.disable();
    }
    let scroll = ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(&mut view, |ui| {
            // The shadow of the last card may reach under the footer; targets of a scroll may
            // not, so the area gets its own clip back.
            let clip = ui.clip_rect();
            ui.set_clip_rect(page);
            let top = ui.cursor().top();
            let bottom = cards(ui, pos2(left, top), width, &mut form, shell, actions);
            show_focused(ui, viewport);
            ui.set_clip_rect(clip);
            let height = bottom - top;
            let rest = if height > viewport.height() { GAP } else { 0.0 };
            let size = vec2(page.width(), height + rest);
            ui.expand_to_include_rect(Rect::from_min_size(pos2(page.left(), top), size));
        });
    let content = page.top() + scroll.content_size.y;
    let close = footer::show(
        ui,
        footer::place(page, content, left, width),
        &mut form,
        shell,
        actions,
    );
    if !close {
        shell.state.settings = Some(form);
    }
}

/// The heading and the cards from `at` down. Returns where they end.
fn cards(
    ui: &mut Ui,
    at: egui::Pos2,
    width: f32,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) -> f32 {
    use crate::settings::Mode;
    let heading = Rect::from_min_size(at + vec2(0.0, TOP), vec2(width, HEADING));
    let style = bold(28.0, theme::INK).spacing(-0.6);
    let title = LayoutJob::single_section("Settings".into(), style.format());
    parts::text(ui, heading, ui.painter().layout_job(title));
    if form.scroll == Some(Section::Connection) {
        form.scroll = None;
        let top = Rect::from_min_size(at, vec2(width, 1.0));
        ui.scroll_to_rect(top, Some(Align::Min));
    }
    let below = |card: Rect| card.left_bottom() + vec2(0.0, GAP);
    let mut card = connection::show(ui, below(heading), width, form, shell, actions);
    card = agents::show(ui, below(card), width, form, shell, actions);
    if form.settings.mode == Mode::Local {
        card = database::show(ui, below(card), width, form, shell, actions);
    }
    startup::show(ui, below(card), width, form).bottom()
}

/// Brings a control into view when the keyboard moves the focus to it.
fn show_focused(ui: &Ui, viewport: Rect) {
    let focused = ui.memory(|memory| memory.focused());
    let response = focused.and_then(|id| ui.ctx().read_response(id));
    if let Some(response) = response.filter(|response| response.gained_focus()) {
        let inside = response.layer_id == ui.layer_id() && response.sense != Sense::hover();
        if inside && !viewport.contains_rect(response.rect) {
            ui.scroll_to_rect(response.rect.expand(GAP), None);
        }
    }
}
