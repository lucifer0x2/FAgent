//! Gate 1 and gate 4 without a window: the fixture board drawn by `vello_gpu` into the
//! same offscreen target the window shows, read back and compared with `vello_cpu`
//! (straight RGBA8; a pixel fails when any channel differs by > 8, a view passes below
//! 0.5%: the gate of `spikes/native-paint-parity` used by `spikes/vello-gpu/parity.mjs`),
//! then draw timings at Fit and 100%.
use crate::board::{self, Loaded};
use crate::gpu::{self, Gpu};
use crate::stats::Samples;
use crate::tabs::Camera;
use crate::vello_target::{ms, VelloTarget, LAYER_TEXTURE_MIN};
use fagent_engine_wasm::{draw, View};
use fagent_paint_vello::pixmap_source;
use fagent_paint_vello::vello_common::peniko::ImageAlphaType;
use std::path::Path;
use std::time::Instant;

/// Device canvas: 1440 × 900 points at DPR 2, as `test:engine-board` measures.
const CANVAS: (f64, f64) = (1440.0, 900.0);
const PPP: f64 = 2.0;
const DEVICE: (u32, u32) = (2880, 1800);
const CHANNEL: u8 = 8;
const MAX_FRACTION: f64 = 0.005;

pub struct Diff {
    pub over: usize,
    /// Failing pixels whose alpha is below 128 in both images (soft shadow edges, where
    /// unpremultiplying amplifies a 1-step premultiplied difference).
    pub translucent: usize,
    pub max: u8,
    pub pixels: usize,
}

impl Diff {
    pub fn fraction(&self) -> f64 {
        self.over as f64 / self.pixels as f64
    }
    pub fn pass(&self) -> bool {
        self.fraction() < MAX_FRACTION
    }
}

/// Straight RGBA8 comparison; `over_white` first composites both over white.
pub fn compare(a: &[u8], b: &[u8], over_white: bool) -> Diff {
    assert_eq!(a.len(), b.len(), "compared images differ in size");
    assert_eq!(a.len() % 4, 0, "RGBA8 expected");
    let flat = |p: &[u8; 4]| -> [u8; 4] {
        if !over_white {
            return *p;
        }
        let a = u32::from(p[3]);
        let c = |v: u8| ((u32::from(v) * a + 255 * (255 - a) + 127) / 255) as u8;
        [c(p[0]), c(p[1]), c(p[2]), 255]
    };
    let (mut over, mut translucent, mut max) = (0, 0, 0u8);
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        let (x, y) = (flat(pa), flat(pb));
        let d = (0..4).map(|i| x[i].abs_diff(y[i])).max().unwrap_or(0);
        max = max.max(d);
        if d > CHANNEL {
            over += 1;
            translucent += usize::from(pa[3] < 128 && pb[3] < 128);
        }
    }
    Diff {
        over,
        translucent,
        max,
        pixels: a.len() / 4,
    }
}

pub fn views(loaded: &Loaded) -> [(&'static str, View); 3] {
    let fit = Camera::fit(board::extent(&loaded.model), CANVAS);
    let hundred = Camera::hundred(board::first_frame(&loaded.model));
    // 37%: above the analytic-shadow threshold, so frame backdrops use the blur filter.
    let mut mid = hundred;
    mid.zoom_at(0.37, 0.0, 0.0);
    [
        ("fit", fit.view(PPP, DEVICE)),
        ("100", hundred.view(PPP, DEVICE)),
        ("37", mid.view(PPP, DEVICE)),
    ]
}

/// `vello_cpu` reference of `view` as straight RGBA8.
pub fn cpu_render(loaded: &mut Loaded, view: &View, size: (u32, u32)) -> Vec<u8> {
    let mut ctx = vello_cpu::RenderContext::new(size.0 as u16, size.1 as u16);
    draw(&mut ctx, &mut loaded.model, view);
    let mut pixmap = vello_cpu::Pixmap::new(size.0 as u16, size.1 as u16);
    ctx.flush();
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::Alpha)
}

pub fn cpu_board(screens: usize) -> Result<Loaded, String> {
    let fx = board::fixture(screens);
    let (rgba, w, h) = board::image_rgba();
    board::load(&fx, pixmap_source(rgba, w, h)?)
}

pub fn gpu_board(gpu: &Gpu, target: &mut VelloTarget, screens: usize) -> Result<Loaded, String> {
    let fx = board::fixture(screens);
    let (rgba, w, h) = board::image_rgba();
    let image = target.upload_image(&gpu.device, &gpu.queue, &rgba, w, h);
    board::load(&fx, image)
}

pub fn write_png(path: &Path, rgba: &[u8], size: (u32, u32)) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

/// Runs both gates; returns false when a parity view fails.
pub fn run(screens: usize, runs: usize, out: Option<&Path>) -> Result<bool, String> {
    let gpu = Gpu::new(gpu::instance(), None)?;
    println!("info adapter {}", gpu.describe());
    let mut target = VelloTarget::new(&gpu.device, &gpu.queue, LAYER_TEXTURE_MIN);
    let mut gpu_board = gpu_board(&gpu, &mut target, screens)?;
    let mut cpu_board = cpu_board(screens)?;
    println!(
        "info board frames={} scene_nodes={} compute_ms={:.0}",
        gpu_board.frames, gpu_board.scene_nodes, gpu_board.compute_ms
    );
    target.ensure_size(&gpu.device, DEVICE.0, DEVICE.1);
    let mut all_pass = true;
    for (name, view) in views(&gpu_board) {
        let (stats, _) = target.render(&gpu.device, &gpu.queue, &mut gpu_board.model, &view)?;
        let gpu_px = target
            .read_straight(&gpu.device, &gpu.queue)
            .ok_or("readback failed")?;
        let cpu_px = cpu_render(&mut cpu_board, &view, DEVICE);
        let straight = compare(&gpu_px, &cpu_px, false);
        let white = compare(&gpu_px, &cpu_px, true);
        all_pass &= straight.pass() && white.pass();
        println!(
            "parity {name} scale={:.4} frames={} nodes={} over8_straight={:.4}% translucent={} max_straight={} \
             over8_white={:.4}% max_white={} verdict={}",
            view.scale,
            stats.frames,
            stats.nodes,
            straight.fraction() * 100.0,
            straight.translucent,
            straight.max,
            white.fraction() * 100.0,
            white.max,
            if straight.pass() && white.pass() { "PASS" } else { "FAIL" }
        );
        if let Some(dir) = out {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            write_png(&dir.join(format!("{name}-gpu.png")), &gpu_px, DEVICE)?;
            write_png(&dir.join(format!("{name}-cpu.png")), &cpu_px, DEVICE)?;
        }
    }
    bench(&gpu, &mut target, &mut gpu_board, runs)?;
    Ok(all_pass)
}

/// Gate 4 draw time: CPU-side wall time from `draw` start until the GPU reports the
/// submission done (`device.poll(wait)`), plus the encode share; no timestamp queries.
fn bench(
    gpu: &Gpu,
    target: &mut VelloTarget,
    loaded: &mut Loaded,
    runs: usize,
) -> Result<(), String> {
    for (name, view) in views(loaded) {
        let (mut total, mut encode, mut submit) =
            (Samples::default(), Samples::default(), Samples::default());
        for i in 0..runs + 3 {
            let t = Instant::now();
            let (_, timing) = target.render(&gpu.device, &gpu.queue, &mut loaded.model, &view)?;
            gpu.wait_idle();
            if i >= 3 {
                total.push(ms(t.elapsed()));
                encode.push(timing.encode_ms);
                submit.push(timing.submit_ms);
            }
        }
        println!(
            "draw {name} runs={runs} total_p50_ms={:.2} total_p95_ms={:.2} encode_p50_ms={:.2} encode_p95_ms={:.2} \
             submit_p50_ms={:.2}",
            total.pct(0.5),
            total.pct(0.95),
            encode.pct(0.5),
            encode.pct(0.95),
            submit.pct(0.5)
        );
    }
    Ok(())
}
