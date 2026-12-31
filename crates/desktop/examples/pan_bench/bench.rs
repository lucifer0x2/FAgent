//! The app without its window: state, shell and renderer, one redraw at a time.
use super::{project, POINTS, SCALE, SIZE, TICK};
use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    render::{Gpu, Painter},
    secrets::MemorySecrets,
    service::Service,
    session::{SavedTab, Session},
    settings::Settings,
    ui,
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
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

impl Bench {
    pub fn open(
        dir: &Path,
        frames: &[serde_json::Value],
        gpu: Gpu,
        format: wgpu::TextureFormat,
    ) -> Self {
        let (config, root) = (dir.join("config"), dir.join("data"));
        let project = project::seed(&Store::open(&root).unwrap().into(), frames);
        let roots = frames.iter().filter(|op| op["parentId"] == "home").count();
        println!("{roots} frames, {} nodes, {}", frames.len(), gpu.describe());
        let settings = Settings {
            data_root: Some(root),
            ..Settings::default()
        };
        let session = Session {
            connection: Session::connection(&settings),
            tabs: vec![SavedTab {
                project: project.clone(),
                name: "Large".into(),
                page: "home".into(),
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
        Self {
            core: Core::new(backend, config, settings),
            messages,
            context,
            painter: Painter::new(&gpu, format),
            gpu,
            time: 0.0,
            unfinished: false,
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
        let start = Instant::now();
        if let Some(canvas) = canvas {
            let scale = f64::from(SCALE);
            let screen = SIZE.into();
            self.unfinished =
                (self.core).draw_board(&self.gpu, &mut self.painter, canvas, scale, screen);
        }
        cost.board = ms(start);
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
            self.frame(events, || Some(target.clone()));
            self.wait();
            while self.unfinished {
                self.frame(vec![], || Some(target.clone()));
                self.wait();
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

    /// Puts the middle of the page in the middle of the window at `zoom`.
    pub fn look(&mut self, zoom: &str) {
        let tab = &mut self.core.tabs[0];
        let [x, y, width, height] = tab.board().extent();
        let (w, h) = (f64::from(POINTS[0]), f64::from(POINTS[1]) - 94.0);
        let fit = 0.94 * (w / width).min(h / height);
        let zoom = if zoom == "fit" {
            fit
        } else {
            zoom.parse().unwrap()
        };
        tab.camera.zoom = zoom;
        tab.camera.x = w / 2.0 - (x + width / 2.0) * zoom;
        tab.camera.y = h / 2.0 - (y + height / 2.0) * zoom;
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
