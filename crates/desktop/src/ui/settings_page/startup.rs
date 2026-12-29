//! The "Startup and session" card.
use super::{
    form::SettingsForm,
    parts::{Card, INDENT},
};
use crate::{
    settings::Mode,
    ui::{
        icons::Icon,
        theme,
        widgets::{self, bold, regular},
    },
};
use egui::{pos2, vec2, Align, Pos2, Rect, Ui};

const ROW: f32 = 50.0;

pub fn show(ui: &mut Ui, at: Pos2, width: f32, form: &mut SettingsForm) -> Rect {
    let mut card = Card::new(ui, at, width);
    card.header(ui, Icon::Settings, "Startup and session", 56.0);
    card.rule(ui);
    let unavailable = form.login_unavailable().map(str::to_owned);
    let name = "Launch FAgent at login";
    let row = card.inner(INDENT, ROW);
    ui.add_enabled_ui(unavailable.is_none(), |ui| {
        switch(ui, row, name, &mut form.launch_at_login);
    });
    // Why it cannot be used.
    label(ui, row, name, unavailable.as_deref());
    let name = "Restore open tabs and views on launch";
    let row = card.inner(INDENT, ROW);
    switch(ui, row, name, &mut form.settings.restore_session);
    label(ui, row, name, None);
    // In External mode another process loads the projects.
    if form.settings.mode == Mode::Local {
        let name = "Check a project when it opens";
        let row = card.inner(INDENT, ROW);
        switch(ui, row, name, &mut form.settings.validate_on_load);
        let note = "Finds damaged data. Needs much more memory while it runs.";
        label(ui, row, name, Some(note));
    }
    card.space(11.0);
    card.end(ui)
}

fn switch(ui: &mut Ui, row: Rect, name: &str, on: &mut bool) {
    widgets::switch(ui, control(row), on, name);
}

fn control(row: Rect) -> Pos2 {
    pos2(row.right() - 38.0, row.center().y - 11.0)
}

/// The name of a switch, with a line below it.
fn label(ui: &Ui, row: Rect, name: &str, below: Option<&str>) {
    let mut line = row.with_max_x(control(row).x - 12.0);
    if let Some(text) = below {
        // The two lines of the MCP server row, in a lower row.
        let below = Rect::from_min_size(line.min + vec2(0.0, 27.0), vec2(line.width(), 18.0));
        line = Rect::from_min_size(line.min + vec2(0.0, 4.0), vec2(line.width(), 22.0));
        let style = regular(theme::SMALL, theme::MUTED);
        widgets::label(ui.painter(), below, Align::Min, text, &style);
    }
    let style = bold(theme::LARGE, theme::INK);
    widgets::label(ui.painter(), line, Align::Min, name, &style);
}
