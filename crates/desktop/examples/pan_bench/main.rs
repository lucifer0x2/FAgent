//! How evenly the board pans and zooms: the app's own state, shell and renderer on a large
//! synthetic project, moved by scripted trackpad flicks at several zooms, then drawn anew at each
//! of them as a pinch does. Everything lives in a temporary directory.
//!
//! `cargo run --release -p fagent-desktop --example pan_bench -- [--window] [--screens N]
//! [--sheet vector|text|rect|cards|fade|shape|soft|hole|joined|taper|curve|wallet] [--bars plain|blur|glass|blend|badge] [--seconds N] [--zoom fit,0.16,1]
//! [--threads 0,3]`
//!
//! Offscreen (the default) it starts a frame on every beat of a 60 Hz screen, waits for the GPU
//! and prints what the frame cost. With `--window` it opens a real window for about as long and
//! prints the time between the frames on the screen; the window has to stay in sight. With `--threads` it
//! compares these numbers of strip threads, in turns within one process. With `--sheet` the board
//! has sheets of small nodes or cards instead of screens (`sheets`), looked at from 100 % and 50 %, or for
//! `wallet` from much nearer. With
//! `--bars` every screen has a translucent bar over its cards, which may blur what is behind it or
//! blend with it, or in place of that a badge which blends with one of its cards.
mod bench;
mod project;
#[path = "../support/screen.rs"]
mod screen;
mod sheets;
mod window;

use bench::{pointer, Bench, Cost, Hand};
use fagent_desktop::render::{instance, Gpu};
use std::path::Path;

/// A maximized window on a 4K screen used at 1920 × 1080.
const POINTS: [f32; 2] = [1920.0, 1080.0];
const SCALE: f32 = 2.0;
const SIZE: [u32; 2] = [3840, 2160];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
/// One frame of a 60 Hz screen.
const TICK: f64 = 1.0 / 60.0;

struct Args {
    window: bool,
    screens: usize,
    /// The kind of the nodes on the sheets, when the board has sheets.
    sheet: Option<String>,
    /// What is over the cards of the screens, if anything.
    bars: Option<String>,
    seconds: f64,
    zooms: Vec<String>,
    /// Numbers of strip threads to compare.
    threads: Vec<usize>,
}

impl Args {
    /// What makes the frames of the board.
    fn operations(&self) -> Vec<serde_json::Value> {
        match &self.sheet {
            Some(kind) => sheets::operations(kind),
            None => project::operations(self.screens, self.bars.as_deref()),
        }
    }
}

fn args() -> Args {
    let mut args = Args {
        window: false,
        screens: 240,
        sheet: None,
        bars: None,
        seconds: 6.0,
        zooms: ["fit", "0.13", "0.16", "0.2", "0.5", "1"]
            .map(String::from)
            .to_vec(),
        threads: Vec::new(),
    };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .unwrap_or_else(|| panic!("{word} needs a value"))
        };
        match word.as_str() {
            "--window" => args.window = true,
            "--screens" => args.screens = value().parse().unwrap(),
            "--sheet" => {
                let sheet = value();
                let zooms: &[&str] = match sheet.as_str() {
                    "wallet" => &["2", "4", "8", "12", "16", "24", "40", "64"],
                    _ => &["1", "0.5"],
                };
                args.zooms = zooms.iter().copied().map(String::from).collect();
                args.sheet = Some(sheet);
            }
            "--bars" => args.bars = Some(value()),
            "--seconds" => args.seconds = value().parse().unwrap(),
            "--zoom" => args.zooms = value().split(',').map(String::from).collect(),
            "--threads" => {
                args.threads = value().split(',').map(|n| n.parse().unwrap()).collect();
            }
            _ => panic!("unknown option {word}"),
        }
    }
    args
}

/// `p50 p95 max` of `samples`.
fn spread(samples: impl Iterator<Item = f64>) -> String {
    let mut samples: Vec<f64> = samples.collect();
    samples.sort_by(f64::total_cmp);
    if samples.is_empty() {
        return "    -     -     -".into();
    }
    let at = |q: f64| samples[((samples.len() - 1) as f64 * q).round() as usize];
    format!("{:5.1} {:5.1} {:5.1}", at(0.5), at(0.95), at(1.0))
}

fn load_average() -> String {
    let output = std::process::Command::new("uptime").output();
    let text = output.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let text = text.unwrap_or_default();
    text.rsplit(": ").next().unwrap_or_default().trim().into()
}

fn report(name: &str, costs: &[Cost]) {
    let whole = |c: &Cost| c.ui + c.board + c.paint + c.gpu;
    let late = costs.iter().filter(|c| whole(c) > 1e3 * TICK).count();
    println!(
        "{name:<17} | {} | {} | {} | {} | {} | {:4.0} %    | {}",
        spread(costs.iter().map(|c| c.ui)),
        spread(costs.iter().map(|c| c.board)),
        spread(costs.iter().map(|c| c.paint)),
        spread(costs.iter().map(|c| c.gpu)),
        spread(costs.iter().map(whole)),
        100.0 * late as f64 / costs.len().max(1) as f64,
        spread(on_screen(costs).into_iter()),
    );
}

/// Time between frames on a screen of 60 Hz that shows each one at the first refresh after its
/// GPU work, with two frames under way at most, as the window's surface has them.
fn on_screen(costs: &[Cost]) -> Vec<f64> {
    let refresh = 1e3 * TICK;
    let (mut cpu, mut gpu) = (0.0_f64, 0.0_f64);
    let mut shown = vec![0.0, 0.0];
    for cost in costs {
        cpu = cpu.max(shown[shown.len() - 2]) + cost.ui + cost.board + cost.paint;
        gpu = cpu.max(gpu) + cost.gpu;
        let last = shown[shown.len() - 1];
        shown.push(((gpu / refresh).ceil() * refresh).max(last + refresh));
    }
    shown
        .windows(2)
        .skip(2)
        .map(|pair| pair[1] - pair[0])
        .collect()
}

/// One zoom step around where the camera is.
fn pinch(bench: &mut Bench, step: usize, target: &wgpu::TextureView) -> Cost {
    let factor = if step.is_multiple_of(2) {
        1.004
    } else {
        1.0 / 1.004
    };
    bench.timed(vec![pointer(), egui::Event::Zoom(factor)], target)
}

/// Pans and zooms with each number of strip threads in turns, so that whatever else the machine
/// does hits all of them alike.
fn compare_threads(args: &Args, bench: &mut Bench, target: &wgpu::TextureView) {
    const TURNS: usize = 8;
    // After the first ones, in which new threads make their buffers.
    const FIRST: usize = 2;
    let steps = FIRST + (args.seconds / TICK) as usize / TURNS;
    for zoom in &args.zooms {
        for panning in [true, false] {
            let mut costs = Vec::new();
            for turn in 0..TURNS {
                for at in 0..args.threads.len() {
                    let threads = args.threads[(at + turn) % args.threads.len()];
                    bench.painter.set_strip_threads(threads);
                    // Every turn takes the same way over the board, on a new sheet.
                    bench.painter.release_board(&bench.gpu);
                    bench.start(zoom, target);
                    let mut hand = Hand::default();
                    for step in 0..steps {
                        let cost = if panning {
                            bench.step(&mut hand, target)
                        } else {
                            pinch(bench, step, target)
                        };
                        if step >= FIRST {
                            costs.push((threads, cost));
                        }
                    }
                }
            }
            for threads in &args.threads {
                let costs = costs.iter().filter(|(of, _)| of == threads);
                let costs: Vec<Cost> = costs.map(|(_, cost)| *cost).collect();
                let motion = if panning { "pan" } else { "pinch" };
                report(&format!("{motion} {zoom}, {threads} thr."), &costs);
            }
        }
    }
    println!("load average {}", load_average());
}

fn offscreen(args: &Args, dir: &Path) {
    let gpu = Gpu::new(instance(), None).expect("a GPU");
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = target.create_view(&Default::default());
    let mut bench = Bench::open(dir, &args.operations(), gpu, FORMAT);
    println!("load average {}", load_average());
    println!(
        "ms, p50 p95 max   | ui and loading   | board            | paint            \
         | GPU wait         | whole frame      | > 16.7 ms | between frames, 60 Hz"
    );
    while !bench.core.tabs.first().is_some_and(|tab| tab.placed) {
        bench.frame(Vec::new(), || Some(target.clone()));
        bench.wait();
    }
    bench.start("0.2", &target);
    let (mut hand, mut costs) = (Hand::default(), Vec::new());
    while !bench.loaded() {
        costs.push(bench.step(&mut hand, &target));
    }
    report("loading, 0.2", &costs);
    if !args.threads.is_empty() {
        compare_threads(args, &mut bench, &target);
        bench.core.quit();
        return;
    }
    for zoom in &args.zooms {
        bench.start(zoom, &target);
        let mut hand = Hand::default();
        let frames = (args.seconds / TICK) as usize;
        let costs: Vec<Cost> = (0..frames)
            .map(|_| bench.step(&mut hand, &target))
            .collect();
        report(&format!("zoom {zoom}"), &costs);
    }
    // Around each zoom: every step is a new picture, a little closer or further.
    for zoom in &args.zooms {
        bench.start(zoom, &target);
        let costs: Vec<Cost> = (0..60)
            .map(|step| pinch(&mut bench, step, &target))
            .collect();
        report(&format!("pinching at {zoom}"), &costs);
    }
    // In and out between the whole page and 100%.
    bench.start("fit", &target);
    let costs: Vec<Cost> = (0..240)
        .map(|step| {
            let factor = if step % 120 < 60 { 1.05 } else { 1.0 / 1.05 };
            let pinch = vec![pointer(), egui::Event::Zoom(factor)];
            bench.timed(pinch, &target)
        })
        .collect();
    report("pinching", &costs);
    let [_, _, width, height] = bench.core.tabs[0].board().extent();
    println!("board {width:.0} x {height:.0}");
    println!("load average {}", load_average());
    bench.core.quit();
}

fn main() {
    let args = args();
    let dir = tempfile::tempdir().unwrap();
    if args.window {
        window::run(&args, dir.path());
    } else {
        offscreen(&args, dir.path());
    }
}
