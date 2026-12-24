//! The settings page. It edits a copy; nothing changes until Apply, and a failed Apply
//! leaves what runs as it is.
use super::{theme, Action, Problem, Shell};
use crate::{
    backend::{Command, Test},
    lod,
    service::ApplyError,
    session::Session,
    settings::{Draft, Engine, Mode, Settings},
    source::{is_exposed, parse_origin},
};
use egui::{RichText, TextEdit};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Connection,
    Mcp,
    Database,
}

/// The window's state while it is open.
pub struct SettingsForm {
    settings: Settings,
    port: String,
    data_root: String,
    /// The database URL as typed; the saved one is shown without its password.
    postgres_url: String,
    viewer_password: String,
    /// The section to scroll to once.
    scroll: Option<Section>,
    pub port_test: Tested,
    pub database_test: Tested,
    pub external_test: Tested,
    applying: bool,
    /// Asked before an Apply that closes tabs.
    confirming: bool,
    error: Option<String>,
}

#[derive(Default)]
pub enum Tested {
    #[default]
    No,
    Running,
    Done {
        ok: bool,
        text: String,
    },
}

impl SettingsForm {
    pub fn new(settings: &Settings, section: Section) -> Self {
        let root = settings.root().unwrap_or_default();
        Self {
            port: settings.mcp.port.to_string(),
            data_root: root.display().to_string(),
            postgres_url: settings.postgres.url.clone(),
            viewer_password: String::new(),
            settings: settings.clone(),
            scroll: Some(section),
            port_test: Tested::No,
            database_test: Tested::No,
            external_test: Tested::No,
            applying: false,
            confirming: false,
            error: None,
        }
    }

    pub fn focus(&mut self, section: Section) {
        self.scroll = Some(section);
    }

    pub fn tested(&mut self, test: Test) {
        match test {
            Test::Port { ok, text } => self.port_test = Tested::Done { ok, text },
            Test::Database { ok, text } => self.database_test = Tested::Done { ok, text },
            Test::External { ok, text } => self.external_test = Tested::Done { ok, text },
        }
    }

    /// Apply failed: the window stays open with the reason.
    pub fn failed(&mut self, error: String) {
        self.applying = false;
        self.error = Some(error);
    }

    pub fn is_applying(&self) -> bool {
        self.applying
    }

    /// The form as settings plus typed secrets, or what is wrong with it.
    fn draft(&self, saved: &Settings) -> Result<Draft, String> {
        let mut settings = self.settings.clone();
        settings.mcp.port = self.port()?;
        // The default root stays unsaved, so it keeps following `FAGENT_DATA_ROOT`.
        let typed = PathBuf::from(self.data_root.trim());
        if typed.as_os_str().is_empty() {
            settings.data_root = None;
        } else if settings.root() != Ok(typed.clone()) {
            if !typed.is_absolute() {
                return Err("Enter the data root as an absolute path".into());
            }
            settings.data_root = Some(typed);
        }
        settings.external_url = settings.external_url.trim().to_owned();
        let url = self.postgres_url.trim();
        let postgres = settings.mode == Mode::Local && settings.engine == Engine::Postgresql;
        Ok(Draft {
            settings,
            postgres_url: (postgres && url != saved.postgres.url).then(|| url.to_owned()),
            viewer_password: (!self.viewer_password.is_empty())
                .then(|| self.viewer_password.clone()),
        })
    }

    fn port(&self) -> Result<u16, String> {
        self.port
            .trim()
            .parse()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| "The MCP port must be a number from 1 to 65535".into())
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    _page: egui::Rect,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let context = &ui.ctx().clone();
    let Some(mut form) = shell.state.settings.take() else {
        return;
    };
    let mut open = true;
    let mut close = false;
    egui::Window::new("Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .default_height(520.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(context.content_rect().center())
        .show(context, |ui| {
            egui::Panel::bottom("settings-actions")
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    close = footer(ui, &mut form, shell, actions);
                });
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .content_margin(egui::Margin {
                    right: 14,
                    ..egui::Margin::ZERO
                })
                .show(ui, |ui| sections(ui, &mut form, shell, actions));
        });
    if open && !close {
        shell.state.settings = Some(form);
    }
}

fn sections(
    ui: &mut egui::Ui,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    heading(ui, form, Section::Connection, "Connection");
    ui.radio_value(&mut form.settings.mode, Mode::Local, "Local")
        .on_hover_text("This app opens the database itself");
    ui.radio_value(&mut form.settings.mode, Mode::External, "External server")
        .on_hover_text("Read another FAgent server, on this machine or elsewhere");
    match form.settings.mode {
        Mode::External => external(ui, form, actions),
        Mode::Local => {
            mcp(ui, form, actions);
            database(ui, form, shell, actions);
        }
    }
    ui.add_space(10.0);
    ui.heading("Viewer");
    ui.checkbox(
        &mut form.settings.restore_session,
        "Reopen the last tabs at launch",
    );
    ui.horizontal(|ui| {
        ui.label("Level of detail")
            .on_hover_text("Small elements are simplified when zoomed out");
        for preset in lod::Preset::ALL {
            ui.selectable_value(&mut form.settings.detail, preset, preset.label());
        }
    });
}

fn heading(ui: &mut egui::Ui, form: &mut SettingsForm, section: Section, title: &str) {
    ui.add_space(10.0);
    let heading = ui.heading(title);
    if form.scroll == Some(section) {
        heading.scroll_to_me(Some(egui::Align::Min));
        form.scroll = None;
    }
}

fn external(ui: &mut egui::Ui, form: &mut SettingsForm, actions: &mut Vec<Action>) {
    field(ui, "Server URL", |ui| {
        TextEdit::singleline(&mut form.settings.external_url)
            .hint_text("http://127.0.0.1:3847")
            .show(ui);
    });
    field(ui, "Viewer password", |ui| {
        TextEdit::singleline(&mut form.viewer_password)
            .password(true)
            .hint_text("Only for a protected public viewer; kept in the keychain")
            .show(ui);
    });
    if parse_origin(&form.settings.external_url).is_ok_and(|url| is_exposed(&url)) {
        ui.colored_label(
            theme::DANGER,
            "This URL is not encrypted: others on the network can read your designs.",
        );
    }
    test(ui, "Test connection", &mut form.external_test, |tested| {
        send_test(
            tested,
            form_draft(&form.settings, &form.viewer_password),
            actions,
        );
    });
    note(
        ui,
        "A FAgent server answers only on its own machine. To reach another one, forward its \
         port to a 127.0.0.1 URL, or use its public viewer.",
    );
}

/// The external fields alone: the rest of the form may be incomplete.
fn form_draft(settings: &Settings, password: &str) -> Draft {
    Draft {
        viewer_password: (!password.is_empty()).then(|| password.to_owned()),
        ..Draft::new(settings.clone())
    }
}

fn send_test(tested: &mut Tested, draft: Draft, actions: &mut Vec<Action>) {
    *tested = Tested::Running;
    actions.push(Action::Send(Command::TestExternal(Box::new(draft))));
}

fn mcp(ui: &mut egui::Ui, form: &mut SettingsForm, actions: &mut Vec<Action>) {
    heading(ui, form, Section::Mcp, "MCP server");
    ui.checkbox(
        &mut form.settings.mcp.enabled,
        "Let agents on this machine connect",
    );
    let port = form.port();
    ui.horizontal(|ui| {
        ui.label("Port on 127.0.0.1");
        let edit = ui.add(TextEdit::singleline(&mut form.port).desired_width(70.0));
        if edit.changed() {
            form.port_test = Tested::No;
        }
    });
    let mut connect = None;
    test(ui, "Test port", &mut form.port_test, |tested| {
        *tested = match &port {
            Ok(port) => {
                actions.push(Action::Send(Command::TestPort(*port)));
                Tested::Running
            }
            Err(error) => Tested::Done {
                ok: false,
                text: error.clone(),
            },
        };
    });
    if let (Tested::Done { ok: false, text }, Ok(port)) = (&form.port_test, port) {
        if text.contains("by FAgent") && ui.button("Connect to it").clicked() {
            connect = Some(port);
        }
    }
    if let Some(port) = connect {
        actions.push(Action::ConnectTo(port));
    }
    note(
        ui,
        "This replaces running fagent-server on the same data root: only one of them can open \
         it at a time.",
    );
}

fn database(
    ui: &mut egui::Ui,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    heading(ui, form, Section::Database, "Database");
    let before = form.settings.engine;
    ui.horizontal(|ui| {
        let engine = &mut form.settings.engine;
        ui.radio_value(engine, Engine::Sqlite, "SQLite");
        ui.radio_value(engine, Engine::Postgresql, "PostgreSQL");
    });
    if before != form.settings.engine {
        form.database_test = Tested::No;
    }
    let root = if form.settings.engine == Engine::Sqlite {
        "Data root"
    } else {
        "Inbox root"
    };
    if form.settings.engine == Engine::Postgresql {
        postgres(ui, form);
    }
    field(ui, root, |ui| {
        TextEdit::singleline(&mut form.data_root).show(ui);
    });
    let draft = form.draft(shell.settings);
    test(ui, "Test connection", &mut form.database_test, |tested| {
        *tested = match draft {
            Ok(draft) => {
                let draft = Box::new(draft);
                actions.push(Action::Send(Command::TestDatabase(draft)));
                Tested::Running
            }
            Err(text) => Tested::Done { ok: false, text },
        };
    });
}

fn postgres(ui: &mut egui::Ui, form: &mut SettingsForm) {
    field(ui, "URL", |ui| {
        TextEdit::singleline(&mut form.postgres_url)
            .hint_text("postgresql://user:password@host/database")
            .show(ui);
    });
    note(
        ui,
        "The password goes to the system keychain and is not shown again. Changes that other \
         servers make in this database appear when a tab reloads, not live.",
    );
    let settings = &mut form.settings.postgres;
    field(ui, "Schema", |ui| {
        TextEdit::singleline(&mut settings.schema).show(ui);
    });
    ui.collapsing("Limits", |ui| {
        field(ui, "Connections", |ui| {
            ui.add(egui::DragValue::new(&mut settings.pool_size).range(1..=32));
        });
        for (label, value) in [
            ("Connect timeout", &mut settings.connect_timeout_ms),
            ("Statement timeout", &mut settings.statement_timeout_ms),
            ("Lock timeout", &mut settings.lock_timeout_ms),
            ("Operation timeout", &mut settings.operation_timeout_ms),
        ] {
            field(ui, label, |ui| {
                let range = 1..=i32::MAX as u64;
                ui.add(egui::DragValue::new(value).range(range).suffix(" ms"));
            });
        }
    });
}

/// Apply and Cancel. Returns true when the window closes.
fn footer(
    ui: &mut egui::Ui,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) -> bool {
    ui.add_space(6.0);
    if let Some(error) = &form.error {
        ui.colored_label(theme::DANGER, error);
        if let Some(Problem::Apply(ApplyError::Locked { servers, .. })) = shell.problem {
            for port in servers {
                if ui.button(format!("Connect to 127.0.0.1:{port}")).clicked() {
                    actions.push(Action::ConnectTo(*port));
                }
            }
        }
    }
    if form.confirming {
        let tabs = shell.tabs.len();
        let noun = if tabs == 1 { "tab" } else { "tabs" };
        ui.label(format!(
            "This opens another database or server and closes {tabs} open {noun}."
        ));
    }
    let mut close = false;
    ui.horizontal(|ui| {
        let label = if form.confirming {
            "Close tabs and apply"
        } else {
            "Apply"
        };
        let apply = egui::Button::new(RichText::new(label).strong());
        if ui.add_enabled(!form.applying, apply).clicked() {
            match form.draft(shell.settings) {
                Err(error) => form.error = Some(error),
                Ok(draft) => {
                    let moves =
                        Session::connection(&draft.settings) != Session::connection(shell.settings);
                    if moves && !shell.tabs.is_empty() && !form.confirming {
                        form.confirming = true;
                    } else {
                        form.confirming = false;
                        form.applying = true;
                        form.error = None;
                        actions.push(Action::Send(Command::Apply(Box::new(draft))));
                    }
                }
            }
        }
        let cancel = if form.confirming {
            "Keep tabs"
        } else {
            "Cancel"
        };
        if ui.button(cancel).clicked() {
            close = !form.confirming;
            form.confirming = false;
        }
        if form.applying {
            ui.spinner();
        }
    });
    ui.add_space(4.0);
    close
}

fn field(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let size = egui::vec2(120.0, ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(
            size,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(size.x);
                ui.label(label);
            },
        );
        ui.spacing_mut().text_edit_width = ui.available_width();
        add(ui);
    });
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().weak());
}

fn test(ui: &mut egui::Ui, label: &str, tested: &mut Tested, run: impl FnOnce(&mut Tested)) {
    ui.horizontal(|ui| {
        let running = matches!(tested, Tested::Running);
        if ui.add_enabled(!running, egui::Button::new(label)).clicked() {
            run(tested);
        }
        match tested {
            Tested::No => {}
            Tested::Running => {
                ui.spinner();
            }
            Tested::Done { ok, text } => {
                let color = if *ok { theme::OK } else { theme::DANGER };
                ui.colored_label(color, text.as_str());
            }
        }
    });
}
