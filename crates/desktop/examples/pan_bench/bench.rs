//! The app without its window: state, shell and renderer, one redraw at a time.
use super::{passes, project, Page, POINTS, SCALE, SIZE, TICK};
use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    render::{Gpu, Painter},
    secrets::MemorySecrets,
    service::Service,
    session::{SavedTab, Session},
    settings::Settings,
    ui::{self, TITLE_BAR},
};
use fagent_storage::Store;
use std::{
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

/// What one frame took, in ms.
#[derive(Clone, Copy, Default)]
pub struct Cost {
    /// With the slice of a board that still loads.
    pub ui: f64,
    pub board: f64,
    pub paint: f64,
    pub gpu: f64,
    /// Of the board, and its render passes where they are counted.
    pub layers: usize,
    pub passes: Option<usize>,
    /// Pictures made for effects.
    pub pictures: usize,
}

pub struct Bench {
    pub core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    pub gpu: Gpu,
    pub painter: Painter,
    time: f64,
    /// The last frame had no time for all pictures that effects need.
    unfinished: bool,
    /// The frame looked at from near, by its place on the page; none is the middle of the page.
    pub aim: Option<usize>,
}

/// From this zoom on it is [`Bench::aim`] that is looked at.
const NEAR: f64 = 0.45;

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

impl Bench {
    /// Everything it writes is in `dir`.
    pub fn open(dir: &Path, page: &Page, gpu: Gpu, format: wgpu::TextureFormat) -> Self {
        let (config, root) = (dir.join("config"), dir.join("data"));
        let (settings, project, page) = match page {
            Page::Made(frames) => {
                let project = project::seed(&Store::open(&root).unwrap().into(), frames);
                let roots = frames.iter().filter(|op| op["parentId"] == "home").count();
                println!("{roots} frames, {} nodes, {}", frames.len(), gpu.describe());
                (Settings::default(), project, "home".into())
            }
            Page::Saved {
                config,
                project,
                page,
            } => {
                println!("a saved page, {}", gpu.describe());
                let settings = Settings::load(config).unwrap();
                (settings, project.clone(), page.clone())
            }
        };
        let settings = Settings {
            data_root: Some(root),
            ..settings
        };
        let session = Session {
            connection: Session::connection(&settings),
            tabs: vec![SavedTab {
                project: project.clone(),
                name: "Large".into(),
                page,
                camera: None,
                selection: Some("screen-1".into()),
            }],
            active: Some(project),
            ..Session::default()
        };
        session.save(&config).unwrap();
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let service = Service::new(config.clone()).with_known_ports(Vec::new());
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
        let context = egui::Context::default();
        ui::install(&context);
        let mut painter = Painter::new(&gpu, format);
        // There is another frame soon enough.
        painter.wake_with(Arc::new(|| {}));
        Self {
            core: Core::new(backend, config, settings),
            messages,
            context,
            painter,
            gpu,
            time: 0.0,
            unfinished: false,
            aim: None,
        }
    }

    /// One redraw as the window makes it; `target` is asked for when the frame is ready for it.
    /// Its wait is not part of the cost.
    pub fn frame(
        &mut self,
        events: Vec<egui::Event>,
        target: impl FnOnce() -> Option<wgpu::TextureView>,
    ) -> Cost {
        let start = Instant::now();
        while let Ok(message) = self.messages.try_recv() {
            self.core
                .receive(message, Some((&self.gpu, &mut self.painter)));
        }
        self.core.load();
        self.time += TICK;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, POINTS.into())),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(SCALE);
        let (mut actions, mut canvas) = (Vec::new(), None);
        let output = self.context.run_ui(input, |ui| {
            canvas = self.core.build(ui, &mut actions);
        });
        let mut cost = Cost {
            ui: ms(start),
            ..Cost::default()
        };
        let (draws, passes) = (self.painter.draws(), passes::count());
        let start = Instant::now();
        if let Some(canvas) = canvas {
            let scale = f64::from(SCALE);
            let screen = SIZE.into();
            self.unfinished =
                (self.core).draw_board(&self.gpu, &mut self.painter, canvas, scale, screen);
        }
        cost.board = ms(start);
        let now = self.painter.draws();
        cost.layers = now.layers - draws.layers;
        cost.pictures = now.pictures - draws.pictures;
        cost.passes = passes::count().zip(passes).map(|(now, then)| now - then);
        let start = Instant::now();
        let jobs = self.context.tessellate(output.shapes, SCALE);
        self.painter.textures(&self.gpu, &output.textures_delta);
        cost.paint = ms(start);
        if let Some(target) = target() {
            let start = Instant::now();
            self.painter.paint(&self.gpu, &target, SIZE, &jobs, SCALE);
            cost.paint += ms(start);
        }
        self.painter.free_textures(output.textures_delta);
        cost
    }

    pub fn wait(&self) -> f64 {
        let start = Instant::now();
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        ms(start)
    }

    /// Looks at the board at `zoom` and puts the fingers down.
    pub fn start(&mut self, zoom: &str, target: &wgpu::TextureView) {
        self.look(zoom);
        for events in [vec![], touch(), fingers(egui::Vec2::ZERO)] {
            self.settle(events, target);
        }
    }

    /// Draws until no picture is left to be made.
    pub fn settle(&mut self, events: Vec<egui::Event>, target: &wgpu::TextureView) {
        self.frame(events, || Some(target.clone()));
        self.wait();
        loop {
            let is_making = self.painter.is_making();
            self.frame(vec![], || Some(target.clone()));
            self.wait();
            if !is_making && !self.unfinished && !self.painter.is_making() {
                return;
            }
        }
    }

    /// One frame of the pan.
    pub fn step(&mut self, hand: &mut Hand, target: &wgpu::TextureView) -> Cost {
        self.timed(fingers(hand.step()), target)
    }

    /// One frame, started on the screen's beat: without the rest between frames the processors
    /// would run faster than they do in use.
    pub fn timed(&mut self, events: Vec<egui::Event>, target: &wgpu::TextureView) -> Cost {
        let start = Instant::now();
        let mut cost = self.frame(events, || Some(target.clone()));
        cost.gpu = self.wait();
        std::thread::sleep(Duration::from_secs_f64(TICK).saturating_sub(start.elapsed()));
        cost
    }

    pub fn loaded(&self) -> bool {
        self.core
            .tabs
            .first()
            .is_some_and(|tab| tab.document().is_some() && tab.remaining() == 0 && !tab.is_moving())
    }

    /// Puts the middle of the page in the middle of the window at `zoom`, or from near that of [`Bench::aim`].
    pub fn look(&mut self, zoom: &str) {
        let aim = self.aimed();
        let tab = &mut self.core.tabs[0];
        let [x, y, width, height] = tab.board().extent();
        let (w, h) = (f64::from(POINTS[0]), f64::from(POINTS[1]) - 94.0);
        let fit = 0.94 * (w / width).min(h / height);
        let zoom = if zoom == "fit" {
            fit
        } else {
            zoom.parse().unwrap()
        };
        let middle = (x + width / 2.0, y + height / 2.0);
        let (x, y) = aim.filter(|_| zoom > NEAR).unwrap_or(middle);
        tab.camera.zoom = zoom;
        tab.camera.x = w / 2.0 - x * zoom;
        tab.camera.y = h / 2.0 - y * zoom;
    }

    /// The middle of [`Bench::aim`], in px of the board.
    fn aimed(&self) -> Option<(f64, f64)> {
        let at = &self.core.tabs[0].model.placed().nth(self.aim?)?.placement;
        Some((at.x + at.width / 2.0, at.y + at.height / 2.0))
    }

    /// The pointer over the middle of [`Bench::aim`], where the camera has that now.
    pub fn over_aim(&self) -> egui::Event {
        let Some((x, y)) = self.aimed() else {
            return pointer();
        };
        let camera = &self.core.tabs[0].camera;
        let [x, y] = [camera.x + x * camera.zoom, camera.y + y * camera.zoom];
        // Under the tabs.
        egui::Event::PointerMoved(egui::pos2(x as f32, (y + TITLE_BAR) as f32))
    }

    /// The pixels of `window`.
    pub fn rows(&self, window: &wgpu::Texture) -> Vec<u8> {
        let row = SIZE[0] * 4;
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pixels"),
            size: u64::from(row) * u64::from(SIZE[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = (self.gpu.device).create_command_encoder(&Default::default());
        let into = wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        };
        encoder.copy_texture_to_buffer(window.as_image_copy(), into, window.size());
        self.gpu.queue.submit([encoder.finish()]);
        let mapped = |result: Result<_, _>| result.unwrap();
        buffer.slice(..).map_async(wgpu::MapMode::Read, mapped);
        self.wait();
        let rows = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        rows
    }

    /// Forgets every picture that was made for effects.
    pub fn drop_pictures(&self) {
        self.core.tabs[0].drop_pictures();
    }
}

pub fn pointer() -> egui::Event {
    egui::Event::PointerMoved(egui::pos2(960.0, 500.0))
}

pub fn fingers(delta: egui::Vec2) -> Vec<egui::Event> {
    vec![
        pointer(),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// Fingers on the trackpad, without a step yet.
pub fn touch() -> Vec<egui::Event> {
    let mut events = fingers(egui::Vec2::ZERO);
    if let Some(egui::Event::MouseWheel { phase, .. }) = events.last_mut() {
        *phase = egui::TouchPhase::Start;
    }
    events
}

/// Where the fingers go: flicks of growing speed that the system lets run out, in every
/// direction and back, so the camera ends where it began. Points per frame.
#[derive(Default)]
pub struct Hand {
    flick: usize,
    frame: usize,
}

impl Hand {
    /// For all of them.
    pub const SECONDS: f64 = (Self::FLICKS.len() * Self::FLICK) as f64 * TICK;
    const PULL: usize = 10;
    const FLICK: usize = 55;
    /// Direction and peak speed (points per frame).
    const FLICKS: [([f32; 2], f32); 8] = [
        ([0.0, -1.0], 30.0),
        ([0.0, 1.0], 30.0),
        ([-1.0, 0.0], 50.0),
        ([1.0, 0.0], 50.0),
        ([-0.8, -0.6], 80.0),
        ([0.8, 0.6], 80.0),
        ([0.0, -1.0], 100.0),
        ([0.0, 1.0], 100.0),
    ];

    pub fn step(&mut self) -> egui::Vec2 {
        let ([x, y], peak) = Self::FLICKS[self.flick % Self::FLICKS.len()];
        let speed = if self.frame < Self::PULL {
            peak * (self.frame + 1) as f32 / Self::PULL as f32
        } else {
            // The momentum of macOS falls to a third in about a quarter of a second.
            peak * 0.93_f32.powi((self.frame - Self::PULL) as i32)
        };
        self.frame += 1;
        if self.frame == Self::FLICK {
            (self.flick, self.frame) = (self.flick + 1, 0);
        }
        // The system reports whole points.
        (egui::vec2(x, y) * speed).round()
    }
}
