//! The winit application: one window that is hidden, never destroyed, on close; the shared GPU;
//! egui's window state; and the tray. `hide`, `show` and `quit` are the only paths for the
//! close button, the shortcuts, the tray and a second launch.
pub use crate::tray::AppCommand;
use crate::{
    backend::Message,
    core::Core,
    platform,
    render::{self, Gpu, Painter},
    scroll::Trackpad,
    tray::Tray,
    ui::{self, Action, Pick, Section, WindowAction},
};
use egui_winit::accesskit_winit;
use std::{path::PathBuf, sync::Arc, time::Instant};
use tray_icon::menu::MenuEvent;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, KeyEvent, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, ModifiersState},
    window::{Fullscreen, Window, WindowId},
};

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
    /// A system dialog closed.
    Picked(Pick, Option<PathBuf>),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

struct AppWindow {
    window: Arc<Window>,
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    egui: egui_winit::State,
}

/// The GPU half, made with the first window.
struct Graphics {
    gpu: Gpu,
    painter: Painter,
    renderer: String,
}

pub struct App {
    core: Core,
    proxy: EventLoopProxy<UserEvent>,
    context: egui::Context,
    window: Option<AppWindow>,
    graphics: Option<Graphics>,
    tray: Option<Tray>,
    launch: Launch,
    hidden: bool,
    modifiers: ModifiersState,
    trackpad: Trackpad,
    /// When egui asked for a later repaint.
    repaint_at: Option<Instant>,
    /// Why the app could not start; `main` reports it.
    failure: Option<String>,
}

pub fn event_loop(launch: Launch) -> Result<EventLoop<UserEvent>, String> {
    let mut builder = EventLoop::with_user_event();
    if launch == Launch::Hidden {
        platform::start_hidden(&mut builder);
    }
    builder.build().map_err(|error| error.to_string())
}

/// Runs the app until it quits; returns its last state.
pub fn run(event_loop: EventLoop<UserEvent>, core: Core, launch: Launch) -> Result<Core, String> {
    let proxy = event_loop.create_proxy();
    let menu = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = menu.send_event(UserEvent::Menu(event));
    })));
    let context = egui::Context::default();
    ui::install(&context);
    let mut app = App {
        core,
        proxy,
        context,
        window: None,
        graphics: None,
        tray: None,
        launch,
        hidden: false,
        modifiers: ModifiersState::default(),
        trackpad: Trackpad::default(),
        repaint_at: None,
        failure: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|error| error.to_string())?;
    match app.failure {
        None => Ok(app.core),
        Some(failure) => Err(failure),
    }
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
        let mut egui = egui_winit::State::new(
            self.context.clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        egui.init_accesskit(event_loop, &window, self.proxy.clone());
        platform::place_buttons(&window, BUTTONS_LEFT, ui::TITLE_BAR);
        self.graphics = Some(Graphics {
            painter: Painter::new(&gpu, config.format),
            renderer: gpu.describe(),
            gpu,
        });
        self.window = Some(AppWindow {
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
        if self.tray.is_none() {
            // Nothing could bring a hidden window back except a second launch.
            win.window.set_minimized(true);
            return;
        }
        win.window.set_visible(false);
        win.surface = None;
        graphics.painter.release_board(&graphics.gpu);
        platform::set_hidden(true);
        self.hidden = true;
    }

    fn show(&mut self) {
        let (Some(win), Some(graphics)) = (&mut self.window, &self.graphics) else {
            return;
        };
        platform::set_hidden(false);
        if win.surface.is_none() {
            match graphics.gpu.instance.create_surface(win.window.clone()) {
                Ok(surface) => {
                    surface.configure(&graphics.gpu.device, &win.config);
                    win.surface = Some(surface);
                }
                Err(error) => eprintln!("surface: {error}"),
            }
        }
        win.window.set_visible(true);
        win.window.set_minimized(false);
        win.window.focus_window();
        win.window.request_redraw();
        self.hidden = false;
    }

    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.exit();
    }

    fn request_redraw(&self) {
        if let Some(win) = self.window.as_ref().filter(|_| !self.hidden) {
            win.window.request_redraw();
        }
    }

    fn receive(&mut self, message: Message) {
        let status_changed = matches!(message, Message::Applied { .. });
        let gpu = self
            .graphics
            .as_mut()
            .map(|graphics| (&graphics.gpu, &mut graphics.painter));
        self.core.receive(message, gpu);
        if status_changed {
            if let Some(tray) = &self.tray {
                tray.show(&self.core.status, self.core.is_local());
            }
            // "Turn MCP on" from the tray failed: say why where it can be read.
            if self.hidden && self.core.port_problem() {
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
            AppCommand::ToggleMcp => self.core.toggle_mcp(),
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
        let Key::Character(key) = &event.logical_key else {
            return false;
        };
        match key.as_str() {
            "w" => match self.core.active {
                Some(index) => {
                    let painter = self.graphics.as_mut().map(|g| &mut g.painter);
                    self.core.close(index, painter);
                }
                None => self.hide(),
            },
            "," => self.core.show_settings(Section::Connection),
            _ => return false,
        }
        self.request_redraw();
        true
    }

    fn redraw(&mut self) {
        let (Some(win), Some(graphics)) = (&mut self.window, &mut self.graphics) else {
            return;
        };
        let Some(surface) = &win.surface else {
            return;
        };
        let Graphics {
            gpu,
            painter,
            renderer,
        } = graphics;
        self.core.ui.fullscreen = win.window.fullscreen().is_some();
        if !self.core.ui.fullscreen {
            platform::place_buttons(&win.window, BUTTONS_LEFT, ui::TITLE_BAR);
        }
        let more = self.core.load();
        let mut input = win.egui.take_egui_input(&win.window);
        let now = input.time.unwrap_or_default();
        self.trackpad.arrange(&mut input.events, now);
        let board = painter.board();
        let mut actions = Vec::new();
        let mut canvas = None;
        let output = self.context.run_ui(input, |ui| {
            canvas = self.core.build(ui, board, renderer, &mut actions);
        });
        win.egui
            .handle_platform_output(&win.window, output.platform_output);
        let ppp = output.pixels_per_point;
        let screen = win
            .window
            .current_monitor()
            .map_or((win.config.width, win.config.height), |monitor| {
                monitor.size().into()
            });
        let late = canvas.is_some_and(|canvas| {
            self.core
                .draw_board(gpu, painter, canvas, f64::from(ppp), screen)
        });
        let jobs = self.context.tessellate(output.shapes, ppp);
        painter.textures(gpu, &output.textures_delta);
        let retry = present(gpu, painter, surface, &win.config, &jobs, ppp);
        painter.free_textures(output.textures_delta);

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
                    }
                }
                Action::Pick(pick) => ask(&win.window, &self.proxy, pick),
                action => self.core.act(action, Some(painter)),
            }
        }
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|viewport| viewport.repaint_delay);
        self.repaint_at = None;
        if more || late || retry || acted || delay.is_some_and(|delay| delay.is_zero()) {
            win.window.request_redraw();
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

/// Paints into the window. Returns true when the surface had to be set up again and the frame
/// must be repeated.
fn present(
    gpu: &Gpu,
    painter: &mut Painter,
    surface: &wgpu::Surface<'_>,
    config: &wgpu::SurfaceConfiguration,
    jobs: &[egui::ClippedPrimitive],
    pixels_per_point: f32,
) -> bool {
    use wgpu::CurrentSurfaceTexture as Current;
    let frame = match surface.get_current_texture() {
        Current::Success(frame) | Current::Suboptimal(frame) => frame,
        Current::Outdated | Current::Lost => {
            surface.configure(&gpu.device, config);
            return true;
        }
        // The window redraws when it is exposed again.
        Current::Occluded | Current::Timeout => return false,
        other => {
            eprintln!("surface: {other:?}");
            return false;
        }
    };
    let target = frame.texture.create_view(&Default::default());
    let size = [config.width, config.height];
    painter.paint(gpu, &target, size, jobs, pixels_per_point);
    gpu.queue.present(frame);
    false
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init {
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
                        self.context.enable_accesskit();
                    }
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        win.egui.on_accesskit_action_request(request);
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                        self.context.disable_accesskit();
                    }
                }
                self.request_redraw();
            }
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::CloseRequested => return self.hide(),
            WindowEvent::RedrawRequested => return self.redraw(),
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
            let logical: LogicalSize<f64> = size.to_logical(win.window.scale_factor());
            self.core.window = Some([logical.width, logical.height]);
        }
        let response = win.egui.on_window_event(&win.window, &event);
        if response.repaint {
            self.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.repaint_at.is_some_and(|at| at <= Instant::now()) {
            self.repaint_at = None;
            self.request_redraw();
        }
        event_loop.set_control_flow(match self.repaint_at.filter(|_| !self.hidden) {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }

    /// Reached by the tray, the app menu's Quit (Cmd+Q) and logout alike.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.tray = None;
        if let Some(win) = &self.window {
            win.window.set_visible(false);
        }
        self.core.quit();
    }
}
