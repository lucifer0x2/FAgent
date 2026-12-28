//! The "Startup and session" card.
use super::{
    form::SettingsForm,
    parts::{Card, INDENT},
};
use crate::ui::{
    icons::Icon,
    theme,
    widgets::{self, bold, regular},
};
use egui::{pos2, vec2, Align, Pos2, Rect, Ui};

pub fn show(ui: &mut Ui, at: Pos2, width: f32, form: &mut SettingsForm) -> Rect {
    let mut card = Card::new(ui, at, width);
    card.header(ui, Icon::Settings, "Startup and session", 56.0);
    card.rule(ui);
    let unavailable = form.login_unavailable().map(str::to_owned);
    let row = card.inner(INDENT, 50.0);
    row_switch(
        ui,
        row,
        "Launch FAgent at login",
        &mut form.launch_at_login,
        unavailable.as_deref(),
    );
    let row = card.inner(INDENT, 50.0);
    let restore = &mut form.settings.restore_session;
    row_switch(
        ui,
        row,
        "Restore open tabs and views on launch",
        restore,
        None,
    );
    card.space(11.0);
    card.end(ui)
}

/// `unavailable`: why the switch cannot be used.
fn row_switch(ui: &mut Ui, row: Rect, name: &str, on: &mut bool, unavailable: Option<&str>) {
    let at = pos2(row.right() - 38.0, row.center().y - 11.0);
    ui.add_enabled_ui(unavailable.is_none(), |ui| {
        widgets::switch(ui, at, on, name);
    });
    let mut line = row.with_max_x(at.x - 12.0);
    if let Some(reason) = unavailable {
        // The two lines of the MCP server row, in a lower row.
        let below = Rect::from_min_size(line.min + vec2(0.0, 27.0), vec2(line.width(), 18.0));
        line = Rect::from_min_size(line.min + vec2(0.0, 4.0), vec2(line.width(), 22.0));
        let style = regular(theme::SMALL, theme::MUTED);
        widgets::label(ui.painter(), below, Align::Min, reason, &style);
    }
    let style = bold(theme::LARGE, theme::INK);
    widgets::label(ui.painter(), line, Align::Min, name, &style);
}
