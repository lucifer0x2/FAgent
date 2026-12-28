//! The "Database" card: the SQLite folder, or a PostgreSQL connection with its inbox folder.
use super::{
    footer,
    form::{Section, SettingsForm, Tested, LIMITS},
    parts::{
        answer_row, control, field, note, quiet_button, take_right, test_button, Card, FIELD, GAP,
        INDENT, SMALL_BUTTON, WIDE_BUTTON,
    },
};
use crate::{
    backend::Command,
    service::ApplyError,
    settings::Engine,
    ui::{
        icons::Icon,
        theme,
        widgets::{self, bold, Field},
        Action, Pick, Problem, Shell,
    },
};
use egui::{pos2, vec2, Align, Pos2, Rect, Role, Ui};

pub fn show(
    ui: &mut Ui,
    at: Pos2,
    width: f32,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) -> Rect {
    let mut card = Card::new(ui, at, width);
    let engines = [Engine::Sqlite, Engine::Postgresql];
    let postgres = form.settings.engine == Engine::Postgresql;
    if let Some(index) = card.choice(
        ui,
        Icon::Database,
        "Database",
        ["SQLite", "PostgreSQL"],
        usize::from(postgres),
    ) {
        form.settings.engine = engines[index];
        form.database_test = Tested::No;
    }
    card.space(19.5);
    let mut changed = false;
    if postgres {
        changed |= url(ui, &mut card, form);
    }

    let mut row = card.inner(INDENT, FIELD);
    let test = control(take_right(&mut row, WIDE_BUTTON, 10.0));
    let browse = control(take_right(&mut row, SMALL_BUTTON, GAP));
    let mut name = "Data folder";
    if postgres {
        let schema = Rect::from_min_size(row.min, vec2(row.width() * 0.34, FIELD));
        row.min.x = schema.right() + GAP;
        let value = &mut form.settings.postgres.schema;
        changed |= field(ui, schema, "Schema", value, Field::default()).changed();
        name = "Inbox folder";
    }
    changed |= field(ui, row, name, &mut form.data_root, Field::default()).changed();
    if quiet_button(ui, browse, "Browse…") {
        actions.push(Action::Pick(Pick::DataFolder(form.folder())));
    }
    if test_button(ui, test, "Test connection", &form.database_test) {
        form.database_test = match form.connection(shell.settings) {
            Ok(draft) => {
                let (id, running) = Tested::start();
                let draft = Box::new(draft);
                actions.push(Action::Send(Command::TestDatabase { id, draft }));
                running
            }
            Err(text) => Tested::Done { ok: false, text },
        };
    }
    let owners = owners(form, shell).to_vec();
    if let Some(port) = answer_row(ui, &mut card, &form.database_test, &owners) {
        footer::connect(ui, form, port, shell, actions);
    }
    if postgres {
        card.space(10.0);
        changed |= limits(ui, &mut card, form);
        card.space(12.0);
    } else {
        card.space(21.5);
    }
    if changed {
        form.database_test = Tested::No;
    }
    let card = card.end(ui);
    if form.scroll == Some(Section::Database) {
        form.scroll = None;
        ui.scroll_to_rect(card, Some(Align::Min));
    }
    card
}

/// The FAgent servers that may hold the folder on the page: known when the last attempt to open
/// that same folder found it locked.
fn owners<'a>(form: &SettingsForm, shell: &'a Shell<'_>) -> &'a [u16] {
    match (shell.problem, &form.database_test) {
        (
            Some(Problem::Apply(ApplyError::Locked { root, servers })),
            Tested::Done { ok: false, .. },
        ) if form.settings.engine == Engine::Sqlite && *root == form.folder() => servers,
        _ => &[],
    }
}

/// The connection URL and what the page cannot show. Returns true when it was edited.
fn url(ui: &mut Ui, card: &mut Card, form: &mut SettingsForm) -> bool {
    let row = card.inner(INDENT, FIELD);
    let hint = Field {
        hint: "postgresql://user:password@host/database",
        ..Field::default()
    };
    let url = field(ui, row, "Connection URL", &mut form.postgres_url, hint);
    form.secrets.hold(&url);
    card.space(8.0);
    note(
        ui,
        card,
        "The password goes to the system keychain and is not shown again. Changes that other \
         servers make in this database appear when a tab reloads, not live.",
    );
    card.space(16.0);
    url.changed()
}

/// The limits behind a header that opens them. Returns true when one was edited.
fn limits(ui: &mut Ui, card: &mut Card, form: &mut SettingsForm) -> bool {
    let row = card.inner(INDENT, 32.0);
    let header = Rect::from_min_size(row.min, vec2(84.0, row.height()));
    let response = widgets::hit(ui, header, "limits", Role::Button, "Limits");
    let open = form.limits_open;
    response
        .widget_info(|| egui::WidgetInfo::selected(Role::Button, ui.is_enabled(), open, "Limits"));
    let ink = if response.hovered() {
        theme::INK
    } else {
        theme::MUTED
    };
    let chevron = if open {
        Icon::ExpandMore
    } else {
        Icon::ChevronRight
    };
    let center = pos2(header.left() + 8.0, header.center().y);
    widgets::icon(ui.painter(), center, chevron, 18.0, ink);
    let label = header.with_min_x(header.left() + 22.0);
    let style = bold(theme::TEXT, ink);
    widgets::label(ui.painter(), label, Align::Min, "Limits", &style);
    if response.clicked() {
        form.limits_open = !open;
    }
    if !open {
        return false;
    }
    card.space(8.0);
    let row = card.inner(INDENT, FIELD);
    card.space(8.0);
    let mut changed = false;
    let count = LIMITS.len() as f32;
    let width = (row.width() - GAP * (count - 1.0)) / count;
    for (index, (label, unit, _)) in LIMITS.into_iter().enumerate() {
        let left = row.left() + index as f32 * (width + GAP);
        let rect = Rect::from_min_size(pos2(left, row.top()), vec2(width, FIELD));
        let options = Field {
            right: if unit.is_empty() { 0.0 } else { 22.0 },
            ..Field::default()
        };
        changed |= field(ui, rect, label, &mut form.limits[index], options).changed();
        let unit_at = control(rect).shrink2(vec2(12.0, 0.0));
        let style = widgets::regular(theme::TEXT, theme::MUTED);
        widgets::label(ui.painter(), unit_at, Align::Max, unit, &style);
    }
    changed
}
