//! Shots of the settings page.
use crate::window::{Window, POINTS, SMALLEST};
use fagent_desktop::{
    login::State,
    settings::{Engine, Mode, Settings},
    ui::{Section, SettingsForm},
};
use std::path::PathBuf;

/// The settings page over the open tabs of `window`, in the states a user can bring it to.
pub fn page(
    window: &mut Window,
    settings: &Settings,
    wanted: &dyn Fn(&str) -> bool,
    path: &dyn Fn(&str) -> PathBuf,
) {
    // A port that is taken, by this process.
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut served = settings.clone();
    served.mcp.enabled = true;
    let mut taken = served.clone();
    taken.mcp.port = held.local_addr().unwrap().port();
    let postgres = Settings {
        engine: Engine::Postgresql,
        ..settings.clone()
    };
    let mut external = Settings {
        mode: Mode::External,
        external_url: "https://viewer.example.com".into(),
        ..settings.clone()
    };

    if wanted("settings") {
        // As if its MCP server ran: this example opens no port.
        let running = window.core.status.clone();
        window.core.status.listener = Some(format!("http://127.0.0.1:{}", served.mcp.port));
        window.form(&served);
        window.save(path("settings"));
        window.core.status = running;
    }
    if wanted("settings-postgres") {
        window.form(&postgres);
        window.scroll_to(Section::Database);
        window.settle();
        window.press("Limits");
        window.scroll_to(Section::Database);
        window.save(path("settings-postgres"));
    }
    if wanted("settings-external") {
        window.form(&external);
        window.save(path("settings-external"));
    }
    if wanted("settings-port-taken") {
        window.form(&taken);
        window.press("Test port");
        window.save(path("settings-port-taken"));
    }
    if wanted("settings-confirm") {
        external.external_url = "http://viewer.example.com".into();
        window.form(&external);
        window.press("Apply changes");
        window.save(path("settings-confirm"));
    }
    if wanted("settings-small") {
        window.resize(SMALLEST);
        window.form(&postgres);
        window.scroll_to(Section::Database);
        window.save(path("settings-small"));
        window.resize(POINTS);
    }
    if wanted("settings-login-off") {
        let login = State::Unavailable("Not supported on this system yet".into());
        let form = SettingsForm::new(settings, login, Section::Connection);
        window.core.ui.settings = Some(form);
        window.scroll_to(Section::Database);
        window.save(path("settings-login-off"));
    }
    window.core.ui.settings = None;
}
