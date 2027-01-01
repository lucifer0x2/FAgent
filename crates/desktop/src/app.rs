//! The winit application: one window that is hidden, never destroyed, on close; the shared GPU;
//! egui's window state; and the tray. `hide`, `show` and `quit` are the only paths for the
//! close button, the shortcuts, the tray and a second launch.
pub use crate::tray::AppCommand;
use crate::{
    backend::Message,
    core::{Core, Pass},
    instance::Instance,
    pace::Pace,
    paths, platform,
    pointer::{Heard, Pointer},
    render::{self, Gpu, Painter},
    scroll::{Latch, Trackpad},
    tray::Tray,
    ui::{self, Action, Pick, Section, WindowAction},
};
use egui_winit::accesskit_winit;
use revival::{Revival, Turn};
use std::{panic::resume_unwind, path::PathBuf, sync::Arc, time::Instant};
use tray_icon::menu::MenuEvent;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, KeyEvent, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, ModifiersState},
    window::{CursorIcon, Fullscreen, Window, WindowId},
};

mod dock;
mod recovery;
mod revival;

const DEFAULT_SIZE: [f64; 2] = [1440.0, 900.0];
/// The title bar buttons' distance from the window's edge (macOS).
const BUTTONS_LEFT: f64 = 20.0;

/// How the app starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    Window,
    /// In the tray only, until it is opened from there or by a second launch.
    Hidden,
}

pub enum UserEvent {
    Backend(Box<Message>),
    Menu(MenuEvent),
    AccessKit(accesskit_winit::Event),
    Command(AppCommand),
    /// A picture is done that the board shows.
    Picture,
    /// A system dialog closed.
    Picked(Pick, Option<PathBuf>),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// Called for every frame, with the state it shows and what egui was told for it, before it goes to
/// the screen.
pub type OnFrame = Box<dyn FnMut(&Core, &egui::Context)>;

/// Follows the app from outside, to measure it.
pub struct Watch {
    pub frame: OnFrame,
    /// Whether the window follows the screen's clock; without, it is drawn as on systems that
    /// have none.
    pub clock: bool,
}

struct AppWindow {
    window: Arc<Window>,
    pace: Pace,
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    egui: egui_winit::State,
}

impl AppWindow {
    /// A new surface with the settings of the last one.
    fn open_surface(&mut self, gpu: &Gpu) {
        // A window has one at a time.
        self.surface = None;
        match gpu.instance.create_surface(self.window.clone()) {
            Ok(surface) => {
                surface.configure(&gpu.device, &self.config);
                self.surface = Some(surface);
            }
            Err(error) => eprintln!("surface: {error}"),
        }
    }
}

/// The GPU half, made with the first window, and again when [`Revival`] says so.
struct Graphics {
    gpu: Gpu,
    painter: Painter,
}

impl Graphics {
    /// Also returns the window's surface and its settings. `proxy` is told when there is more to draw.
    fn new(
        window: &Arc<Window>,
        proxy: &EventLoopProxy<UserEvent>,
    ) -> Result<(Self, wgpu::Surface<'static>, wgpu::SurfaceConfiguration), String> {
        let instance = render::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| error.to_string())?;
        let gpu = Gpu::new(instance, Some(&surface))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("The window cannot be drawn on this GPU")?;
        config.format = config.format.remove_srgb_suffix();
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let mut painter = Painter::new(&gpu, config.format);
        let proxy = proxy.clone();
        painter.wake_with(Arc::new(move || {
            let _ = proxy.send_event(UserEvent::Picture);
        }));
        Ok((Self { painter, gpu }, surface, config))
    }
}

pub struct App {
    core: Core,
    instance: Option<Instance>,
    proxy: EventLoopProxy<UserEvent>,
    context: egui::Context,
    /// A screen reader or the like asked for the window's tree.
    reader: bool,
    window: Option<AppWindow>,
    graphics: Option<Graphics>,
    tray: Option<Tray>,
    launch: Launch,
    hidden: bool,
    /// The tray asked for a change that is on its way.
    asked: bool,
    modifiers: ModifiersState,
    pointer: Pointer,
    latch: Latch,
    trackpad: Trackpad,
    revival: Revival,
    dock: dock::Picture,
    /// When egui asked for a later repaint.
    repaint_at: Option<Instant>,
    /// Why the app could not start or go on; `main` reports it.
    failure: Option<String>,
    watch: Option<Watch>,
}

pub fn event_loop(launch: Launch) -> Result<EventLoop<UserEvent>, String> {
    let mut builder = EventLoop::with_user_event();
    if launch == Launch::Hidden {
        platform::start_hidden(&mut builder);
    }
    builder.build().map_err(|error| error.to_string())
}

/// Runs the app until it quits; returns its last state. It lets go of `instance` as soon as
/// another one can start.
pub fn run(
    event_loop: EventLoop<UserEvent>,
    core: Core,
    launch: Launch,
    instance: Option<Instance>,
) -> Result<Core, String> {
    run_watched(event_loop, core, launch, instance, None)
}

/// [`run`], followed by `watch`.
pub fn run_watched(
    event_loop: EventLoop<UserEvent>,
    core: Core,
    launch: Launch,
    instance: Option<Instance>,
    watch: Option<Watch>,
) -> Result<Core, String> {
    let proxy = event_loop.create_proxy();
    let menu = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = menu.send_event(UserEvent::Menu(event));
    })));
    let reopen = proxy.clone();
    platform::on_reopen(move || {
        let _ = reopen.send_event(UserEvent::Command(AppCommand::Open));
    });
    let context = egui::Context::default();
    ui::install(&context);
    let mut app = App {
        core,
        instance,
        proxy,
        context,
        reader: false,
        window: None,
        graphics: None,
        tray: None,
        launch,
        hidden: false,
        asked: false,
        modifiers: ModifiersState::default(),
        pointer: Pointer::default(),
        latch: Latch::default(),
        trackpad: Trackpad::default(),
        revival: Revival::default(),
        dock: dock::Picture::default(),
        repaint_at: None,
        failure: None,
        watch,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|error| error.to_string())?;
    match app.failure {
        None => Ok(app.core),
        Some(failure) => {
            if app.window.is_some() {
                // It has closed by itself.
                let reason = format!("{failure}. Your tabs are saved.");
                explain("FAgent had to close", &reason);
            } else if app.watch.is_none() && !paths::is_isolated() {
                explain(NO_START, &failure);
            }
            Err(failure)
        }
    }
}

/// The title of [`explain`] for an app that never opened its window.
pub const NO_START: &str = "FAgent could not start";

/// Says why the app does not run where it can be read: nobody sees the output of an app that was
/// started from the desktop or at login.
pub fn explain(title: &str, reason: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(reason)
        .show();
}

impl App {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let [width, height] = self.core.window.unwrap_or(DEFAULT_SIZE);
        let attributes = Window::default_attributes()
            .with_title("FAgent")
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(980.0, 600.0))
            .with_visible(false);
        let window = event_loop
            .create_window(platform::own_title_bar(attributes))
            .map_err(|error| error.to_string())?;
        platform::keep_presses(&window);
        let window = Arc::new(window);
        let (graphics, surface, config) = Graphics::new(&window, &self.proxy)?;
        let mut egui = recovery::egui_state(&self.context, &window, event_loop, &graphics.gpu);
        egui.init_accesskit(event_loop, &window, self.proxy.clone());
        platform::place_buttons(&window, BUTTONS_LEFT, ui::TITLE_BAR);
        // The first question takes three frames' time, which no move has to wait for.
        platform::pointer(&window);
        self.graphics = Some(graphics);
        let clock = self.watch.as_ref().is_none_or(|watch| watch.clock);
        self.window = Some(AppWindow {
            pace: Pace::new(&window, clock),
            window,
            surface: Some(surface),
            config,
            egui,
        });
        match self.launch {
            Launch::Hidden if self.tray.is_some() => self.hide(),
            // Without a tray nothing could open the window.
            Launch::Hidden => self.show(),
            Launch::Window => {
                if let Some(win) = &self.window {
                    win.window.set_visible(true);
                }
            }
        }
        Ok(())
    }

    /// Hides the window and frees its surface and the board texture. Tabs, models, cameras and
    /// the listener stay as they are.
    fn hide(&mut self) {
        let (Some(win), Some(graphics)) = (&mut self.window, &mut self.graphics) else {
            return;
        };
        self.core.hidden();
        // A button that is down may come up without a word.
        self.pointer.let_go();
        if self.tray.is_none() {
            // Nothing could bring a hidden window back except a second launch.
            win.window.set_minimized(true);
            return;
        }
        win.window.set_visible(false);
        win.surface = None;
        if !self.revival.is_due() {
            graphics.painter.release_board(&graphics.gpu);
        }
        platform::set_hidden(true);
        self.dock.hidden(Instant::now());
        self.hidden = true;
    }

    fn show(&mut self) {
        let (Some(win), Some(graphics)) = (&mut self.window, &self.graphics) else {
            return;
        };
        platform::set_hidden(false);
        platform::show_app_icon();
        self.dock.shown(Instant::now());
        // Else the next frame makes the GPU half anew, and the surface with it.
        if win.surface.is_none() && !self.revival.is_due() {
            win.open_surface(&graphics.gpu);
        }
        win.window.set_visible(true);
        win.window.set_minimized(false);
        win.window.focus_window();
        win.pace.want();
        self.hidden = false;
    }

    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.exit();
    }

    /// What the app is to know of an event: see [`Pointer`].
    fn hear(&mut self, event: WindowEvent) -> Heard {
        let Some(win) = &self.window else {
            return [Some(event), None];
        };
        let is_in_front = |at| platform::is_in_front(&win.window, at);
        self.pointer.hear(event, Instant::now(), is_in_front)
    }

    /// Whether the window is still, or again, in front of a pointer that rests.
    fn look(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        let Some(win) = self.window.as_ref().filter(|_| !self.hidden) else {
            return;
        };
        let is_in_front = |at| platform::is_in_front(&win.window, at);
        let find = || platform::pointer(&win.window);
        if let Some(event) = self.pointer.look(now, is_in_front, find) {
            self.handle(event_loop, event);
        }
    }

    /// An event of the window, once the app is to know of it.
    fn handle(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match &event {
            WindowEvent::CloseRequested => return self.hide(),
            WindowEvent::RedrawRequested => return self.redraw(event_loop),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, .. } if self.shortcut(event) => return,
            _ => {}
        }
        let (Some(win), Some(graphics)) = (&mut self.window, &self.graphics) else {
            return;
        };
        if let WindowEvent::Resized(size) = &event {
            win.config.width = size.width.max(1);
            win.config.height = size.height.max(1);
            if let Some(surface) = &win.surface {
                surface.configure(&graphics.gpu.device, &win.config);
            }
            // In full screen it is the screen's, which is no size to open a window with. winit
            // sets that state before the window grows and clears it after it has shrunk.
            if win.window.fullscreen().is_none() {
                let logical: LogicalSize<f64> = size.to_logical(win.window.scale_factor());
                self.core.window = Some([logical.width, logical.height]);
            }
        }
        let response = win.egui.on_window_event(&win.window, &event);
        if matches!(
            event,
            WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::PinchGesture { .. }
        ) {
            win.pace.step();
        }
        if response.repaint {
            self.request_redraw();
        }
    }

    fn request_redraw(&self) {
        if let Some(win) = self.window.as_ref().filter(|_| !self.hidden) {
            win.pace.want();
        }
    }

    fn receive(&mut self, message: Message) {
        let answered = matches!(message, Message::Applied { .. } | Message::Rejected(_));
        let gpu = self
            .graphics
            .as_mut()
            .map(|graphics| (&graphics.gpu, &mut graphics.painter));
        self.core.receive(message, gpu);
        if answered {
            if let Some(tray) = &self.tray {
                tray.show(&self.core.status, self.core.is_local());
            }
            // "Turn MCP on" from the tray failed: say why where it can be read.
            let failed = std::mem::take(&mut self.asked) && self.core.problem().is_some();
            if self.hidden && (failed || self.core.port_problem()) {
                self.show();
            }
        }
        self.request_redraw();
    }

    fn command(&mut self, event_loop: &ActiveEventLoop, command: AppCommand) {
        match command {
            AppCommand::Open => self.show(),
            AppCommand::Hide => self.hide(),
            AppCommand::CopyMcpUrl => {
                self.core.act(ui::Action::CopyMcpUrl, None);
                self.copy();
            }
            AppCommand::ToggleMcp => {
                self.asked = true;
                self.core.toggle_mcp();
            }
            AppCommand::Settings => {
                self.core.show_settings(Section::Connection);
                self.show();
            }
            AppCommand::Quit => self.quit(event_loop),
        }
    }

    fn copy(&mut self) {
        if let (Some(text), Some(win)) = (self.core.take_clipboard(), &mut self.window) {
            win.egui.set_clipboard_text(text);
        }
    }

    /// Cmd/Ctrl + W, comma, 0 and 9; true when the key was used.
    fn shortcut(&mut self, event: &KeyEvent) -> bool {
        let command = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };
        if !command || event.state != ElementState::Pressed {
            return false;
        }
        if self.core.ui.memory.is_asking() {
            // No key passes a question.
            return true;
        }
        let Key::Character(key) = &event.logical_key else {
            return false;
        };
        match key.as_str() {
            // Held a little too long, it would close the next tab, and then hide the window.
            "w" if event.repeat => {}
            "w" => {
                let painter = self.graphics.as_mut().map(|g| &mut g.painter);
                if !self.core.close_front(painter) {
                    self.hide();
                }
            }
            "," => self.core.show_settings(Section::Connection),
            _ => return false,
        }
        self.request_redraw();
        true
    }

    /// Makes everything on the GPU anew. Tabs, models and cameras stay; images and covers are
    /// fetched again.
    fn revive(&mut self, event_loop: &ActiveEventLoop) {
        let Some(win) = &mut self.window else {
            return;
        };
        let now = Instant::now();
        match self.revival.turn(now) {
            Turn::Now => {}
            Turn::At(next) => {
                self.repaint_at = Some(next);
                return;
            }
            Turn::Never => {
                self.failure = Some("The GPU was lost and could not be set up again".into());
                return event_loop.exit();
            }
        }
        win.surface = None;
        match Graphics::new(&win.window, &self.proxy) {
            Ok((graphics, surface, config)) => {
                let side = graphics.gpu.device.limits().max_texture_dimension_2d;
                win.egui.set_max_texture_side(side as usize);
                (win.surface, win.config) = (Some(surface), config);
                self.graphics = Some(graphics);
                self.revival.done();
                self.core.gpu_replaced();
                ui::resend_textures(&self.context);
                win.pace.want();
            }
            Err(error) => {
                eprintln!("GPU: {error}");
                self.revival.lost();
                self.repaint_at = Some(now + revival::EVERY);
            }
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(win) = &self.window {
            win.pace.begin();
        }
        if self.hidden {
            return;
        }
        let gone = |graphics: &Graphics| graphics.gpu.is_lost();
        let is_lost = self.graphics.as_ref().is_some_and(gone);
        let has_surface = |win: &AppWindow| win.surface.is_some();
        let has_surface = self.window.as_ref().is_none_or(has_surface);
        if self.revival.check(is_lost, has_surface) {
            return self.revive(event_loop);
        }
        let (Some(win), Some(graphics)) = (&mut self.window, &mut self.graphics) else {
            return;
        };
        let Some(surface) = &win.surface else {
            return;
        };
        let Graphics { gpu, painter } = graphics;
        self.core.ui.fullscreen = win.window.fullscreen().is_some();
        if !self.core.ui.fullscreen {
            platform::place_buttons(&win.window, BUTTONS_LEFT, ui::TITLE_BAR);
        }
        let mut more = self.core.load();
        let mut input = win.egui.take_egui_input(&win.window);
        let now = input.time.unwrap_or_default();
        self.latch.hold(&self.context, &mut input.events, now);
        self.trackpad.arrange(&mut input.events, now);
        let Pass {
            output,
            actions,
            canvas,
        } = match self.core.pass(&self.context, input) {
            Ok(Some(pass)) => pass,
            Ok(None) => return self.renew(event_loop, now),
            Err(panic) => resume_unwind(panic),
        };
        win.egui
            .handle_platform_output(&win.window, output.platform_output);
        if self.pointer.is_covered() {
            // egui leaves the last one, which macOS may show over a picture of the window.
            win.window.set_cursor(CursorIcon::Default);
        }
        let ppp = output.pixels_per_point;
        let screen = win
            .window
            .current_monitor()
            .map_or((win.config.width, win.config.height), |monitor| {
                monitor.size().into()
            });
        if let Some(watch) = &mut self.watch {
            (watch.frame)(&self.core, &self.context);
        }
        let front = self.core.front();
        let drawn = gpu.draw(|| {
            // What a damaged project has egui draw can be just as odd as its board.
            let jobs = self.context.tessellate(output.shapes, ppp);
            if let Some(canvas) = canvas {
                more |= self
                    .core
                    .draw_board(gpu, painter, canvas, f64::from(ppp), screen);
            }
            painter.textures(gpu, &output.textures_delta);
            present(gpu, painter, surface, &win.config, &jobs, ppp)
        });
        let is_broken = drawn.is_err();
        let drawn = drawn.unwrap_or_else(|panic| match self.core.blame(front, panic) {
            Ok(()) => None,
            Err(panic) => resume_unwind(panic),
        });
        // The next frame starts with a new GPU when this one was lost, or what draws is broken.
        let shown = drawn.filter(|_| !gpu.is_lost()).unwrap_or(Shown::No);
        painter.free_textures(output.textures_delta);
        if is_broken {
            win.surface = None;
            self.revival.broke();
        }
        match shown {
            Shown::Yes => self.core.shown(canvas.is_some()),
            Shown::Lost => win.open_surface(gpu),
            Shown::No => {}
        }

        let acted = !actions.is_empty();
        for action in actions {
            match action {
                Action::Window(action) => {
                    window_action(&win.window, action);
                    if action == WindowAction::Drag {
                        // The system keeps the button's release for itself.
                        let at = self.context.input(|input| input.pointer.interact_pos());
                        let release = egui::Event::PointerButton {
                            pos: at.unwrap_or_default(),
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        };
                        win.egui.egui_input_mut().events.push(release);
                        self.pointer.let_go();
                    }
                }
                Action::Pick(pick) => ask(&win.window, &self.proxy, pick),
                action => self.core.act(action, (!is_broken).then_some(&mut *painter)),
            }
        }
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|viewport| viewport.repaint_delay);
        self.repaint_at = None;
        if more {
            win.pace.load();
        } else if shown != Shown::Yes || acted || delay.is_some_and(|delay| delay.is_zero()) {
            win.pace.want();
        } else if let Some(delay) = delay {
            // Later (cursor blink, tooltips); `Duration::MAX` is never.
            self.repaint_at = Instant::now().checked_add(delay);
        }
        self.copy();
    }
}

fn window_action(window: &Window, action: WindowAction) {
    match action {
        WindowAction::Drag => {
            if let Err(error) = window.drag_window() {
                eprintln!("window: {error}");
            }
        }
        WindowAction::Zoom => window.set_maximized(!window.is_maximized()),
        WindowAction::Fullscreen => window.set_fullscreen(match window.fullscreen() {
            Some(_) => None,
            None => Some(Fullscreen::Borderless(None)),
        }),
    }
}

/// Opens a system dialog. It is started here, as macOS wants it, and awaited on its own
/// thread, so the event loop is never entered twice.
fn ask(window: &Window, proxy: &EventLoopProxy<UserEvent>, pick: Pick) {
    let dialog = rfd::AsyncFileDialog::new().set_parent(window);
    let proxy = proxy.clone();
    let send = move |pick, file: Option<rfd::FileHandle>| {
        let path = file.map(|file| file.path().to_owned());
        let _ = proxy.send_event(UserEvent::Picked(pick, path));
    };
    match &pick {
        Pick::DataFolder(from) => {
            let answer = dialog.set_directory(from).pick_folder();
            std::thread::spawn(move || send(pick, pollster::block_on(answer)));
        }
        Pick::AgentFolder(_) => {
            let dialog = match paths::home() {
                Some(home) => dialog.set_directory(home),
                None => dialog,
            };
            let answer = dialog.pick_folder();
            std::thread::spawn(move || send(pick, pollster::block_on(answer)));
        }
        Pick::AgentProgram(_) => {
            let answer = dialog.pick_file();
            std::thread::spawn(move || send(pick, pollster::block_on(answer)));
        }
        Pick::Export(export) => {
            let format = export.format;
            let answer = dialog
                .add_filter(format.name(), &[format.extension()])
                .set_file_name(&export.file_name)
                .save_file();
            std::thread::spawn(move || send(pick, pollster::block_on(answer)));
        }
    }
}

/// What became of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// It is on screen, or nobody could see it.
    Yes,
    /// It must be repeated.
    No,
    /// The same, on a new surface.
    Lost,
}

/// Paints into the window.
fn present(
    gpu: &Gpu,
    painter: &mut Painter,
    surface: &wgpu::Surface<'_>,
    config: &wgpu::SurfaceConfiguration,
    jobs: &[egui::ClippedPrimitive],
    pixels_per_point: f32,
) -> Shown {
    use wgpu::CurrentSurfaceTexture as Current;
    let frame = match surface.get_current_texture() {
        Current::Success(frame) | Current::Suboptimal(frame) => frame,
        Current::Outdated => {
            surface.configure(&gpu.device, config);
            return Shown::No;
        }
        Current::Lost => return Shown::Lost,
        // The window redraws when it is exposed again.
        Current::Occluded | Current::Timeout => return Shown::Yes,
        // This may be the first a lost GPU tells.
        _ if gpu.is_lost() => return Shown::No,
        other => {
            eprintln!("surface: {other:?}");
            return Shown::Yes;
        }
    };
    let target = frame.texture.create_view(&Default::default());
    let size = [config.width, config.height];
    painter.paint(gpu, &target, size, jobs, pixels_per_point);
    gpu.queue.present(frame);
    Shown::Yes
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init {
            platform::show_app_icon();
            self.dock.shown(Instant::now());
            match Tray::new() {
                Ok(tray) => self.tray = Some(tray),
                Err(error) => eprintln!("tray: {error}"),
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Err(error) = self.create(event_loop) {
                self.failure = Some(error);
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Backend(message) => self.receive(*message),
            UserEvent::Command(command) => self.command(event_loop, command),
            UserEvent::Picture => self.request_redraw(),
            UserEvent::Picked(pick, path) => {
                self.core.picked(pick, path);
                self.request_redraw();
            }
            UserEvent::Menu(event) => {
                if let Some(command) = self.tray.as_ref().and_then(|tray| tray.command(&event)) {
                    self.command(event_loop, command);
                }
            }
            UserEvent::AccessKit(event) => {
                let Some(win) = &mut self.window else { return };
                match event.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => {
                        self.reader = true;
                        self.context.enable_accesskit();
                    }
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        win.egui.on_accesskit_action_request(request);
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                        self.reader = false;
                        self.context.disable_accesskit();
                    }
                }
                self.request_redraw();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        for event in self.hear(event).into_iter().flatten() {
            self.handle(event_loop, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.repaint_at.is_some_and(|at| at <= now) {
            self.repaint_at = None;
            self.request_redraw();
        }
        if self.dock.is_due(now) {
            platform::show_app_icon();
        }
        self.look(event_loop, now);
        let due = self.window.as_ref().and_then(|win| win.pace.wake());
        let later = [due, self.dock.next(), self.pointer.due()];
        let wake = self
            .repaint_at
            .into_iter()
            .chain(later.into_iter().flatten())
            .min();
        event_loop.set_control_flow(match wake.filter(|_| !self.hidden) {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }

    /// Reached by the tray, the app menu's Quit (Cmd+Q) and logout alike.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Nothing asked of this app is carried out any more.
        let instance = self.instance.take();
        if let Some(instance) = &instance {
            instance.leave();
        }
        self.tray = None;
        if let Some(win) = &self.window {
            win.window.set_visible(false);
        }
        match self.failure {
            None => self.core.quit(),
            Some(_) => self.core.quit_after_failure(),
        }
        // Another one can start, also while this one still says why it closed.
        drop(instance);
    }
}
