//! The egui shell: the tab bar, the board with its floating cards, the project library, the
//! settings page and the status bar. It reads the app's state and answers with [`Action`]s;
//! view changes of the open tab (page, camera, selection, layers) are made on the tab directly.
//!
//! The look follows one design: colors and type are in `theme`, repeated controls in `widgets`,
//! and the cards' rectangles in `layout`.
use crate::{
    agents::{Agent, Agents, Press},
    backend::Command,
    covers::Covers,
    guard::Fault,
    lod::Preset,
    memory::Usage,
    recent::Opened,
    scroll,
    service::{ApplyError, Status},
    session::{DevMode, SavedTab},
    settings::{Draft, Settings},
    source::{ProjectRef, SourceError},
    tab::Tab,
};
use egui::Rect;
use std::path::PathBuf;

pub(crate) mod backdrop;
mod canvas;
mod controls;
mod fonts;
mod icons;
mod inspector;
mod layers;
mod layout;
mod library;
mod list;
mod memory;
mod menu;
mod notices;
mod outlines;
mod pages;
mod press;
mod prose;
mod settings_page;
mod statusbar;
mod theme;
mod topbar;
mod widgets;

/// Height of the tab bar, which is the window's title bar on macOS.
pub const TITLE_BAR: f64 = layout::TOP_BAR as f64;

pub use crate::source::{Export, ExportFormat};
pub use library::Order;
pub use memory::MemoryState;
pub use notices::{Notice, Offer};
pub use settings_page::{Section, SettingsForm};
pub use theme::install;

/// What the user asked for that the shell cannot do by itself.
pub enum Action {
    Open(ProjectRef),
    /// `None` is the project library.
    Select(Option<usize>),
    /// Open a tab as it was.
    Reopen(SavedTab),
    /// Offer this project, which is held back, no more.
    Decline(String),
    Close(usize),
    Reload(usize),
    /// Bring the tab of a project to the front, at a node.
    Show {
        project: String,
        node: String,
    },
    /// Take a project out of RAM; its tabs close.
    Unload(String),
    Send(Command),
    /// Run and save what the settings page holds; `login` changes launch at login.
    Apply {
        draft: Box<Draft>,
        login: Option<bool>,
    },
    Settings(Section),
    CopyMcpUrl,
    /// Text for the system clipboard.
    Copy(String),
    /// Add FAgent to an agent, or change or remove it there, now and without Apply.
    Agents(Press),
    /// Switch to External mode with the FAgent server on this loopback port.
    ConnectTo(u16),
    /// How far the board simplifies small content; saved at once.
    Detail(Preset),
    /// Run the saved settings again.
    Retry,
    /// Ask for a path in a system dialog; the answer comes to [`crate::core::Core::picked`].
    Pick(Pick),
    Window(WindowAction),
}

/// What a path is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// The settings page's data folder, starting at the current one.
    DataFolder(PathBuf),
    /// Another config folder of an agent.
    AgentFolder(Agent),
    /// The command of an agent.
    AgentProgram(Agent),
    /// Where to save an exported node.
    Export(Export),
}

/// The tab bar is also the window's title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    /// The pointer drags the title bar.
    Drag,
    /// A double click on the title bar.
    Zoom,
    Fullscreen,
}

/// Why nothing runs, or why the last change did not.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Apply(ApplyError),
    Rejected(String),
}

/// What a press on the board does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tool {
    /// Click selects; drag pans.
    #[default]
    Select,
    /// Drag pans; click does nothing.
    Hand,
}

/// Shell state that no tab owns.
#[derive(Default)]
pub struct UiState {
    /// What the library is filtered by.
    pub search: String,
    pub order: Order,
    pub covers: Covers,
    /// The settings page is in front while this is set.
    pub settings: Option<SettingsForm>,
    /// Messages shown until dismissed.
    pub notices: Vec<Notice>,
    /// When the last one went.
    dismissed: press::Change,
    pub tool: Tool,
    /// For all tabs of the window.
    pub dev_mode: DevMode,
    /// The window fills the screen, without title bar buttons.
    pub fullscreen: bool,
    /// The export that is running; one at a time.
    pub exporting: Option<Export>,
    /// The list of the projects in memory, and the question before one is unloaded.
    pub memory: MemoryState,
}

pub struct Shell<'a> {
    pub tabs: &'a mut [Tab],
    pub active: Option<usize>,
    pub projects: Option<&'a Result<Vec<ProjectRef>, SourceError>>,
    /// When the projects of this connection were last opened here.
    pub opened: &'a Opened,
    pub status: &'a Status,
    pub running: bool,
    pub problem: Option<&'a Problem>,
    pub settings: &'a Settings,
    /// The projects in this process's RAM; `None` while they are in another one, and before the
    /// first word of the backend.
    pub memory: Option<&'a Usage>,
    /// What the settings page knows of Claude Code and Codex.
    pub agents: &'a Agents,
    pub state: &'a mut UiState,
}

/// For a new GPU: egui sends its textures once, and the last one had them. The library's covers
/// are its own (`Covers::forget_pictures`).
pub fn resend_textures(context: &egui::Context) {
    // The app has no font providers. Setting none again is egui's way to a new font atlas.
    context.set_font_providers(Vec::new());
    backdrop::forget(context);
    outlines::forget(context);
}

/// Runs `add`, and once more when a list in it scrolled: egui moves a list after painting it, so
/// it would follow the fingers one frame late.
pub(crate) fn settled<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let scrolled = ui.input(|input| input.smooth_scroll_delta());
    let result = add(ui);
    if ui.input(|input| input.smooth_scroll_delta()) != scrolled {
        ui.ctx().request_discard("a list scrolled");
    }
    result
}

/// Builds one pass. Returns the canvas when a board is in front.
pub fn build(ui: &mut egui::Ui, shell: Shell<'_>, actions: &mut Vec<Action>) -> Option<Rect> {
    settled(ui, |ui| pass(ui, shell, actions))
}

fn pass(ui: &mut egui::Ui, mut shell: Shell<'_>, actions: &mut Vec<Action>) -> Option<Rect> {
    let asked = memory::question(ui, &mut shell, actions);
    topbar::show(ui, &shell, actions);
    let item = statusbar::show(ui, &shell, actions);
    let page = egui::CentralPanel::no_frame().show(ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, theme::BOARD);
        if shell.state.settings.is_some() {
            scroll::mark(ui, rect, egui::Id::unique("settings page"));
            settings_page::show(ui, rect, &mut shell, actions);
            return None;
        }
        let Some(index) = shell.active.filter(|index| *index < shell.tabs.len()) else {
            scroll::mark(ui, rect, egui::Id::unique("library page"));
            library::show(ui, rect, &mut shell, actions);
            return None;
        };
        let cards = layout::cards(rect, !shell.tabs[index].inspector_hidden);
        canvas::show(ui, rect, &cards, index, &mut shell, actions);
        pages::show(ui, cards.pages, index, &mut shell, actions);
        layers::show(ui, cards.layers, &mut shell.tabs[index]);
        shell.tabs[index].reach(Fault::Panels);
        inspector::show(ui, &cards, index, &mut shell, actions);
        controls::show(ui, &cards, rect, index, &mut shell, actions);
        Some(rect)
    });
    notices::show(ui, page.response.rect, shell.state, actions);
    memory::popover(ui, item.as_ref(), asked, &mut shell, actions);
    page.inner
}
