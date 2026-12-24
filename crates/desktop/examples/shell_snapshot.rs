//! The app shell drawn offscreen: the same state, UI and renderer as the window, on synthetic
//! projects in a temporary data root, saved as PNG files to look at. It opens no window, no
//! tray and no port.
//!
//! `cargo run -p fagent-desktop --example shell_snapshot -- <directory> [name…]`
mod support;

use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    recent::{self, Recent},
    render::{instance, Gpu, Painter},
    secrets::MemorySecrets,
    service::{Service, Status},
    session::Session,
    settings::{Engine, Mode, Settings},
    ui::{self, Section, SettingsForm},
};
use fagent_storage::Store;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

const POINTS: [f32; 2] = [1440.0, 900.0];
/// The smallest window.
const SMALLEST: [f32; 2] = [980.0, 600.0];
const SCALE: f32 = 2.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Window {
    core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    gpu: Gpu,
    painter: Painter,
    target: wgpu::Texture,
    points: [f32; 2],
    /// Input for the next frame only.
    events: Vec<egui::Event>,
}

impl Window {
    fn open(config: &Path, settings: Settings) -> Self {
        Self::sized(config, settings, POINTS)
    }

    fn sized(config: &Path, settings: Settings, points: [f32; 2]) -> Self {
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
                width: (points[0] * SCALE) as u32,
                height: (points[1] * SCALE) as u32,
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
            points,
            events: Vec::new(),
        }
    }

    /// One turn of the window's loop: messages, one egui pass, the board, the shell.
    fn frame(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            self.core
                .receive(message, Some((&self.gpu, &mut self.painter)));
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
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn click(&mut self, at: egui::Pos2) {
        self.events.push(egui::Event::PointerMoved(at));
        for pressed in [true, false] {
            self.events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            self.frame();
        }
    }

    /// One frame, before any message of the backend is read.
    fn save_first(&mut self, wanted: bool, path: PathBuf) {
        if wanted {
            self.draw();
            self.write(path);
        }
    }

    fn save_if(&mut self, wanted: bool, path: PathBuf) {
        if wanted {
            self.save(path);
        }
    }

    fn save(&mut self, path: PathBuf) {
        // Layouts settle, and camera moves and other animations end, within a second.
        for _ in 0..50 {
            self.frame();
            std::thread::sleep(Duration::from_millis(20));
        }
        self.write(path);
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

/// What `main` can draw; name some after the directory to draw only those.
const SHOTS: [&str; 15] = [
    "library",
    "library-loading",
    "library-no-match",
    "library-menu",
    "library-long",
    "first-launch",
    "first-launch-mcp",
    "empty-server",
    "board",
    "selection",
    "layers",
    "settings",
    "settings-postgres",
    "settings-external",
    "locked",
];

fn main() {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(
        args.next()
            .expect("usage: shell_snapshot <directory> [name…]"),
    );
    let names: Vec<String> = args.filter_map(|name| name.into_string().ok()).collect();
    assert!(
        names.iter().all(|name| SHOTS.contains(&name.as_str())),
        "the names are {SHOTS:?}"
    );
    let wanted = |name: &str| names.is_empty() || names.iter().any(|n| n == name);
    let path = |name: &str| out.join(format!("{name}.png"));
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (config, root) = (dir.path().join("config"), dir.path().join("data"));
    support::seed(&Store::open(&root).unwrap().into(), 9);
    let settings = Settings {
        data_root: Some(root.clone()),
        ..Settings::default()
    };

    if ["first-launch", "first-launch-mcp", "empty-server"]
        .iter()
        .any(|name| wanted(name))
    {
        let empty = Settings {
            data_root: Some(dir.path().join("empty")),
            ..Settings::default()
        };
        let mut window = Window::open(&dir.path().join("first"), empty);
        window.until("the database opens", listed);
        window.save_if(wanted("first-launch"), path("first-launch"));
        // The same page once MCP runs, and as another server's: only their status differs.
        window.core.status.listener = Some("http://127.0.0.1:3847".into());
        window.save_if(wanted("first-launch-mcp"), path("first-launch-mcp"));
        window.core.status = Status {
            live_updates: true,
            ..Status::default()
        };
        window.core.settings.external_url = "https://viewer.example.com".into();
        window.save_if(wanted("empty-server"), path("empty-server"));
        window.core.quit();
    }

    if wanted("library-long") {
        long_library(&dir.path().join("long"), path("library-long"));
    }

    opened_before(&root, &settings).save(&config).unwrap();
    let mut window = Window::open(&config, settings.clone());
    window.save_first(wanted("library-loading"), path("library-loading"));
    window.until("the database opens", listed);
    let project = |window: &Window, slug: &str| {
        let projects = window.core.projects().unwrap().as_ref().unwrap();
        let project = projects.iter().find(|project| project.slug == slug);
        project.unwrap().clone()
    };
    for slug in ["field-notes", "storefront"] {
        let project = project(&window, slug);
        window.core.open(project);
    }
    window.until("the board loads", loaded);
    if ["library", "library-menu", "library-no-match"]
        .iter()
        .any(|name| wanted(name))
    {
        let board = window.core.active.take();
        window.until("the covers are drawn", covered);
        window.save_if(wanted("library"), path("library"));
        if wanted("library-menu") {
            window.click(egui::pos2(1207.0, 146.0));
            window.save(path("library-menu"));
            window.click(egui::pos2(720.0, 800.0));
        }
        window.core.ui.search = "zebra".into();
        window.save_if(wanted("library-no-match"), path("library-no-match"));
        window.core.ui.search.clear();
        window.core.active = board;
    }
    window.save_if(wanted("board"), path("board"));
    let tab = window.core.active.unwrap();
    window.core.tabs[tab].select(Some("details".into()));
    window.save_if(wanted("selection"), path("selection"));
    // A node four levels down: the layers card opens to it, and only to it.
    window.core.tabs[tab].select(Some("details-metric-1-value".into()));
    window.core.tabs[tab].focus("details-metric-1-value".into());
    window.save_if(wanted("layers"), path("layers"));
    window.core.show_settings(Section::Connection);
    window.save_if(wanted("settings"), path("settings"));
    window.core.ui.settings = None;
    for (name, settings) in [
        (
            "settings-postgres",
            Settings {
                engine: Engine::Postgresql,
                ..settings.clone()
            },
        ),
        (
            "settings-external",
            Settings {
                mode: Mode::External,
                external_url: "https://viewer.example.com".into(),
                ..settings.clone()
            },
        ),
    ] {
        let form = SettingsForm::new(&settings, Section::Connection);
        window.core.ui.settings = Some(form);
        window.save_if(wanted(name), path(name));
        window.core.ui.settings = None;
    }

    if wanted("locked") {
        // A second app on the same root meets the lock of the first.
        let mut blocked = Window::open(&dir.path().join("other"), settings);
        blocked.until("the lock is reported", |core| {
            !core.is_local() && core.is_blocked()
        });
        blocked.save(path("locked"));
        blocked.core.quit();
    }
    window.core.quit();
}

/// When each project was last opened, over the last week; one never was.
fn opened_before(root: &Path, settings: &Settings) -> Recent {
    let store = Store::open(root).unwrap();
    let (mut recent, now) = (Recent::default(), recent::now());
    let (hour, day) = (3600, 86_400);
    let ages = [3 * hour, 26 * hour, 2 * day, 4 * day, 8 * day];
    for (project, age) in store.list_projects().unwrap().iter().zip(ages) {
        let connection = Session::connection(settings);
        recent.opened(&connection, &project.project_id, now - age);
    }
    recent
}

/// Many projects without frames in the smallest window, scrolled by a part of a row.
fn long_library(dir: &Path, path: PathBuf) {
    let root = dir.join("data");
    let store = Store::open(&root).unwrap().into();
    for index in 1..=40 {
        let name = match index % 8 {
            0 => format!("Internationalization guidelines, part {index}"),
            3 => format!("Q{index}"),
            _ => format!("Project {index}"),
        };
        support::empty(&store, &format!("project-{index}"), &name);
    }
    drop(store);
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::sized(&dir.join("config"), settings, SMALLEST);
    window.until("the database opens", listed);
    window.frame();
    window.events = vec![
        egui::Event::PointerMoved(egui::pos2(400.0, 400.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    window.until("the covers are read", covered);
    window.save(path);
    window.core.quit();
}

/// Every card in view has its cover, or is known to have none.
fn covered(core: &Core) -> bool {
    core.ui.covers.is_settled()
}

/// The database is open and its projects are read.
fn listed(core: &Core) -> bool {
    core.is_local() && core.projects().is_some()
}

/// The tab in front shows its whole page.
fn loaded(core: &Core) -> bool {
    core.active
        .and_then(|index| core.tabs.get(index))
        .is_some_and(|tab| tab.document().is_some() && !tab.has_work() && tab.remaining() == 0)
}
