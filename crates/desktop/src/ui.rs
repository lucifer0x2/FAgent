//! The egui shell: tab bar, project list, board canvas with its side panels, bottom bar and
//! settings window. It reads the app's state and answers with [`Action`]s; view changes of the
//! open tab (page, camera, selection) are made on the tab directly.
use crate::{
    backend::Command,
    service::{ApplyError, Status},
    settings::Settings,
    source::{ProjectRef, SourceError},
    tab::Tab,
};
use egui::{Rect, TextureId};

mod canvas;
mod chrome;
mod fonts;
mod home;
mod panels;
mod settings_window;
mod theme;

pub use settings_window::{Section, SettingsForm};
pub use theme::install;

/// What the user asked for that the shell cannot do by itself.
pub enum Action {
    Open(ProjectRef),
    /// `None` is the project list.
    Select(Option<usize>),
    Close(usize),
    Reload(usize),
    Send(Command),
    Settings(Section),
    CopyMcpUrl,
    /// Switch to External mode with the FAgent server on this loopback port.
    ConnectTo(u16),
    /// Run the saved settings again.
    Retry,
}

/// Why nothing runs, or why the last change did not.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Apply(ApplyError),
    Rejected(String),
}

/// Shell state that no tab owns.
#[derive(Default)]
pub struct UiState {
    pub search: String,
    pub settings: Option<SettingsForm>,
    /// One-line messages shown until dismissed.
    pub notices: Vec<String>,
    /// The canvas of the last pass, logical points.
    canvas: (f64, f64),
}

pub struct Shell<'a> {
    pub tabs: &'a mut [Tab],
    pub active: Option<usize>,
    pub projects: Option<&'a Result<Vec<ProjectRef>, SourceError>>,
    pub status: &'a Status,
    pub running: bool,
    pub problem: Option<&'a Problem>,
    pub settings: &'a Settings,
    pub state: &'a mut UiState,
    /// For example `Metal Apple M5`.
    pub renderer: &'a str,
    pub board: TextureId,
}

/// Builds one pass. Returns the canvas when a board is in front.
pub fn build(ui: &mut egui::Ui, mut shell: Shell<'_>, actions: &mut Vec<Action>) -> Option<Rect> {
    chrome::tab_bar(ui, &shell, actions);
    chrome::notices(ui, shell.state);
    chrome::bottom_bar(ui, &shell, actions);
    let canvas = match shell.active {
        Some(index) if index < shell.tabs.len() => {
            let tab = &mut shell.tabs[index];
            panels::pages(ui, tab, shell.state.canvas);
            panels::inspector(ui, tab);
            let rect = canvas::show(ui, tab, index, shell.board, actions);
            shell.state.canvas = canvas::size(rect);
            Some(rect)
        }
        _ => {
            home::show(ui, &mut shell, actions);
            None
        }
    };
    let context = ui.ctx().clone();
    settings_window::show(&context, &mut shell, actions);
    canvas
}
