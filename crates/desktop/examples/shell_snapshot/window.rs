//! The app without a window: one turn of its loop at a time, and what it shows as a PNG file.
use fagent_desktop::{
    agents::Agents,
    backend::{Backend, Message, Notify},
    core::Core,
    login::{Login, State, System},
    memory::Usage,
    render::{instance, Gpu, Painter},
    secrets::MemorySecrets,
    service::Service,
    settings::Settings,
    ui::{self, Section, SettingsForm},
};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub const POINTS: [f32; 2] = [1440.0, 900.0];
/// The smallest window the app allows.
pub const SMALLEST: [f32; 2] = [980.0, 600.0];
/// Pixels per point: 2, or 1 with `--1x`.
pub static SCALE: OnceLock<f32> = OnceLock::new();
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Window {
    points: [f32; 2],
    pub core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    gpu: Gpu,
    painter: Painter,
    target: wgpu::Texture,
    /// Input for the next frame.
    pub events: Vec<egui::Event>,
    /// Shown instead of what the backend tells of the memory.
    pub told: Option<Usage>,
    /// What a screen reader gets from the last frame.
    tree: Option<egui::accesskit::TreeUpdate>,
}

impl Window {
    pub fn open(config: &Path, settings: Settings) -> Self {
        Self::sized(config, settings, POINTS)
    }

    pub fn sized(config: &Path, settings: Settings, points: [f32; 2]) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let service = Service::new(config.to_path_buf()).with_known_ports(Vec::new());
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service, secrets, config.to_path_buf(), notify).unwrap();
        let gpu = Gpu::new(instance(), None).expect("a GPU");
        let context = egui::Context::default();
        ui::install(&context);
        context.enable_accesskit();
        let target = target(&gpu, points);
        // A folder of its own: the switch works here and starts nothing.
        let login = Login::new(
            System::Xdg,
            &config.join("autostart"),
            Path::new("/fagent-desktop"),
        );
        Self {
            points,
            core: Core::new(backend, config.to_path_buf(), settings).with_login(login),
            messages,
            context,
            painter: Painter::new(&gpu, FORMAT),
            gpu,
            target,
            events: Vec::new(),
            told: None,
            tree: None,
        }
    }

    pub fn with_agents(self, agents: Agents) -> Self {
        Self {
            core: self.core.with_agents(agents),
            ..self
        }
    }

    pub fn resize(&mut self, points: [f32; 2]) {
        self.points = points;
        self.target = target(&self.gpu, points);
    }

    /// One turn of the window's loop: messages, one egui pass, the board, the shell.
    pub fn frame(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            self.core
                .receive(message, Some((&self.gpu, &mut self.painter)));
        }
        if let Some(usage) = &self.told {
            self.core.receive(Message::Memory(usage.clone()), None);
        }
        self.draw();
    }

    fn draw(&mut self) {
        self.core.load();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                self.points.into(),
            )),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(scale());
        let mut actions = Vec::new();
        let mut canvas = None;
        let output = self.context.run_ui(input, |ui| {
            canvas = self.core.build(ui, &mut actions);
        });
        if let Some(canvas) = canvas {
            let screen = (self.target.width(), self.target.height());
            let scale = f64::from(scale());
            // A picture of it has every effect.
            while (self.core).draw_board(&self.gpu, &mut self.painter, canvas, scale, screen) {}
        }
        let jobs = self.context.tessellate(output.shapes, scale());
        self.painter.textures(&self.gpu, &output.textures_delta);
        let view = self.target.create_view(&Default::default());
        let size = [self.target.width(), self.target.height()];
        self.painter.paint(&self.gpu, &view, size, &jobs, scale());
        self.painter.free_textures(output.textures_delta);
        for action in actions {
            self.core.act(action, Some(&mut self.painter));
        }
        self.tree = output.platform_output.accesskit_update;
    }

    /// Presses and releases the primary button at a point of the window.
    pub fn click(&mut self, x: f32, y: f32) {
        self.click_with(egui::PointerButton::Primary, x, y);
    }

    pub fn click_with(&mut self, button: egui::PointerButton, x: f32, y: f32) {
        let pos = egui::pos2(x, y);
        self.events.push(egui::Event::PointerMoved(pos));
        self.frame();
        for pressed in [true, false] {
            self.events.push(egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            self.frame();
        }
        self.events.push(egui::Event::PointerGone);
        self.frame();
    }

    /// Clicks the control with this accessible name, or the first that starts with it.
    pub fn press(&mut self, name: &str) {
        let at = self.find(name);
        self.click(at.x, at.y);
    }

    /// Moves the pointer there and leaves it.
    pub fn point_at(&mut self, name: &str) {
        let at = self.find(name);
        self.events.push(egui::Event::PointerMoved(at));
    }

    /// The middle of a control.
    fn find(&mut self, name: &str) -> egui::Pos2 {
        self.frame();
        self.frame();
        let tree = self.tree.as_ref().expect("an accessibility tree");
        let named = |fits: &dyn Fn(&str) -> bool| {
            let mut nodes = tree.nodes.iter().map(|(_, node)| node);
            nodes.find_map(|node| node.bounds().filter(|_| node.label().is_some_and(fits)))
        };
        let found = named(&|label| label == name).or_else(|| named(&|l| l.starts_with(name)));
        let at = found.unwrap_or_else(|| panic!("no control named {name:?}"));
        egui::pos2((at.x0 + at.x1) as f32, (at.y0 + at.y1) as f32) / 2.0
    }

    /// Opens the settings page on `settings` instead of the running ones.
    pub fn form(&mut self, settings: &Settings) {
        let form = SettingsForm::new(settings, State::Off, Section::Connection);
        self.core.ui.settings = Some(form);
    }

    pub fn scroll_to(&mut self, section: Section) {
        self.core.show_settings(section);
    }

    pub fn until(&mut self, what: &str, done: impl Fn(&Core) -> bool) {
        let started = Instant::now();
        while !done(&self.core) {
            assert!(started.elapsed() < Duration::from_secs(30), "{what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// One frame, before any message of the backend is read.
    pub fn save_first(&mut self, wanted: bool, path: PathBuf) {
        if wanted {
            self.draw();
            self.write(path);
        }
    }

    pub fn save_if(&mut self, wanted: bool, path: PathBuf) {
        if wanted {
            self.save(path);
        }
    }

    pub fn save(&mut self, path: PathBuf) {
        self.settle();
        self.write(path);
    }

    /// Layouts settle, and camera moves and other animations end, within a second.
    pub fn settle(&mut self) {
        for _ in 0..50 {
            self.frame();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn write(&self, path: PathBuf) {
        let (width, height) = (self.target.width(), self.target.height());
        let row = (width * 4).next_multiple_of(256);
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snapshot"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            self.target.size(),
        );
        self.gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for line in buffer
            .slice(..)
            .get_mapped_range()
            .unwrap()
            .chunks_exact(row as usize)
        {
            rgba.extend_from_slice(&line[..(width * 4) as usize]);
        }
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&rgba).unwrap();
        writer.finish().unwrap();
        println!("{}", path.display());
    }
}

fn scale() -> f32 {
    *SCALE.get_or_init(|| 2.0)
}

fn target(gpu: &Gpu, [width, height]: [f32; 2]) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("snapshot"),
        size: wgpu::Extent3d {
            width: (width * scale()) as u32,
            height: (height * scale()) as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Every card in view has its cover, or is known to have none.
pub fn covered(core: &Core) -> bool {
    core.ui.covers.is_settled()
}

/// The database is open and its projects are read.
pub fn listed(core: &Core) -> bool {
    core.is_local() && core.projects().is_some()
}

/// The tab in front shows its whole page.
pub fn loaded(core: &Core) -> bool {
    core.active
        .and_then(|index| core.tabs.get(index))
        .is_some_and(|tab| tab.document().is_some() && !tab.has_work() && tab.remaining() == 0)
}
