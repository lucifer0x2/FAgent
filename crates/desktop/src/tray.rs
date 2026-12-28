//! The tray / menu-bar icon: it keeps the app reachable while its window is hidden.
use crate::{platform, service::Status};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    TrayIcon, TrayIconBuilder,
};

mod mark;

/// What the tray, a second launch or a check can ask of the running app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    /// Show the window and bring it to the front.
    Open,
    /// Hide the window, as its close button does.
    Hide,
    CopyMcpUrl,
    ToggleMcp,
    Settings,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    status: MenuItem,
    copy: MenuItem,
    toggle: MenuItem,
    commands: Vec<(MenuId, AppCommand)>,
}

impl Tray {
    /// Runs on the main thread once the event loop runs (macOS: `StartCause::Init`).
    pub fn new() -> Result<Self, String> {
        let open = MenuItem::new("Open window", true, None);
        let status = MenuItem::new("Starting…", false, None);
        let copy = MenuItem::new("Copy MCP URL", false, None);
        let toggle = MenuItem::new("Turn MCP on", false, None);
        let settings = MenuItem::new("Settings…", true, None);
        let quit = MenuItem::new("Quit FAgent", true, None);
        let menu = Menu::new();
        let line = PredefinedMenuItem::separator;
        menu.append_items(&[
            &open,
            &line(),
            &status,
            &copy,
            &toggle,
            &line(),
            &settings,
            &quit,
        ])
        .map_err(|error| error.to_string())?;
        let commands = vec![
            (open.id().clone(), AppCommand::Open),
            (copy.id().clone(), AppCommand::CopyMcpUrl),
            (toggle.id().clone(), AppCommand::ToggleMcp),
            (settings.id().clone(), AppCommand::Settings),
            (quit.id().clone(), AppCommand::Quit),
        ];
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("FAgent");
        let icon = platform::tray_icon(tray, mark::icon()?)
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            _icon: icon,
            status,
            copy,
            toggle,
            commands,
        })
    }

    pub fn command(&self, event: &MenuEvent) -> Option<AppCommand> {
        let (_, command) = self.commands.iter().find(|(id, _)| *id == event.id)?;
        Some(*command)
    }

    /// `local`: this app runs its own storage, so it can turn its MCP server on or off.
    pub fn show(&self, status: &Status, local: bool) {
        let on = status.listener.is_some();
        self.status.set_text(status.line());
        self.copy.set_enabled(on);
        self.toggle.set_enabled(local);
        self.toggle
            .set_text(if on { "Turn MCP off" } else { "Turn MCP on" });
    }
}
