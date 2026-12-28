//! The app without its window: state, what backend messages do to it, and what the shell's
//! actions start. The window (`app.rs`) and the offscreen check (`examples/shell_snapshot.rs`)
//! drive the same code.
use crate::{
    backend::{Backend, Command, Live, Message},
    board::Camera,
    lod::Preset,
    login::Login,
    recent::{self, Recent},
    render::{BoardView, Gpu, Painter},
    service::{Applied, ApplyError, Status},
    session::Session,
    settings::{Draft, Mode, Settings},
    source::{Export, ProjectRef, SourceError},
    tab::Tab,
    ui::{self, Action, Pick, Problem, Section, SettingsForm, Shell, UiState},
};
use fagent_paint_vello::vello_common::TextureId as ImageId;
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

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
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    pub ui: UiState,
    /// The saved session until the first connection is up.
    session: Option<Session>,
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
    /// The Apply on its way, and what it still does once its settings run and are saved.
    applying: Option<Applying>,
}

struct Applying {
    /// The settings page sent it, and closes with it.
    page: bool,
    /// Launch at login, when it changes.
    login: Option<bool>,
    /// The level of detail that was sent; the board may change it meanwhile.
    detail: Preset,
}

impl Core {
    /// Starts the saved settings on `backend`.
    pub fn new(backend: Backend, config_dir: PathBuf, settings: Settings) -> Self {
        let session = Session::load(&config_dir);
        backend.send(Command::Start(Box::new(Draft::new(settings.clone()))));
        Self {
            recent: Recent::load(&config_dir),
            config_dir,
            backend,
            status: Status::default(),
            running: false,
            problem: None,
            projects: None,
            tabs: Vec::new(),
            active: None,
            ui: UiState::default(),
            window: session.window,
            session: Some(session),
            settings,
            looked: None,
            moving: false,
            in_library: false,
            images: HashMap::new(),
            clipboard: None,
            login: Login::unavailable("Not available in this run"),
            applying: None,
        }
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
                if result == Ok(Applied::Switched) {
                    self.close_all(gpu.map(|(_, painter)| painter));
                    self.ui.covers.clear();
                    self.projects = None;
                }
                match result {
                    Ok(_) => self.applied(saved),
                    Err(error) => self.failed(Problem::Apply(error)),
                }
            }
            Message::Rejected(message) => self.failed(Problem::Rejected(message)),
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
            Message::Snapshot {
                project,
                document,
                json,
            } => {
                if let Some(tab) = self.tab(&project) {
                    tab.receive(document, json);
                }
            }
            Message::Live { project, live } => self.live(&project, live),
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
                let Some(index) = self.position(&project) else {
                    return;
                };
                let source = image.zip(gpu).map(|(image, (gpu, painter))| {
                    let (source, id) = painter.upload(gpu, &image);
                    self.images.entry(project).or_default().push(id);
                    source
                });
                self.tabs[index].image(resource, source);
            }
            Message::Tested { id, test } => {
                if let Some(form) = &mut self.ui.settings {
                    form.tested(id, test);
                }
            }
            Message::Exported { export, result } => {
                self.ui.exporting = None;
                let format = export.format.name();
                self.ui.notices.push(match result {
                    Ok(path) => format!("{format} saved to {}", path.display()),
                    Err(message) => format!("{format} export failed: {message}"),
                });
            }
            Message::Stopped => {}
        }
    }

    fn applied(&mut self, saved: Option<Box<Settings>>) {
        self.running = true;
        self.problem = None;
        if let Some(settings) = saved {
            self.saved(*settings);
        }
        self.restore();
    }

    fn saved(&mut self, settings: Settings) {
        let now = self.settings.detail;
        self.settings = settings;
        let Some(Applying {
            page,
            login,
            detail,
        }) = self.applying.take()
        else {
            self.ui.settings = None;
            return;
        };
        if now != detail {
            self.set_detail(now);
        }
        match (login.map(|on| self.login.set(on)), &mut self.ui.settings) {
            // The settings run; only the login item is left to try again.
            (Some(Err(error)), Some(form)) => form.failed(error, Vec::new()),
            (Some(Err(error)), None) => self.ui.notices.push(error),
            // The tray's switch: what is typed on the page stays.
            (_, Some(form)) if !page => form.switched(self.settings.mcp.enabled),
            _ => self.ui.settings = None,
        }
    }

    fn failed(&mut self, problem: Problem) {
        let detail = self.settings.detail;
        let sent = self.applying.take();
        if sent.is_some_and(|sent| sent.detail != detail) {
            // The backend may have put back the file from before this was chosen.
            self.set_detail(detail);
        }
        let text = match &problem {
            Problem::Apply(error) => error.to_string(),
            Problem::Rejected(message) => message.clone(),
        };
        match &mut self.ui.settings {
            Some(form) if form.is_applying() => {
                let servers = match &problem {
                    Problem::Apply(ApplyError::Locked { servers, .. }) => servers.clone(),
                    _ => Vec::new(),
                };
                form.failed(text, servers);
            }
            // At launch the project list explains what blocks it, unless something runs.
            _ if self.running => self.ui.notices.push(text),
            _ => {}
        }
        self.problem = Some(problem);
    }

    /// Opens the saved tabs once, when the same database or server is up.
    fn restore(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        if !self.settings.restore_session
            || session.connection != Session::connection(&self.settings)
        {
            return;
        }
        for saved in session.tabs {
            if self.position(&saved.project).is_none() {
                self.backend.send(Command::Open(saved.project.clone()));
                self.tabs.push(Tab::restored(saved));
            }
        }
        self.active = session.active.and_then(|id| self.position(&id));
    }

    fn live(&mut self, project: &str, live: Live) {
        let Some(index) = self.position(project) else {
            return;
        };
        let tab = &mut self.tabs[index];
        if let Live::Lost(error) = &live {
            if error.code == "PROJECT_NOT_FOUND" && tab.document().is_none() {
                // A restored tab whose project was deleted since.
                let notice = format!("“{}” no longer exists; its tab was closed.", tab.name());
                self.ui.notices.push(notice);
                self.close(index, None);
                return;
            }
        }
        tab.set_live(live);
    }

    fn position(&self, project: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.project == project)
    }

    fn tab(&mut self, project: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.project == project)
    }

    pub fn open(&mut self, project: ProjectRef) {
        let connection = Session::connection(&self.settings);
        self.recent
            .opened(&connection, &project.project_id, recent::now());
        if let Err(error) = self.recent.save(&self.config_dir) {
            eprintln!("recent projects: {error}");
        }
        let index = self.position(&project.project_id).unwrap_or_else(|| {
            self.backend.send(Command::Open(project.project_id.clone()));
            self.tabs.push(Tab::new(project.project_id, project.name));
            self.tabs.len() - 1
        });
        self.active = Some(index);
    }

    /// Closes a tab; the one to its left comes to the front, else the next one.
    pub fn close(&mut self, index: usize, painter: Option<&mut Painter>) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        self.backend.send(Command::Close(tab.project.clone()));
        self.release(&tab.project, painter);
        self.active = front_after(self.active, index, self.tabs.len());
    }

    /// Closes the settings page or the tab in front. False when that is the library.
    pub fn close_front(&mut self, painter: Option<&mut Painter>) -> bool {
        if self.ui.settings.take().is_some() {
            return true;
        }
        let Some(index) = self.active else {
            return false;
        };
        self.close(index, painter);
        true
    }

    fn close_all(&mut self, mut painter: Option<&mut Painter>) {
        for tab in std::mem::take(&mut self.tabs) {
            self.release(&tab.project, painter.as_deref_mut());
        }
        self.active = None;
    }

    /// The GPU is a new one: images and covers are fetched again, scenes are kept.
    pub fn gpu_replaced(&mut self) {
        self.images.clear();
        for tab in &mut self.tabs {
            tab.forget_images();
        }
        self.stop_cover();
        self.ui.covers.clear();
    }

    fn release(&mut self, project: &str, painter: Option<&mut Painter>) {
        let images = self.images.remove(project).unwrap_or_default();
        if let Some(painter) = painter {
            for image in images {
                painter.release_image(image);
            }
        }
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
            Action::Close(index) => self.close(index, painter),
            Action::Reload(index) => {
                if let Some(tab) = self.tabs.get_mut(index) {
                    tab.retry();
                    self.backend.send(Command::Reload(tab.project.clone()));
                }
            }
            Action::Send(command) => self.backend.send(command),
            Action::Settings(section) => self.show_settings(section),
            Action::Apply { draft, login } => {
                self.applying = Some(Applying {
                    page: true,
                    login,
                    detail: draft.settings.detail,
                });
                self.backend.send(Command::Apply(draft));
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
            Action::Retry => {
                let draft = Draft::new(self.settings.clone());
                self.projects = None;
                self.problem = None;
                self.backend.send(Command::Start(Box::new(draft)));
            }
            // The window's own: `App` answers them.
            Action::Pick(_) | Action::Window(_) => {}
        }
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
        }
    }

    fn export(&mut self, mut export: Export, path: PathBuf) {
        // A dialog can be opened twice where it does not block the window.
        if self.ui.exporting.is_some() {
            let notice = "Another export is still running. Try again when it is done.";
            return self.ui.notices.push(notice.into());
        }
        // The project may have moved on while the dialog was open; only the latest revision
        // can be exported, and it is what the board shows now.
        let tab = self.tabs.iter().find(|tab| tab.project == export.project);
        if let Some(document) = tab.and_then(Tab::document) {
            export.revision = document.revision;
        }
        self.ui.exporting = Some(export.clone());
        self.backend.send(Command::Export { export, path });
    }

    pub fn show_settings(&mut self, section: Section) {
        match &mut self.ui.settings {
            Some(form) => form.focus(section),
            None => {
                let form = SettingsForm::new(&self.settings, self.login.state(), section);
                self.ui.settings = Some(form);
            }
        }
    }

    fn apply(&mut self, settings: Settings) {
        // `settings` are from before an Apply that is still on its way, and would undo it.
        if self.applying.is_some() {
            return;
        }
        self.applying = Some(Applying {
            page: false,
            login: None,
            detail: settings.detail,
        });
        let draft = Draft::new(settings);
        self.backend.send(Command::Apply(Box::new(draft)));
    }

    /// A setting of the viewer alone: nothing that runs has to change for it.
    fn set_detail(&mut self, detail: Preset) {
        self.settings.detail = detail;
        if let Err(error) = self.settings.save(&self.config_dir) {
            let notice = format!("Settings could not be saved: {error}");
            self.ui.notices.push(notice);
        }
    }

    /// The tray's "Turn MCP on/off".
    pub fn toggle_mcp(&mut self) {
        let mut settings = self.settings.clone();
        settings.mcp.enabled = self.status.listener.is_none();
        self.apply(settings);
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
                .and_then(|document| document.media_type(&resource.id))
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
    pub fn build(
        &mut self,
        ui: &mut egui::Ui,
        renderer: &str,
        actions: &mut Vec<Action>,
    ) -> Option<egui::Rect> {
        let shell = Shell {
            tabs: &mut self.tabs,
            active: self.active,
            projects: self.projects.as_ref(),
            opened: self.recent.on(&Session::connection(&self.settings)),
            status: &self.status,
            running: self.running,
            problem: self.problem.as_ref(),
            settings: &self.settings,
            state: &mut self.ui,
            renderer,
        };
        let context = ui.ctx().clone();
        let canvas = ui::build(ui, shell, actions);
        let in_library = self.active.is_none() && self.ui.settings.is_none();
        if in_library && !self.in_library {
            self.backend.send(Command::List);
        }
        self.in_library = in_library;
        self.make_covers(&context);
        canvas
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

    /// Draws the tab in front into the board texture.
    pub fn draw_board(
        &mut self,
        gpu: &Gpu,
        painter: &mut Painter,
        canvas: egui::Rect,
        pixels_per_point: f64,
        screen: (u32, u32),
    ) {
        let Some(tab) = self.active.and_then(|index| self.tabs.get_mut(index)) else {
            return;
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
        painter.draw_board(gpu, tab, view);
    }

    /// Saves the session, then stops the backend and waits for it (within its own limits).
    pub fn quit(&mut self) {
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
        });
        if let Err(error) = session.save(&self.config_dir) {
            eprintln!("session: {error}");
        }
        self.backend.send(Command::Quit);
        self.backend.join();
    }
}

/// The tab in front after the one at `closed` is gone and `left` remain: the same project, or
/// the one that takes the closed one's place, so its close button comes under the pointer.
pub(crate) fn front_after(front: Option<usize>, closed: usize, left: usize) -> Option<usize> {
    let front = front?;
    let front = if front > closed { front - 1 } else { front };
    Some(front.min(left.checked_sub(1)?))
}
