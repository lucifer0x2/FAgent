//! The frames of the bench in a real window, paced as the app's.
use super::{
    bench::{fingers, touch, Bench, Cost, Hand},
    load_average, pointer, screen, spread, Args, SIZE, TICK,
};
use fagent_desktop::{
    pace::Pace,
    render::{instance, Gpu},
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

/// Opens the window, pans and pinches at every zoom, and closes it.
pub fn run(args: &Args, dir: &Path) {
    screen::watch();
    let mut live = Live {
        args,
        dir,
        window: None,
        hand: Hand::default(),
        turn: 0,
        presented: Vec::new(),
        costs: Vec::new(),
        unseen: 0,
    };
    EventLoop::new().unwrap().run_app(&mut live).unwrap();
}

struct Live<'a> {
    args: &'a Args,
    dir: &'a Path,
    window: Option<(Pace, wgpu::Surface<'static>, Bench)>,
    hand: Hand,
    /// Panning at the first zoom, pinching there, panning at the second, and so on.
    turn: usize,
    /// When each frame of this turn was handed to the system.
    presented: Vec<Instant>,
    /// CPU time of each frame before it was presented.
    costs: Vec<Cost>,
    /// Frames that could not be presented: another window or a locked screen is in front.
    unseen: usize,
}

impl Live<'_> {
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some((pace, surface, bench)) = &mut self.window else {
            return;
        };
        pace.begin();
        pace.want();
        let zoom = &self.args.zooms[self.turn / 2];
        let pinching = self.turn % 2 == 1;
        use wgpu::CurrentSurfaceTexture as Current;
        let measuring = bench.loaded();
        let events = match (measuring, self.presented.len()) {
            (false, _) => vec![],
            (true, 0) => {
                bench.look(zoom);
                self.hand = Hand::default();
                touch()
            }
            // In and out, each step smaller than the one before it.
            (true, frame) if pinching => {
                let step = 0.036 * (1.0 - (frame % 40) as f32 / 40.0);
                let step = if (frame / 40).is_multiple_of(2) {
                    step
                } else {
                    -step
                };
                vec![pointer(), egui::Event::Zoom(step.exp())]
            }
            _ => fingers(self.hand.step()),
        };
        screen::note(self.turn as f64);
        let mut frame = None;
        let cost = bench.frame(events, || match surface.get_current_texture() {
            Current::Success(next) | Current::Suboptimal(next) => {
                let view = next.texture.create_view(&Default::default());
                frame = Some(next);
                Some(view)
            }
            // The window is not on screen.
            _ => None,
        });
        match frame {
            Some(frame) => bench.gpu.queue.present(frame),
            None => {
                // The first ones come before the window is there.
                self.unseen += usize::from(measuring);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if !measuring {
            return;
        }
        self.presented.push(Instant::now());
        self.costs.push(cost);
        if (self.presented.len() as f64) < self.args.seconds / TICK {
            return;
        }
        // The first frames draw the new zoom. Where the screen does not tell, a frame counts from
        // when the system had it.
        let mut shown = screen::take();
        // The last frames of the turn before came to the screen in this one.
        shown.retain(|shown| shown.1 == self.turn as f64);
        let mut shown: Vec<f64> = shown.iter().map(|shown| shown.0).collect();
        if shown.is_empty() {
            let since = |at: &Instant| at.duration_since(self.presented[0]).as_secs_f64();
            shown = self.presented.iter().map(since).collect();
        }
        let gaps: Vec<f64> = shown[3.min(shown.len())..]
            .windows(2)
            .map(|pair| (pair[1] - pair[0]) * 1e3)
            .collect();
        let share = |over: f64| {
            let late = gaps.iter().filter(|gap| **gap > over).count();
            100.0 * late as f64 / gaps.len() as f64
        };
        println!(
            "{:<5} at {zoom:<7} | {} | {:4.1} % | {:4.1} % | {}",
            if pinching { "pinch" } else { "pan" },
            spread(gaps.iter().copied()),
            share(1.5e3 * TICK),
            share(2.5e3 * TICK),
            spread(self.costs[3..].iter().map(|c| c.ui + c.board + c.paint)),
        );
        self.presented.clear();
        self.costs.clear();
        self.turn += 1;
        if self.turn == 2 * self.args.zooms.len() {
            println!("load average {}", load_average());
            if self.unseen > 0 {
                println!("NOT VALID: {} frames were not on screen", self.unseen);
            }
            bench.core.quit();
            event_loop.exit();
        }
    }
}

impl ApplicationHandler for Live<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("FAgent pan bench")
            .with_inner_size(PhysicalSize::new(SIZE[0], SIZE[1]));
        let window = Arc::new(event_loop.create_window(attributes).unwrap());
        let instance = instance();
        let surface = instance.create_surface(window.clone()).unwrap();
        let gpu = Gpu::new(instance, Some(&surface)).expect("a GPU");
        let mut config = surface
            .get_default_config(&gpu.adapter, SIZE[0], SIZE[1])
            .unwrap();
        config.format = config.format.remove_srgb_suffix();
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let mut bench = Bench::open(self.dir, &self.args.page(), gpu, config.format);
        bench.aim = self.args.aim;
        println!("load average {}", load_average());
        println!("ms, p50 p95 max  | between frames   | > 25   | > 42   | CPU per frame");
        let pace = Pace::new(&window, true);
        pace.want();
        self.window = Some((pace, surface, bench));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::CloseRequested => event_loop.exit(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let pace = self.window.as_ref().map(|window| &window.0);
        event_loop.set_control_flow(match pace.and_then(Pace::wake) {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}
