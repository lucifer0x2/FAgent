//! The app shell drawn offscreen: the same state, UI and renderer as the window, on synthetic
//! projects in a temporary data root, saved as PNG files to look at. It opens no window, no
//! tray and no port.
//!
//! `cargo run -p fagent-desktop --example shell_snapshot -- <directory>`
mod support;

use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    render::{instance, Gpu, Painter},
    secrets::MemorySecrets,
    service::Service,
    settings::Settings,
    ui::{self, Section},
};
use fagent_storage::Store;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

const POINTS: [f32; 2] = [1280.0, 800.0];
const SCALE: f32 = 2.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Window {
    core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    gpu: Gpu,
    painter: Painter,
    target: wgpu::Texture,
    events: Vec<egui::Event>,
}

impl Window {
    fn open(config: &Path, settings: Settings) -> Self {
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
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("snapshot"),
            size: wgpu::Extent3d {
                width: (POINTS[0] * SCALE) as u32,
                height: (POINTS[1] * SCALE) as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Self {
            core: Core::new(backend, config.to_path_buf(), settings),
            messages,
            context,
            painter: Painter::new(&gpu, FORMAT),
            gpu,
            target,
            events: Vec::new(),
        }
    }

    /// One turn of the window's loop: messages, one egui pass, the board, the shell.
    fn frame(&mut self, theme: egui::Theme) {
        while let Ok(message) = self.messages.try_recv() {
            self.core
                .receive(message, Some((&self.gpu, &mut self.painter)));
        }
        self.core.load();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, POINTS.into())),
            system_theme: Some(theme),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(SCALE);
        let renderer = self.gpu.describe();
        let board = self.painter.board();
        let mut actions = Vec::new();
        let mut canvas = None;
        let output = self.context.run_ui(input, |ui| {
            canvas = self.core.build(ui, board, &renderer, &mut actions);
        });
        if let Some(canvas) = canvas {
            let screen = (self.target.width(), self.target.height());
            let scale = f64::from(SCALE);
            self.core
                .draw_board(&self.gpu, &mut self.painter, canvas, scale, screen);
        }
        let jobs = self.context.tessellate(output.shapes, SCALE);
        self.painter.textures(&self.gpu, &output.textures_delta);
        let view = self.target.create_view(&Default::default());
        let size = [self.target.width(), self.target.height()];
        self.painter.paint(&self.gpu, &view, size, &jobs, SCALE);
        self.painter.free_textures(output.textures_delta);
        for action in actions {
            self.core.act(action, Some(&mut self.painter));
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Core) -> bool) {
        let started = Instant::now();
        while !done(&self.core) {
            assert!(started.elapsed() < Duration::from_secs(30), "{what}");
            self.frame(egui::Theme::Light);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn click(&mut self, at: egui::Pos2) {
        self.events.push(egui::Event::PointerMoved(at));
        self.frame(egui::Theme::Light);
        for pressed in [true, false] {
            self.events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            self.frame(egui::Theme::Light);
        }
    }

    fn save(&mut self, path: PathBuf, theme: egui::Theme) {
        // Layouts settle, and hover animations end, within a few passes.
        for _ in 0..12 {
            self.frame(theme);
            std::thread::sleep(Duration::from_millis(20));
        }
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

fn main() {
    let out = std::env::args_os().nth(1).map(PathBuf::from);
    let out = out.expect("usage: shell_snapshot <directory>");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (config, root) = (dir.path().join("config"), dir.path().join("data"));
    support::seed(&Store::open(&root).unwrap().into(), 9);
    let settings = Settings {
        data_root: Some(root.clone()),
        ..Settings::default()
    };

    let mut window = Window::open(&config, settings.clone());
    window.until("the database opens", Core::is_local);
    window.save(out.join("projects.png"), egui::Theme::Light);
    // The second row of the list, then its board.
    window.click(egui::pos2(640.0, 210.0));
    window.until("the first page loads", loaded);
    window.core.tabs[0].show_page("home");
    window.until("the board loads", loaded);
    window.save(out.join("board.png"), egui::Theme::Light);
    let tab = &window.core.tabs[0];
    println!(
        "frames {} computes {} draws {}",
        tab.board().frames.len(),
        tab.computes,
        window.painter.draws
    );
    window.core.tabs[0].fit_frame("screen-1", (800.0, 700.0));
    window.click(egui::pos2(600.0, 330.0));
    println!("selected {:?}", window.core.tabs[0].selection());
    window.save(out.join("selection.png"), egui::Theme::Light);
    window.core.show_settings(Section::Connection);
    window.save(out.join("settings.png"), egui::Theme::Dark);

    // A second app on the same root meets the lock of the first.
    let mut blocked = Window::open(&dir.path().join("other"), settings);
    blocked.until("the lock is reported", |core| {
        !core.is_local() && core.is_blocked()
    });
    blocked.save(out.join("locked.png"), egui::Theme::Light);
    blocked.core.quit();
    window.core.quit();
}

/// The first tab shows its whole page.
fn loaded(core: &Core) -> bool {
    core.tabs
        .first()
        .is_some_and(|tab| tab.document().is_some() && !tab.has_work() && tab.remaining() == 0)
}
