//! What a pinch over a board of small nodes costs the UI thread (Task 61): the board's commands and
//! the strips of all its paths, with the app's strip threads and without. Six frames of 1,980
//! vectors, glyphs or rounded boxes each, on a 4K screen; no GPU is needed.
//!
//! `cargo run --release -p fagent-engine-wasm --example paint_bench -- --sheets --runs 1 --write DIR`
//! `cargo run --release -p fagent-desktop --example sheet_bench -- DIR [--frames N]`
use fagent_desktop::render::threads;
use fagent_engine_wasm::{draw, Model, Placement, View};
use std::path::Path;
use std::time::Instant;

const SIZE: (u16, u16) = (3840, 2160);
const SHEET: (f64, f64) = (1920.0, 1080.0);
const GAP: f64 = 40.0;
const NAMES: [&str; 3] = ["vectors", "glyphs", "boxes"];

/// Six copies of the sheet `name`, three beside each other.
fn board(folder: &Path, name: &str) -> Model {
    let read = |name: &str| std::fs::read(folder.join(name)).expect("--write DIR of paint_bench");
    let sheet: serde_json::Value =
        serde_json::from_slice(&read(&format!("{name}.scene.json"))).expect("a scene");
    let mut model = Model::new();
    let font = &sheet["fonts"][0];
    let text = |key: &str| font[key].as_str().expect("a font");
    let bytes = read("font.ttf");
    model
        .load_font(text("id"), text("hash"), &bytes)
        .expect("font");
    let mut places = Vec::new();
    for index in 0..6 {
        let id = format!("{name}-{index}");
        let mut scene = sheet.clone();
        scene["provenance"]["frameId"] = id.as_str().into();
        model.insert_scene(&scene.to_string()).expect("scene");
        assert!(model.commit(&id), "commit {id}");
        places.push(Placement {
            id,
            x: (index % 3) as f64 * (SHEET.0 + GAP),
            y: (index / 3) as f64 * (SHEET.1 + GAP),
            width: SHEET.0,
            height: SHEET.1,
        });
    }
    model.set_layout(places);
    model
}

fn main() {
    let mut words = std::env::args().skip(1);
    let folder = words.next().expect("usage: sheet_bench DIR [--frames N]");
    let frames = match words.next().as_deref() {
        Some("--frames") => words.next().and_then(|n| n.parse().ok()).expect("a number"),
        _ => 300,
    };
    let mut models = NAMES.map(|name| board(Path::new(&folder), name));
    for threads in [threads::count(), 0] {
        let mut scene = vello_gpu::Scene::new(SIZE.0, SIZE.1);
        scene.set_strip_threads(threads, || {});
        for zoom in [1.0, 0.5] {
            let mut times = [const { Vec::new() }; 3];
            for frame in 0..=frames {
                // Fingers: another scale in every frame, 10 % to each side.
                let scale = 2.0 * zoom * (1.0 + 0.1 * (0.07 * frame as f64).sin());
                let view = View {
                    scale,
                    tx: f64::from(SIZE.0) / 2.0 - 1.5 * SHEET.0 * scale,
                    ty: f64::from(SIZE.1) / 2.0 - SHEET.1 * scale,
                    width: SIZE.0.into(),
                    height: SIZE.1.into(),
                    direct: true,
                    ..View::default()
                };
                // In turn: whatever else the machine does slows all of them.
                for (model, times) in models.iter_mut().zip(&mut times) {
                    let start = Instant::now();
                    scene.reset();
                    draw(&mut scene, model, &view);
                    scene.flush();
                    times.push(start.elapsed().as_secs_f64() * 1e3);
                }
            }
            let middle = times.map(|mut times| {
                // The first one shapes text and makes lines.
                let first = times.remove(0);
                times.sort_by(f64::total_cmp);
                let at = |share: f64| times[(times.len() as f64 * share) as usize];
                (at(0.5), at(0.95), first)
            });
            for (name, (half, most, first)) in NAMES.into_iter().zip(middle) {
                println!(
                    "{threads} threads, {:.0} %, {name}: p50 {half:.2} p95 {most:.2} ms, first {first:.1} ms",
                    100.0 * zoom
                );
            }
            println!(
                "  vectors take {:.2} times as long as glyphs",
                middle[0].0 / middle[1].0
            );
        }
    }
}
