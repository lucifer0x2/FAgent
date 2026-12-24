//! The frames of the bench in a real window, paced by the screen.
use super::{
    bench::{fingers, touch, Bench, Cost, Hand},
    load_average, spread, Args, SIZE, TICK,
};
use fagent_desktop::render::{instance, Gpu};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

/// Opens the window, pans at every zoom and closes it.
pub fn run(args: &Args, dir: &Path) {
    let mut live = Live {
        args,
        dir,
        window: None,
        hand: Hand::default(),
        zoom: 0,
        shown: Vec::new(),
        costs: Vec::new(),
        unseen: 0,
    };
    EventLoop::new().unwrap().run_app(&mut live).unwrap();
}

struct Live<'a> {
    args: &'a Args,
    dir: &'a Path,
    window: Option<(Arc<Window>, wgpu::Surface<'static>, Bench)>,
    hand: Hand,
    zoom: usize,
    /// When each frame of this zoom was presented.
    shown: Vec<Instant>,
    /// CPU time of each frame before it was presented.
    costs: Vec<Cost>,
    /// Frames that could not be presented: another window or a locked screen is in front.
    unseen: usize,
}

impl Live<'_> {
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some((window, surface, bench)) = &mut self.window else {
            return;
        };
        window.request_redraw();
        use wgpu::CurrentSurfaceTexture as Current;
        let measuring = bench.loaded();
        let events = match (measuring, self.shown.len()) {
            (false, _) => vec![],
            (true, 0) => {
                bench.look(&self.args.zooms[self.zoom]);
                self.hand = Hand::default();
                touch()
            }
            _ => fingers(self.hand.step()),
        };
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
                self.unseen += 1;
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if !measuring {
            return;
        }
        self.shown.push(Instant::now());
        self.costs.push(cost);
        if (self.shown.len() as f64) < self.args.seconds / TICK {
            return;
        }
        // The first frames draw the new zoom.
        let gaps: Vec<f64> = self.shown[3..]
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1e3)
            .collect();
        let share = |over: f64| {
            let late = gaps.iter().filter(|gap| **gap > over).count();
            100.0 * late as f64 / gaps.len() as f64
        };
        println!(
            "zoom {:<11} | {} | {:4.1} % | {:4.1} % | {}",
            self.args.zooms[self.zoom],
            spread(gaps.iter().copied()),
            share(1.5e3 * TICK),
            share(2.5e3 * TICK),
            spread(self.costs[3..].iter().map(|c| c.ui + c.board + c.paint)),
        );
        self.shown.clear();
        self.costs.clear();
        self.zoom += 1;
        if self.zoom == self.args.zooms.len() {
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
        let bench = Bench::open(self.dir, self.args.screens, gpu, config.format);
        println!("load average {}", load_average());
        println!("ms, p50 p95 max  | between frames   | > 25   | > 42   | CPU per frame");
        window.request_redraw();
        self.window = Some((window, surface, bench));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::CloseRequested => event_loop.exit(),
            _ => {}
        }
    }
}
