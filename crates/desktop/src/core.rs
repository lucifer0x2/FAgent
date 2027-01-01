//! The app without its window: state, what backend messages do to it, and what the shell's
//! actions start. The window (`app.rs`) and the offscreen check (`examples/shell_snapshot`)
//! drive the same code.
use crate::{
    agents::Agents,
    backend::{Backend, Command, Message},
    board::Camera,
    login::Login,
    memory::{Usage, Watched},
    opening::{Opening, Projects},
    recent::Recent,
    render::{BoardView, Gpu, Painter},
    service::{Applied, ApplyError, Status},
    session::Session,
    settings::{Mode, Settings},
    source::{Export, ProjectRef, SourceError},
    tab::Tab,
    ui::{self, Action, Pick, Problem, Shell, UiState},
};
use fagent_engine_wasm::PICTURES_KEPT;
use fagent_paint_vello::{small_copy, vello_common::TextureId as ImageId};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};

mod agents;
#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod apply_tests;
#[cfg(test)]
mod broken_tests;
#[cfg(test)]
mod effect_tests;
mod opening;
#[cfg(test)]
mod opening_tests;
mod pass;
#[cfg(test)]
mod restore_tests;
mod settings;
mod tabs;
#[cfg(test)]
mod tests;

pub use pass::{Front, Pass};
use settings::{Applying, Asked};
#[cfg(test)]
pub(crate) use tabs::front_after;

/// Time one frame may spend computing scenes, so the window stays responsive while a board
/// loads.
const LOAD_BUDGET: Duration = Duration::from_millis(8);
/// The same while the board moves: a late frame shows there.
const MOVING_LOAD_BUDGET: Duration = Duration::from_millis(4);

pub struct Core {
    config_dir: PathBuf,
    backend: Backend,
    pub settings: Settings,
    pub status: Status,
    /// A configuration runs (its first `Applied` succeeded).
    running: bool,
    problem: Option<Problem>,
    projects: Option<Result<Vec<ProjectRef>, SourceError>>,
    recent: Recent,
    /// The projects in this process's RAM, as last told.
    memory: Option<Usage>,
    /// What of it is on screen, as last told to the backend.
    watched: Watched,
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    pub ui: UiState,
    /// The saved session until the first connection is up.
    session: Option<Session>,
    /// What the last run was opening when it ended, as long.
    left: Option<Projects>,
    /// The projects that are being opened, and the one whose page is made ([`Tab::id`]).
    opening: Opening,
    drawing: Option<u64>,
    /// The camera of the last frame, and whether it moved there.
    looked: Option<Camera>,
    moving: bool,
    /// The library was in front in the last frame.
    in_library: bool,
    /// GPU images by project, released with the tab.
    images: HashMap<String, Vec<ImageId>>,
    /// Text for the system clipboard.
    clipboard: Option<String>,
    /// The window's inner size, for the next launch.
    pub window: Option<[f64; 2]>,
    login: Login,
    /// What was asked of the backend and has no answer yet, in the order it was sent.
    asked: VecDeque<Asked>,
    /// The launch ended for an Apply. If that fails, it begins again.
    given_up: bool,
    /// What the window changes by itself ([`agents::with_own`]) is not in the settings file yet.
    own_unsaved: bool,
    agents: Agents,
}

impl Core {
    /// Starts the saved settings on `backend`.
    pub fn new(backend: Backend, config_dir: PathBuf, settings: Settings) -> Self {
        let session = Session::load(&config_dir);
        let (opening, left) = Opening::load(&config_dir);
        // Whichever server the last run showed.
        let kept = settings.restore_session.then_some(session.dev_mode);
        let mut core = Self {
            recent: Recent::load(&config_dir),
            config_dir,
            backend,
            status: Status::default(),
            running: false,
            problem: None,
            projects: None,
            memory: None,
            watched: Watched::default(),
            tabs: Vec::new(),
            active: None,
            ui: UiState::default(),
            window: session.window,
            session: Some(session),
            left: Some(left),
            opening,
            drawing: None,
            settings,
            looked: None,
            moving: false,
            in_library: false,
            images: HashMap::new(),
            clipboard: None,
            login: Login::unavailable("Not available in this run"),
            asked: VecDeque::new(),
            given_up: false,
            own_unsaved: false,
            agents: Agents::unavailable("Not available in this run"),
        };
        core.ui.dev_mode = kept.unwrap_or_default();
        core.start();
        core
    }

    /// Lets the settings page change `login`. Without it the switch is disabled, so a test or
    /// an isolated run never touches the user's login items.
    pub fn with_login(self, login: Login) -> Self {
        Self { login, ..self }
    }

    /// The project list as last read; `None` until the first answer.
    pub fn projects(&self) -> Option<&Result<Vec<ProjectRef>, SourceError>> {
        self.projects.as_ref()
    }

    /// The projects in this process's RAM; `None` while another process has them.
    pub fn memory(&self) -> Option<&Usage> {
        self.memory.as_ref()
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// Applies one backend message. Images need the GPU; without one they are dropped and
    /// their frames are drawn without them.
    pub fn receive(&mut self, message: Message, gpu: Option<(&Gpu, &mut Painter)>) {
        match message {
            Message::Applied {
                result,
                status,
                saved,
            } => {
                self.status = status;
                // The backend starts over on its new source, if it has one.
                self.stop_cover();
                let ended = self.running && !self.status.is_running();
                if ended {
                    self.running = false;
                    self.problem = None;
                }
                if ended || result == Ok(Applied::Switched) {
                    self.close_all(gpu.map(|(_, painter)| painter));
                    self.ui.covers.clear();
                    self.projects = None;
                    self.memory = None;
                }
                match result {
                    Ok(_) => self.applied(saved),
                    Err(error) => self.failed(Problem::Apply(error)),
                }
            }
            Message::Rejected(message) => self.failed(Problem::Rejected(message)),
            Message::GivenUp => self.given_up(),
            Message::Projects(projects) => {
                if let Ok(projects) = &projects {
                    self.ui.covers.listed(projects);
                }
                self.projects = Some(projects);
            }
            Message::Cover {
                project,
                cover,
                last,
            } => {
                let now = Instant::now();
                self.ui.covers.receive(&project, cover, last, now);
            }
            Message::Snapshot { project, document } => {
                if let Some(tab) = self.tab(&project) {
                    tab.receive(document);
                }
            }
            Message::Unreadable { project, error } => {
                if let Some(tab) = self.tab(&project) {
                    tab.refuse(error);
                }
            }
            Message::Live { project, live } => self.live(&project, live),
            Message::Found { project, finding } => self.found(project, finding),
            Message::Font {
                project,
                resource,
                bytes,
            } => {
                if let Some(tab) = self.tab(&project) {
                    tab.font(resource, bytes.as_deref());
                }
            }
            Message::Image {
                project,
                resource,
                image,
            } => {
                if let Some(index) = self.position(&project) {
                    let tab = &mut self.tabs[index];
                    let pixels = image.as_ref().filter(|_| tab.wants_copy(&resource));
                    let copy =
                        pixels.map(|image| small_copy(&image.rgba, image.width, image.height));
                    if let Some(Ok(copy)) = copy {
                        tab.copy(&resource, copy);
                    }
                    let gpu = gpu.filter(|_| !tab.has_image(&resource));
                    let source = image.zip(gpu).map(|(image, (gpu, painter))| {
                        let most = tab.longest_side(&resource, image.width, image.height);
                        let (source, id) = painter.upload(gpu, &image, most);
                        self.images.entry(project).or_default().push(id);
                        source
                    });
                    tab.image(resource, source);
                }
            }
            Message::Tested { id, test } => {
                if let Some(form) = &mut self.ui.settings {
                    form.tested(id, test);
                }
            }
            Message::Exported { export, result } => {
                self.ui.exporting = None;
                let format = export.format.name();
                let text = match result {
                    Ok(path) => format!("{format} saved to {}", path.display()),
                    Err(message) => format!("{format} export failed: {message}"),
                };
                self.ui.notices.push(text.into());
            }
            Message::Memory(usage) => self.memory = Some(usage),
            Message::Agents(answer) => self.agents_answered(answer),
            Message::Stopped => {}
        }
        self.note_opening();
        self.tell_selection();
    }

    pub fn act(&mut self, action: Action, painter: Option<&mut Painter>) {
        match action {
            Action::Open(project) => {
                self.ui.settings = None;
                self.open(project);
            }
            Action::Select(index) => {
                self.ui.settings = None;
                self.active = index;
            }
            Action::Reopen(tab) => self.reopen(tab),
            Action::Decline(project) => self.decline(&project),
            Action::Close(index) => self.close(index, painter),
            Action::Reload(index) => {
                if let Some(tab) = self.tabs.get_mut(index) {
                    tab.retry();
                    self.backend.send(Command::Reload(tab.project.clone()));
                }
            }
            Action::Show { project, node } => self.show(&project, &node),
            Action::Unload(project) => self.unload(&project, painter),
            Action::Send(command) => self.backend.send(command),
            Action::Settings(section) => self.show_settings(section),
            Action::Apply { draft, login } => {
                let applying = Applying {
                    page: true,
                    login,
                    install: None,
                };
                self.send_apply(draft, applying);
            }
            Action::CopyMcpUrl => self.clipboard = self.status.mcp_url(),
            Action::Copy(text) => self.clipboard = Some(text),
            Action::ConnectTo(port) => {
                let mut settings = self.settings.clone();
                settings.mode = Mode::External;
                settings.external_url = format!("http://127.0.0.1:{port}");
                self.apply(settings);
            }
            Action::Detail(preset) => self.set_detail(preset),
            Action::Agents(press) => self.press(press),
            Action::Retry => {
                // The saved settings would undo an Apply that is still on its way.
                if self.asked.is_empty() {
                    self.projects = None;
                    self.problem = None;
                    self.start();
                }
            }
            // The window's own: `App` answers them.
            Action::Pick(_) | Action::Window(_) => {}
        }
        self.tell_selection();
    }

    /// The path chosen for [`Action::Pick`], or `None` when the dialog was cancelled.
    pub fn picked(&mut self, pick: Pick, path: Option<PathBuf>) {
        let Some(path) = path else {
            return;
        };
        match pick {
            Pick::DataFolder(_) => {
                if let Some(form) = &mut self.ui.settings {
                    form.choose_folder(&path);
                }
            }
            Pick::Export(export) => self.export(export, path),
            Pick::AgentFolder(agent) => self.add_folder(agent, &path),
            Pick::AgentProgram(agent) => self.choose_program(agent, &path),
        }
    }

    fn export(&mut self, mut export: Export, path: PathBuf) {
        // A dialog can be opened twice where it does not block the window.
        if self.ui.exporting.is_some() {
            let notice = "Another export is still running. Try again when it is done.";
            return self.ui.notices.push(notice.into());
        }
        // The project may have moved on while the dialog was open; only the latest revision
        // can be exported, and it is what the board shows now or with its next frame.
        let tab = self.tabs.iter().find(|tab| tab.project == export.project);
        if let Some(revision) = tab.and_then(Tab::latest_revision) {
            export.revision = revision;
        }
        self.ui.exporting = Some(export.clone());
        self.backend.send(Command::Export { export, path });
    }

    /// The app runs its own storage (not an external server).
    pub fn is_local(&self) -> bool {
        self.running && self.status.database.is_some()
    }

    /// Nothing runs, and why is known.
    pub fn is_blocked(&self) -> bool {
        !self.running && self.problem.is_some()
    }

    /// The MCP port cannot be used: the tray shows the reason through the window.
    pub fn port_problem(&self) -> bool {
        matches!(self.problem, Some(Problem::Apply(ApplyError::Port { .. })))
    }

    /// Computes what the tab in front still needs. Returns true when there is more to do.
    pub fn load(&mut self) -> bool {
        self.begin_drawing();
        let Some(tab) = self.active.and_then(|index| self.tabs.get_mut(index)) else {
            return false;
        };
        if tab.has_work() {
            let budget = if self.moving {
                MOVING_LOAD_BUDGET
            } else {
                LOAD_BUDGET
            };
            tab.run(Instant::now() + budget);
        }
        for resource in tab.take_requests() {
            let media = tab
                .document()
                .and_then(|document| document.media_type(resource.source()))
                .map(str::to_owned);
            self.backend.send(Command::Fetch {
                project: tab.project.clone(),
                resource,
                media,
            });
        }
        tab.has_work()
    }

    /// Builds one egui pass; returns the canvas when a board is in front.
    pub fn build(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) -> Option<egui::Rect> {
        let local = self.status.database.is_some();
        let shell = Shell {
            tabs: &mut self.tabs,
            active: self.active,
            projects: self.projects.as_ref(),
            opened: self.recent.on(&Session::connection(&self.settings)),
            status: &self.status,
            running: self.running,
            problem: self.problem.as_ref(),
            settings: &self.settings,
            memory: self.memory.as_ref().filter(|_| local),
            agents: &self.agents,
            state: &mut self.ui,
        };
        let context = ui.ctx().clone();
        let canvas = ui::build(ui, shell, actions);
        let in_library = self.active.is_none() && self.ui.settings.is_none();
        if in_library && !self.in_library {
            self.backend.send(Command::List);
        }
        self.in_library = in_library;
        self.make_covers(&context);
        self.watch(match self.ui.memory.is_open() {
            true => Watched::Projects,
            false => Watched::Total,
        });
        self.tell_selection();
        canvas
    }

    /// Agents that ask hear what is selected in the tab in front, also while the window is hidden.
    fn tell_selection(&self) {
        let front = self.active.and_then(|index| self.tabs.get(index));
        let told = front.map(Tab::told).unwrap_or_default();
        self.backend.selected().tell(told);
    }

    /// The window is hidden: until it is drawn again nobody looks at the memory, and what was
    /// asked about it is out of date by then.
    pub fn hidden(&mut self) {
        self.ui.memory.close();
        self.watch(Watched::Nothing);
        // Nothing is made for the screen any more.
        self.drawing = None;
        self.note_opening();
    }

    fn watch(&mut self, watched: Watched) {
        if std::mem::replace(&mut self.watched, watched) != watched {
            self.backend.send(Command::Watch(watched));
        }
    }

    /// Has the covers made that the library shows, one at a time while it is in front.
    fn make_covers(&mut self, context: &egui::Context) {
        if self.active.is_some() || self.ui.settings.is_some() {
            self.stop_cover();
            return;
        }
        let now = Instant::now();
        if let Some(request) = self.ui.covers.next(now) {
            self.backend.send(Command::Cover(request));
        } else if let Some(wait) = self.ui.covers.wait(now) {
            context.request_repaint_after(wait);
        }
    }

    fn stop_cover(&mut self) {
        if self.ui.covers.stop() {
            self.backend.send(Command::StopCover);
        }
    }

    /// Draws the tab in front into the board texture. True when the next frame would show more of
    /// it ([`Painter::draw_board`]).
    pub fn draw_board(
        &mut self,
        gpu: &Gpu,
        painter: &mut Painter,
        canvas: egui::Rect,
        pixels_per_point: f64,
        screen: (u32, u32),
    ) -> bool {
        let elsewhere = self.others().map(Tab::picture_bytes).sum();
        let Some(tab) = self.active.and_then(|index| self.tabs.get_mut(index)) else {
            return false;
        };
        self.moving = self.looked.replace(tab.camera) != Some(tab.camera);
        // Whole pixels, from edge to edge: the picture is painted texel by texel.
        let device = |at: f32| (f64::from(at) * pixels_per_point).round() as i32;
        let side = |from: f32, to: f32| (device(to) - device(from)).max(1) as u32;
        let view = BoardView {
            camera: tab.camera,
            at: (device(canvas.left()), device(canvas.top())),
            size: (
                side(canvas.left(), canvas.right()),
                side(canvas.top(), canvas.bottom()),
            ),
            pixels_per_point,
            collapse_below_px: crate::lod::collapse_below_px(self.settings.detail, screen),
        };
        painter.pictures_elsewhere(elsewhere);
        let more = painter.draw_board(gpu, tab, view);
        self.spare_pictures(PICTURES_KEPT);
        more
    }

    /// The tabs that are not in front.
    fn others(&self) -> impl Iterator<Item = &Tab> {
        let tabs = self.tabs.iter().enumerate();
        let others = tabs.filter(|(index, _)| Some(*index) != self.active);
        others.map(|(_, tab)| tab)
    }

    /// Has all tabs together keep no more than `kept` bytes of pictures for effects, unless the one in front has
    /// as much alone. The others get theirs again when they are in front.
    fn spare_pictures(&mut self, kept: usize) {
        let there: usize = self.tabs.iter().map(Tab::picture_bytes).sum();
        if there > kept {
            self.others().for_each(Tab::drop_pictures);
        }
    }

    /// Saves the session, then stops the backend and waits for it (within its own limits).
    pub fn quit(&mut self) {
        self.end(true);
    }

    /// The same for an app that cannot go on. A project that never got to the screen may be the
    /// reason, so the next launch hears of it.
    pub fn quit_after_failure(&mut self) {
        self.end(false);
    }

    fn end(&mut self, is_wanted: bool) {
        let unrestored = self
            .session
            .take()
            .filter(|session| !session.tabs.is_empty());
        // Nothing ran this time: keep the tabs of the last run.
        let session = unrestored.unwrap_or_else(|| Session {
            connection: Session::connection(&self.settings),
            tabs: self.tabs.iter().map(Tab::saved).collect(),
            active: self
                .active
                .and_then(|index| self.tabs.get(index))
                .map(|tab| tab.project.clone()),
            window: self.window,
            dev_mode: self.ui.dev_mode,
        });
        if let Err(error) = session.save(&self.config_dir) {
            eprintln!("session: {error}");
        }
        // Nobody was told of what the last run left: it is for the next launch still.
        if is_wanted && self.left.is_none() {
            self.opening.clear();
        }
        self.backend.send(Command::Quit);
        self.backend.join();
        self.save_last_own();
    }
}
