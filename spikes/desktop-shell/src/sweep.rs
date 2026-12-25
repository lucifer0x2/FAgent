//! `--zoom-sweep`: the fixture board zoomed from Fit in fixed steps around the canvas
//! center, headless, on the same `VelloTarget` the window uses. Per step it prints the
//! engine's draw stats and where the time goes: `draw` encode (CPU), `vello_gpu`
//! render + submit (CPU) and the wait until the GPU is done, for the first draw at that
//! scale (what an interactive zoom pays) and the median of repeats at the same scale.
use crate::board;
use crate::gpu::{self, Gpu};
use crate::parity;
use crate::stats::Samples;
use crate::tabs::Camera;
use crate::vello_target::{ms, VelloTarget};
use fagent_engine_wasm::View;
use fagent_paint_vello::GpuText;
use std::time::Instant;

/// Logical canvas and DPR, as `--parity` (1440 × 900 points at DPR 2).
const CANVAS: (f64, f64) = (1440.0, 900.0);
const PPP: f64 = 2.0;
const DEVICE: (u32, u32) = (2880, 1800);
const STEP: f64 = 1.1;
const MAX_ZOOM: f64 = 4.0;
const REPEATS: usize = 3;
const PASSES: usize = 2;

struct Draw {
    encode: f64,
    submit: f64,
    gpu_wait: f64,
}

impl Draw {
    fn total(&self) -> f64 {
        self.encode + self.submit + self.gpu_wait
    }
}

fn draw_once(
    gpu: &Gpu,
    target: &mut VelloTarget,
    model: &mut fagent_engine_wasm::Model,
    view: &View,
) -> Result<(Draw, fagent_engine_wasm::DrawStats), String> {
    let (stats, timing) = target.render(&gpu.device, &gpu.queue, model, view)?;
    let t = Instant::now();
    gpu.wait_idle();
    let draw = Draw {
        encode: timing.encode_ms,
        submit: timing.submit_ms,
        gpu_wait: ms(t.elapsed()),
    };
    Ok((draw, stats))
}

pub fn run(screens: usize, text: GpuText, layer_texture_min: u16) -> Result<(), String> {
    let gpu = Gpu::new(gpu::instance(), None)?;
    println!(
        "info adapter {} text {text:?} layer_texture_min {layer_texture_min}",
        gpu.describe()
    );
    let mut target = VelloTarget::new(&gpu.device, &gpu.queue, layer_texture_min);
    target.text = text;
    let mut loaded = parity::gpu_board(&gpu, &mut target, screens)?;
    target.ensure_size(&gpu.device, DEVICE.0, DEVICE.1);
    let fit = Camera::fit(board::extent(&loaded.model), CANVAS);
    // Warm the renderer once so the first step does not pay pipeline creation.
    draw_once(&gpu, &mut target, &mut loaded.model, &fit.view(PPP, DEVICE))?;
    println!(
        "sweep columns: pass zoom% device_scale frames nodes glyphs greeked layers analytic \
         first_total first_encode first_submit first_gpu rep_total_p50 rep_encode_p50 rep_submit_p50 rep_gpu_p50"
    );
    // Pass 2 repeats the sweep in the same process: a cost that only pass 1 pays is
    // one-time growth (buffers, caches), not per-scale work.
    for pass in 1..=PASSES {
        sweep(&gpu, &mut target, &mut loaded.model, fit, pass)?;
    }
    Ok(())
}

fn sweep(
    gpu: &Gpu,
    target: &mut VelloTarget,
    model: &mut fagent_engine_wasm::Model,
    mut camera: Camera,
    pass: usize,
) -> Result<(), String> {
    while camera.zoom <= MAX_ZOOM {
        let view = camera.view(PPP, DEVICE);
        let (first, stats) = draw_once(gpu, target, model, &view)?;
        let [mut total, mut encode, mut submit, mut gpu_wait] =
            std::array::from_fn(|_| Samples::default());
        for _ in 0..REPEATS {
            let (d, _) = draw_once(gpu, target, model, &view)?;
            total.push(d.total());
            encode.push(d.encode);
            submit.push(d.submit);
            gpu_wait.push(d.gpu_wait);
        }
        println!(
            "sweep {pass} {:.2} {:.4} {} {} {} {} {} {} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
            camera.zoom * 100.0,
            view.scale,
            stats.frames,
            stats.nodes,
            stats.glyphs,
            stats.greeked,
            stats.layers,
            u8::from(stats.analytic_shadows),
            first.total(),
            first.encode,
            first.submit,
            first.gpu_wait,
            total.pct(0.5),
            encode.pct(0.5),
            submit.pct(0.5),
            gpu_wait.pct(0.5),
        );
        camera.zoom_at(STEP, CANVAS.0 / 2.0, CANVAS.1 / 2.0);
    }
    Ok(())
}
