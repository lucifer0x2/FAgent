//! Task 47 phase 0b spike: a native window (winit) with egui and `vello_gpu` on one wgpu
//! device. See `docs/DESKTOP.md` "Spike (phase 0b)" for the gates and results.
//!
//! Usage: `desktop-shell [--screens N] [--empty] [--self-test [--pause-ms MS]] [--parity [--runs R] [--out DIR]] [--zoom-sweep] [--text outlines|glyph-run|atlas] [--frame-log] [--auto-zoom] [--layer-texture-min PX]`
//! - default: the window with two tabs (the fixture board and a small one), a text field
//!   and a tray icon;
//! - `--parity`: headless gate 1 (GPU vs `vello_cpu`) and gate 4 draw times;
//! - `--self-test`: the window runs a scripted hide/show/quit through the same code paths
//!   as the close button and the tray menu, and prints `selftest <step> pass|fail`.
mod app;
mod auto_zoom;
mod board;
mod frame_log;
mod gpu;
mod ime_log;
mod parity;
mod platform;
mod render;
mod selftest;
mod session;
mod stats;
mod sweep;
mod tabs;
mod tray;
mod ui;
mod ui_fonts;
mod vello_target;

// The synthetic fixture and its board helpers are shared with the engine's paint_bench
// example (read-only reuse, so the spike draws exactly the board that bench measures).
#[path = "../../../crates/engine-wasm/examples/paint_bench/board.rs"]
#[allow(dead_code)]
mod bench_board;
#[path = "../../../crates/engine-wasm/examples/paint_bench/fixture.rs"]
#[allow(dead_code)]
mod fixture;

use fagent_paint_vello::GpuText;
use std::path::PathBuf;

pub struct Args {
    pub screens: usize,
    pub runs: usize,
    pub parity: bool,
    pub zoom_sweep: bool,
    /// GPU text in the window and the zoom sweep (`--parity` always uses outlines).
    pub text: GpuText,
    /// Window: one `frame …` timing line per redraw on stdout.
    pub frame_log: bool,
    /// Window: zoom from Fit to 400% one step per drawn board, then quit.
    pub auto_zoom: bool,
    /// Window and zoom sweep: minimum side of `vello_gpu` layer textures.
    pub layer_texture_min: u16,
    pub self_test: bool,
    pub empty: bool,
    /// Self-test: how long each phase is held (external RSS sampling).
    pub pause_ms: u64,
    pub out: Option<PathBuf>,
}

const USAGE: &str =
    "usage: desktop-shell [--screens N] [--empty] [--self-test [--pause-ms MS]] [--parity [--runs R] [--out DIR]] [--zoom-sweep] [--text outlines|glyph-run|atlas] [--frame-log] [--auto-zoom] [--layer-texture-min PX]";

fn args() -> Args {
    let mut args = Args {
        screens: board::DEFAULT_SCREENS,
        runs: 60,
        parity: false,
        zoom_sweep: false,
        text: GpuText::Outlines,
        frame_log: false,
        auto_zoom: false,
        layer_texture_min: vello_target::LAYER_TEXTURE_MIN,
        self_test: false,
        empty: false,
        pause_ms: 300,
        out: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().unwrap_or_else(|| panic!("{USAGE}"));
        match flag.as_str() {
            "--screens" => args.screens = value().parse().expect(USAGE),
            "--runs" => args.runs = value().parse().expect(USAGE),
            "--out" => args.out = Some(PathBuf::from(value())),
            "--pause-ms" => args.pause_ms = value().parse().expect(USAGE),
            "--parity" => args.parity = true,
            "--zoom-sweep" => args.zoom_sweep = true,
            "--text" => args.text = text_mode(&value()),
            "--frame-log" => args.frame_log = true,
            "--auto-zoom" => args.auto_zoom = true,
            "--layer-texture-min" => args.layer_texture_min = value().parse().expect(USAGE),
            "--self-test" => args.self_test = true,
            "--empty" => args.empty = true,
            _ => panic!("{USAGE}"),
        }
    }
    args
}

fn text_mode(name: &str) -> GpuText {
    match name {
        "outlines" => GpuText::Outlines,
        "glyph-run" => GpuText::GlyphRun,
        "atlas" => GpuText::Atlas,
        _ => panic!("{USAGE}"),
    }
}

fn main() {
    let args = args();
    // The self-test saves a session file: never into the real OS config dir.
    if args.self_test && std::env::var_os("FAGENT_DESKTOP_CONFIG_DIR").is_none() {
        eprintln!("--self-test needs FAGENT_DESKTOP_CONFIG_DIR (a temporary directory)");
        std::process::exit(2);
    }
    if args.zoom_sweep {
        if let Err(e) = sweep::run(args.screens, args.text, args.layer_texture_min) {
            eprintln!("zoom sweep: {e}");
            std::process::exit(2);
        }
        return;
    }
    if args.parity {
        match parity::run(args.screens, args.runs, args.out.as_deref()) {
            Ok(true) => {}
            Ok(false) => std::process::exit(1),
            Err(e) => {
                eprintln!("parity: {e}");
                std::process::exit(2);
            }
        }
        return;
    }
    std::process::exit(run_window(args));
}

/// The window app; returns the exit code (failed self-test checks, or 0).
fn run_window(args: Args) -> i32 {
    let event_loop = match winit::event_loop::EventLoop::<app::UserEvent>::with_user_event().build()
    {
        Ok(event_loop) => event_loop,
        Err(e) => {
            eprintln!("event loop: {e}");
            return 2;
        }
    };
    let proxy = event_loop.create_proxy();
    tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        let _ = proxy.send_event(app::UserEvent::Menu(event));
    })));
    let mut app = app::App::new(args, event_loop.create_proxy());
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("event loop: {e}");
        return 2;
    }
    app.self_test.map_or(0, |t| t.failures as i32)
}
