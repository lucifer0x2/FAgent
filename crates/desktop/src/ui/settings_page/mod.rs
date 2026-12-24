//! The settings page, between the top bar and the status bar. It edits a copy; nothing changes
//! until Apply, and a failed Apply leaves what runs as it is.
//!
//! `form` holds the copy, `connection`, `database` and `startup` are the cards, `footer` has
//! Cancel and Apply, and `parts` what the cards share.
use super::{theme, widgets::bold, Action, Shell};
use egui::{
    pos2,
    text::{LayoutJob, LayoutSection},
    vec2, Align, Galley, Rect, ScrollArea, Sense, Ui,
};
use std::sync::Arc;

mod connection;
mod database;
mod footer;
mod form;
mod parts;
mod startup;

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
    parts::text(ui, heading, title(ui));
    if form.scroll == Some(Section::Connection) {
        form.scroll = None;
        let top = Rect::from_min_size(at, vec2(width, 1.0));
        ui.scroll_to_rect(top, Some(Align::Min));
    }
    let below = |card: Rect| card.left_bottom() + vec2(0.0, GAP);
    let mut card = connection::show(ui, below(heading), width, form, shell, actions);
    if form.settings.mode == Mode::Local {
        card = database::show(ui, below(card), width, form, shell, actions);
    }
    startup::show(ui, below(card), width, form).bottom()
}

/// "Settings" without the font's `tti` ligature, which the design's letter spacing turns off.
fn title(ui: &Ui) -> Arc<Galley> {
    let format = bold(28.0, theme::INK).spacing(-0.6).format();
    let mut job = LayoutJob::single_section("Settings".into(), format.clone());
    // Glyphs join only within one section.
    job.sections = [0..3, 3..4, 4..8]
        .map(|range| LayoutSection {
            leading_space: 0.0,
            byte_range: range.start.into()..range.end.into(),
            format: format.clone(),
        })
        .into();
    ui.painter().layout_job(job)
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
