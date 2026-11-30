//! The winit application: one window (hidden, never destroyed, on close), the shared
//! GPU, egui state, tabs and the tray. `hide`, `show` and `quit` are the only paths
//! for the close button, the tray menu and the self-test alike.
use crate::auto_zoom::AutoZoom;
use crate::frame_log::{self, FrameLog, FrameTimes};
use crate::gpu::{self, Gpu};
use crate::ime_log::ImeLog;
use crate::render::Painter;
use crate::selftest::SelfTest;
use crate::session::Session;
use crate::tabs::{Camera, Tab, Tabs};
use crate::tray::{Tray, TrayCommand};
use crate::vello_target::ms as vello_ms;
use crate::{board, platform, ui, Args};
use egui_winit::accesskit_winit;
use std::sync::Arc;
use std::time::Instant;
use tray_icon::menu::MenuEvent;
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::{Window, WindowId};

pub enum UserEvent {
    Menu(MenuEvent),
    AccessKit(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        Self::AccessKit(e)
    }
}

pub struct AppWindow {
    pub window: Arc<Window>,
    pub surface: Option<wgpu::Surface<'static>>,
    pub config: wgpu::SurfaceConfiguration,
    pub egui: egui_winit::State,
}

pub struct App {
    pub args: Args,
    proxy: EventLoopProxy<UserEvent>,
    pub gpu: Option<Gpu>,
    pub win: Option<AppWindow>,
    pub painter: Option<Painter>,
    egui_ctx: egui::Context,
    pub tabs: Tabs,
    text: String,
    ime: ImeLog,
    tray: Option<Tray>,
    pub hidden: bool,
    /// `compute` calls since launch (all made while loading the boards).
    pub computes: usize,
    pub self_test: Option<SelfTest>,
    pub started: Instant,
    /// When egui asked for a delayed repaint.
    repaint_at: Option<Instant>,
    frame_log: Option<FrameLog>,
    pub auto_zoom: Option<AutoZoom>,
}

impl App {
    pub fn new(args: Args, proxy: EventLoopProxy<UserEvent>) -> Self {
        let self_test = args.self_test.then(SelfTest::default);
        let frame_log = args.frame_log.then(FrameLog::default);
        let auto_zoom = args.auto_zoom.then(AutoZoom::default);
        Self {
            args,
            proxy,
            gpu: None,
            win: None,
            painter: None,
            egui_ctx: {
                let ctx = egui::Context::default();
                ctx.set_fonts(crate::ui_fonts::definitions());
                ctx
            },
            tabs: Tabs::default(),
            text: String::new(),
            ime: ImeLog::default(),
            tray: None,
            hidden: false,
            computes: 0,
            self_test,
            started: Instant::now(),
            repaint_at: None,
            frame_log,
            auto_zoom,
        }
    }

    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("FAgent desktop spike")
            .with_inner_size(winit::dpi::LogicalSize::new(1440.0, 900.0))
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
        let instance = gpu::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::new(instance, Some(&surface))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("surface not supported by the adapter")?;
        config.format = config.format.remove_srgb_suffix();
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let mut painter = Painter::new(&gpu, config.format, self.args.layer_texture_min);
        painter.vello.text = self.args.text;
        println!(
            "info adapter {} surface {:?}",
            gpu.describe(),
            config.format
        );
        if !self.args.empty {
            self.load_tabs(&gpu, &mut painter)?;
        }
        if let Some(session) = Session::load() {
            session.apply(&mut self.tabs);
            if let Some(test) = &mut self.self_test {
                test.saved = Some(session);
            }
        }
        let max_side = gpu.device.limits().max_texture_dimension_2d as usize;
        let mut egui = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(max_side),
        );
        egui.init_accesskit(event_loop, &window, self.proxy.clone());
        window.set_visible(true);
        self.win = Some(AppWindow {
            window,
            surface: Some(surface),
            config,
            egui,
        });
        self.painter = Some(painter);
        self.gpu = Some(gpu);
        Ok(())
    }

    fn load_tabs(&mut self, gpu: &Gpu, painter: &mut Painter) -> Result<(), String> {
        for (title, screens) in [("Large board", self.args.screens), ("Small board", 7)] {
            let fx = board::fixture(screens);
            let (rgba, w, h) = board::image_rgba();
            let image = painter
                .vello
                .upload_image(&gpu.device, &gpu.queue, &rgba, w, h);
            let loaded = board::load(&fx, image)?;
            println!(
                "info tab {title:?} frames={} scene_nodes={} compute_ms={:.0}",
                loaded.frames, loaded.scene_nodes, loaded.compute_ms
            );
            self.computes += loaded.frames;
            self.tabs.list.push(Tab {
                title: title.into(),
                extent: board::extent(&loaded.model),
                first_frame: board::first_frame(&loaded.model),
                model: loaded.model,
                camera: Camera::default(),
                frames: loaded.frames,
                screens,
                placed: false,
            });
        }
        Ok(())
    }

    /// Close button and self-test: hide the window and release its GPU surface and the
    /// board target; tabs, models and cameras stay.
    pub fn hide(&mut self) {
        let (Some(win), Some(gpu)) = (&mut self.win, &self.gpu) else {
            return;
        };
        win.window.set_visible(false);
        win.surface = None;
        if let Some(p) = &mut self.painter {
            p.release(gpu);
        }
        platform::set_hidden(true);
        self.hidden = true;
        println!("event hidden");
    }

    /// Tray "Open window" and self-test: a new surface on the same window and device.
    pub fn show(&mut self) {
        let (Some(win), Some(gpu)) = (&mut self.win, &self.gpu) else {
            return;
        };
        platform::set_hidden(false);
        if win.surface.is_none() {
            match gpu.instance.create_surface(win.window.clone()) {
                Ok(surface) => {
                    surface.configure(&gpu.device, &win.config);
                    win.surface = Some(surface);
                }
                Err(e) => eprintln!("surface: {e}"),
            }
        }
        win.window.set_visible(true);
        win.window.focus_window();
        win.window.request_redraw();
        self.hidden = false;
        println!("event shown");
    }

    /// Tray "Quit" and self-test: drop the tray and leave the loop; `exiting` saves the
    /// session (also reached by Cmd+Q and logout through the app menu).
    pub fn quit(&mut self, event_loop: &ActiveEventLoop) {
        self.tray = None;
        event_loop.exit();
    }

    fn save_session(&self) {
        if self.tabs.list.is_empty() {
            return;
        }
        match Session::of(&self.tabs).save() {
            Ok(path) => println!("info session saved {}", path.display()),
            Err(e) => eprintln!("session: {e}"),
        }
    }

    pub fn request_redraw(&self) {
        if let Some(win) = &self.win {
            win.window.request_redraw();
        }
    }

    fn redraw(&mut self) {
        let (Some(win), Some(gpu), Some(painter)) = (&mut self.win, &self.gpu, &mut self.painter)
        else {
            return;
        };
        let Some(surface) = &win.surface else {
            return;
        };
        let started = Instant::now();
        painter.times = FrameTimes::default();
        let input = win.egui.take_egui_input(&win.window);
        let status = ui::Status {
            backend: gpu.describe(),
            draws: painter.draws,
            last_draw_ms: painter.last_draw_ms,
            computes: self.computes,
        };
        let board_tex = painter.board_texture();
        let mut canvas = None;
        let output = self.egui_ctx.run_ui(input, |ui| {
            canvas = ui::build(
                ui,
                ui::Shell {
                    tabs: &mut self.tabs,
                    text: &mut self.text,
                    ime: &self.ime,
                    board: board_tex,
                    status: &status,
                },
            );
        });
        painter.times.ui_ms = vello_ms(started.elapsed());
        win.egui
            .handle_platform_output(&win.window, output.platform_output);
        let ppp = output.pixels_per_point;
        if let Some(rect) = canvas {
            painter.update_board(gpu, &mut self.tabs, rect, f64::from(ppp));
        }
        let t = Instant::now();
        let jobs = self.egui_ctx.tessellate(output.shapes, ppp);
        painter.times.tessellate_ms = vello_ms(t.elapsed());
        let skipped = painter
            .paint(
                gpu,
                surface,
                &win.config,
                &jobs,
                &output.textures_delta,
                ppp,
            )
            .unwrap_or_else(|e| {
                eprintln!("paint: {e}");
                false
            });
        if let Some(log) = &mut self.frame_log {
            let cx = frame_log::Context {
                zoom: self.tabs.active().map_or(0.0, |t| t.camera.zoom),
                reallocs: painter.reallocs,
                computes: self.computes,
                total_ms: vello_ms(started.elapsed()),
            };
            log.record(&painter.times, &cx);
        }
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay);
        self.repaint_at = None;
        if skipped || delay.is_some_and(|d| d.is_zero()) {
            win.window.request_redraw();
        } else if let Some(d) = delay {
            // egui asks for a later repaint (cursor blink, tooltips); `Duration::MAX` = never.
            self.repaint_at = Instant::now().checked_add(d);
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init && self.tray.is_none() {
            match Tray::new("Spike · Local · MCP Off") {
                Ok(tray) => self.tray = Some(tray),
                Err(e) => eprintln!("tray: {e}"),
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.win.is_none() {
            if let Err(e) = self.create(event_loop) {
                eprintln!("startup: {e}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Menu(e) => match self.tray.as_ref().and_then(|t| t.command(&e)) {
                Some(TrayCommand::Open) => self.show(),
                Some(TrayCommand::Quit) => self.quit(event_loop),
                None => {}
            },
            UserEvent::AccessKit(e) => {
                let Some(win) = &mut self.win else { return };
                match e.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => {
                        self.egui_ctx.enable_accesskit();
                    }
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        win.egui.on_accesskit_action_request(request);
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                        self.egui_ctx.disable_accesskit();
                    }
                }
                win.window.request_redraw();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::CloseRequested => return self.hide(),
            WindowEvent::RedrawRequested => return self.redraw(),
            WindowEvent::Ime(ime) => self.ime.record(ime),
            _ => {}
        }
        let (Some(win), Some(gpu)) = (&mut self.win, &self.gpu) else {
            return;
        };
        if let WindowEvent::Resized(size) = &event {
            win.config.width = size.width.max(1);
            win.config.height = size.height.max(1);
            if let Some(surface) = &win.surface {
                surface.configure(&gpu.device, &win.config);
            }
        }
        let response = win.egui.on_window_event(&win.window, &event);
        if response.repaint && !self.hidden {
            win.window.request_redraw();
        }
        let _ = event_loop;
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.repaint_at.is_some_and(|at| at <= Instant::now()) {
            self.repaint_at = None;
            self.request_redraw();
        }
        if self.self_test.is_some() {
            self.tick_self_test(event_loop);
        } else if self.auto_zoom.is_some() {
            self.tick_auto_zoom(event_loop);
        } else if let Some(at) = self.repaint_at {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.save_session();
        println!(
            "event exiting uptime_ms={}",
            self.started.elapsed().as_millis()
        );
    }
}
