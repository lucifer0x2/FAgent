//! The app shell drawn offscreen: the same state, UI and renderer as the window, on synthetic
//! projects in a temporary data root, saved as PNG files to look at. It opens no window, no
//! tray and no server.
//!
//! `cargo run -p fagent-desktop --example shell_snapshot -- <directory> [--1x] [name…]`
mod support;

use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    login::{Login, State, System},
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
    sync::{mpsc, Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const POINTS: [f32; 2] = [1440.0, 900.0];
/// The smallest window.
const SMALLEST: [f32; 2] = [980.0, 600.0];
/// Pixels per point: 2, or 1 with `--1x`.
static SCALE: OnceLock<f32> = OnceLock::new();
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The smallest window the app allows.
const SMALL: [f32; 2] = [980.0, 600.0];

struct Window {
    points: [f32; 2],
    core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    gpu: Gpu,
    painter: Painter,
    target: wgpu::Texture,
    /// Input for the next frame.
    events: Vec<egui::Event>,
    /// What a screen reader gets from the last frame.
    tree: Option<egui::accesskit::TreeUpdate>,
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
            tree: None,
        }
    }

    fn resize(&mut self, points: [f32; 2]) {
        self.points = points;
        self.target = target(&self.gpu, points);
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
        viewport.native_pixels_per_point = Some(scale());
        let renderer = self.gpu.describe();
        let mut actions = Vec::new();
        let mut canvas = None;
        let output = self.context.run_ui(input, |ui| {
            canvas = self.core.build(ui, &renderer, &mut actions);
        });
        if let Some(canvas) = canvas {
            let screen = (self.target.width(), self.target.height());
            let scale = f64::from(scale());
            self.core
                .draw_board(&self.gpu, &mut self.painter, canvas, scale, screen);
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
    fn click(&mut self, x: f32, y: f32) {
        let pos = egui::pos2(x, y);
        self.events.push(egui::Event::PointerMoved(pos));
        self.frame();
        for pressed in [true, false] {
            self.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            self.frame();
        }
        self.events.push(egui::Event::PointerGone);
        self.frame();
    }

    /// Clicks the control with this accessible name, or the first that starts with it.
    fn press(&mut self, name: &str) {
        let at = self.find(name);
        self.click(at.x, at.y);
    }

    /// Moves the pointer there and leaves it.
    fn point_at(&mut self, name: &str) {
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
    fn form(&mut self, settings: &Settings) {
        let form = SettingsForm::new(settings, State::Off, Section::Connection);
        self.core.ui.settings = Some(form);
    }

    fn scroll_to(&mut self, section: Section) {
        self.core.show_settings(section);
    }

    fn until(&mut self, what: &str, done: impl Fn(&Core) -> bool) {
        let started = Instant::now();
        while !done(&self.core) {
            assert!(started.elapsed() < Duration::from_secs(30), "{what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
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
        self.settle();
        self.write(path);
    }

    /// Layouts settle, and camera moves and other animations end, within a second.
    fn settle(&mut self) {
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

/// What `main` can draw; name some after the directory to draw only those.
const SHOTS: &[&str] = &[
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
    "zoom-menu",
    "inspector-text",
    "inspector-paint",
    "inspector-names",
    "inspector-copied",
    "inspector-hidden",
    "instance",
    "component",
    "layers",
    "frames",
    "vector",
    "vector-parts",
    "vector-component",
    "vector-instance",
    "vector-changes",
    "vector-file",
    "tabs",
    "tabs-end",
    "tabs-small",
    "projects-menu",
    "settings",
    "settings-postgres",
    "settings-external",
    "settings-mcp-off",
    "settings-port-taken",
    "settings-confirm",
    "settings-failed",
    "settings-small",
    "settings-login-off",
    "locked",
];

fn main() {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(
        args.next()
            .expect("usage: shell_snapshot <directory> [--1x] [name…]"),
    );
    let mut names: Vec<String> = args.filter_map(|name| name.into_string().ok()).collect();
    if let Some(at) = names.iter().position(|name| name == "--1x") {
        names.remove(at);
        SCALE.set(1.0).unwrap();
    }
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
    if wanted("settings-mcp-off") {
        let none = Settings {
            data_root: Some(dir.path().join("none")),
            ..Settings::default()
        };
        let mut window = Window::open(&dir.path().join("off"), none);
        window.until("the database opens", listed);
        // Shows the default folder; nothing opens it.
        window.form(&Settings::default());
        window.save(path("settings-mcp-off"));
        window.core.quit();
    }

    if wanted("inspector-names") || wanted("inspector-copied") {
        token_names(&dir.path().join("tokens"), &wanted, &path);
    }
    if SHOTS.iter().any(|n| n.starts_with("vector") && wanted(n)) {
        icons(&dir.path().join("icons"), &wanted, &path);
    }
    if wanted("library-long") {
        long_library(&dir.path().join("long"), path("library-long"));
    }

    if ["tabs", "tabs-end", "tabs-small"]
        .iter()
        .any(|name| wanted(name))
    {
        many_tabs(&dir.path().join("tabs"), &wanted, &path);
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
            window.click(1207.0, 146.0);
            window.save(path("library-menu"));
            window.click(720.0, 800.0);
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
    if wanted("zoom-menu") {
        // The zoom percentage in the pill under the board, then away from the menu.
        window.click(714.0, 805.0);
        window.save(path("zoom-menu"));
        window.click(714.0, 100.0);
        window.core.tabs[tab].select(Some("details".into()));
    }
    for (name, node) in [
        ("inspector-text", "details-title"),
        ("inspector-paint", "details-buy"),
    ] {
        window.core.tabs[tab].select(Some(node.into()));
        window.save_if(wanted(name), path(name));
    }
    window.core.tabs[tab].inspector_hidden = true;
    window.save_if(wanted("inspector-hidden"), path("inspector-hidden"));
    window.core.tabs[tab].inspector_hidden = false;
    // A node four levels down: the layers card opens to it, and only to it.
    window.core.tabs[tab].select(Some("details-metric-1-value".into()));
    window.core.tabs[tab].focus("details-metric-1-value".into());
    window.save_if(wanted("layers"), path("layers"));
    if wanted("projects-menu") {
        // The header of the pages card.
        window.click(150.0, 105.0);
        window.save(path("projects-menu"));
        window.click(150.0, 105.0);
    }
    if wanted("frames") {
        // Frames of several sizes, in rows.
        let page = window.core.tabs[tab].page().map(|page| page.id.clone());
        window.core.tabs[tab].show_page("home");
        window.until("the page loads", loaded);
        window.save(path("frames"));
        window.core.tabs[tab].show_page(&page.unwrap());
    }
    if wanted("instance") || wanted("component") {
        let page = window.core.tabs[tab].page().map(|page| page.id.clone());
        window.core.tabs[tab].reveal("screen-1-card-1");
        window.until("the page loads", loaded);
        window.save_if(wanted("instance"), path("instance"));
        // The link in the inspector, to a component on another page.
        window.press("Go to component Card");
        window.until("the page loads", loaded);
        window.save_if(wanted("component"), path("component"));
        window.core.tabs[tab].show_page(&page.unwrap());
    }
    settings_page(&mut window, &settings, &wanted, &path);

    if wanted("locked") || wanted("settings-failed") {
        // A second app on the same root meets the lock of the first.
        let mut blocked = Window::open(&dir.path().join("other"), settings);
        blocked.until("the lock is reported", |core| {
            !core.is_local() && core.is_blocked()
        });
        blocked.save_if(wanted("locked"), path("locked"));
        blocked.core.show_settings(Section::Database);
        blocked.press("Apply changes");
        blocked.until("the lock is reported again", |core| {
            let form = core.ui.settings.as_ref();
            form.is_some_and(|form| !form.is_applying())
        });
        blocked.save_if(wanted("settings-failed"), path("settings-failed"));
        blocked.core.quit();
    }
    window.core.quit();
}

/// The settings page over the open tabs of `window`, in the states a user can bring it to.
fn settings_page(
    window: &mut Window,
    settings: &Settings,
    wanted: &dyn Fn(&str) -> bool,
    path: &dyn Fn(&str) -> PathBuf,
) {
    // A port that is taken, by this process.
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut served = settings.clone();
    served.mcp.enabled = true;
    let mut taken = served.clone();
    taken.mcp.port = held.local_addr().unwrap().port();
    let postgres = Settings {
        engine: Engine::Postgresql,
        ..settings.clone()
    };
    let mut external = Settings {
        mode: Mode::External,
        external_url: "https://viewer.example.com".into(),
        ..settings.clone()
    };

    if wanted("settings") {
        // As if its MCP server ran: this example opens no port.
        let running = window.core.status.clone();
        window.core.status.listener = Some(format!("http://127.0.0.1:{}", served.mcp.port));
        window.form(&served);
        window.save(path("settings"));
        window.core.status = running;
    }
    if wanted("settings-postgres") {
        window.form(&postgres);
        window.press("Limits");
        window.scroll_to(Section::Database);
        window.save(path("settings-postgres"));
    }
    if wanted("settings-external") {
        window.form(&external);
        window.save(path("settings-external"));
    }
    if wanted("settings-port-taken") {
        window.form(&taken);
        window.press("Test port");
        window.save(path("settings-port-taken"));
    }
    if wanted("settings-confirm") {
        external.external_url = "http://viewer.example.com".into();
        window.form(&external);
        window.press("Apply changes");
        window.save(path("settings-confirm"));
    }
    if wanted("settings-small") {
        window.resize(SMALL);
        window.form(&postgres);
        window.scroll_to(Section::Database);
        window.save(path("settings-small"));
        window.resize(POINTS);
    }
    if wanted("settings-login-off") {
        let login = State::Unavailable("Not supported on this system yet".into());
        let form = SettingsForm::new(settings, login, Section::Connection);
        window.core.ui.settings = Some(form);
        window.save(path("settings-login-off"));
    }
    window.core.ui.settings = None;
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

/// Token and style names that are longer than their rows: a row pointed at, and one just copied
/// with the pointer on another.
fn token_names(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::tokens(&Store::open(&root).unwrap().into());
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings);
    window.until("the database opens", listed);
    let project = window.core.projects().unwrap().as_ref().unwrap()[0].clone();
    window.core.open(project);
    window.until("the board loads", loaded);
    let tab = window.core.active.unwrap();
    // Opens the frame in the layers card, which shows an icon for each kind of node.
    window.core.tabs[tab].select(Some("swatch".into()));
    window.frame();
    window.core.tabs[tab].select(Some("card".into()));
    for (name, press, over) in [
        ("inspector-names", None, "Copy Fill"),
        ("inspector-copied", Some("Copy Fill"), "Copy Stroke"),
    ] {
        if !wanted(name) {
            continue;
        }
        if let Some(press) = press {
            window.press(press);
        }
        window.point_at(over);
        window.save(path(name));
    }
    window.core.quit();
}

/// Icons in the inspector and the layers: an outline, one in several colors with the pointer on
/// one of its entries, a component, and what instances change on it.
fn icons(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    support::icons(&Store::open(&root).unwrap().into());
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings);
    window.until("the database opens", listed);
    let project = window.core.projects().unwrap().as_ref().unwrap()[0].clone();
    window.core.open(project);
    window.until("the board loads", loaded);
    let tab = window.core.active.unwrap();
    for (name, node, over) in [
        ("vector", "seal", None),
        ("vector-parts", "flag", Some("Copy Path 5")),
        ("vector-instance", "find", None),
        ("vector-changes", "submit", None),
        ("vector-file", "bookmark", None),
        // The link leads to the icon, on another page and inside a frame.
        ("vector-component", "find", Some("Go to component Search")),
    ] {
        if !wanted(name) {
            continue;
        }
        window.events = vec![egui::Event::PointerGone];
        window.core.tabs[tab].reveal(node);
        match over {
            Some(link) if link.starts_with("Go") => {
                window.press(link);
                window.until("the page loads", loaded);
            }
            Some(row) => window.point_at(row),
            None => {}
        }
        window.save(path(name));
    }
    window.core.quit();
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

/// More open projects than the bar has room for: at the end, in the middle with the pointer on
/// a cut name, and in the smallest window.
fn many_tabs(dir: &Path, wanted: &dyn Fn(&str) -> bool, path: &dyn Fn(&str) -> PathBuf) {
    let root = dir.join("data");
    let store = Store::open(&root).unwrap().into();
    for (index, name) in [
        "Storefront checkout and payments",
        "Field notes",
        "Internationalization guidelines",
        "Delivery tracking for couriers",
        "Icons",
        "Onboarding flow, second round",
        "Warehouse dashboard",
        "Loyalty program and rewards",
        "Support console",
    ]
    .iter()
    .enumerate()
    {
        support::empty(&store, &format!("project-{index}"), name);
    }
    drop(store);
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let mut window = Window::open(&dir.join("config"), settings);
    window.until("the database opens", listed);
    let projects = window.core.projects().unwrap().as_ref().unwrap().clone();
    for project in projects {
        window.core.open(project);
    }
    window.until("the project in front loads", loaded);
    window.save_if(wanted("tabs-end"), path("tabs-end"));
    if wanted("tabs") {
        window.core.active = Some(4);
        window.frame();
        window.settle();
        window.events = vec![egui::Event::PointerMoved(egui::pos2(713.0, 29.0))];
        window.save(path("tabs"));
    }
    if wanted("tabs-small") {
        window.events = vec![egui::Event::PointerGone];
        window.resize(SMALLEST);
        window.save(path("tabs-small"));
    }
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
