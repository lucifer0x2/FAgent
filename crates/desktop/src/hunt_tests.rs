//! Damaged projects, as an old version, another program or a broken disk may leave them, go
//! through everything the app does with a project: the document, the tab and its engine, the
//! cards with a random node in the inspector, and the painter. None may panic. `SEEDS=0..20000`
//! tries more of them than the test does by itself.
mod damage;
mod project;

use crate::{
    backend::Live,
    board::{Document, ResourceKind},
    covers::picture::{Sketch, Start, Step},
    guard::{guarded, plan, Fault},
    service::Status,
    settings::Settings,
    source::Design,
    tab::{fixture, Tab},
    ui::{self, Shell, UiState},
};
use damage::Rng;
use fagent_engine_wasm::{draw, View};
use fagent_paint_core::DecodedImage;
use fagent_paint_vello::pixmap_source;
use serde_json::Value;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use vello_cpu::{Pixmap, RenderContext};

/// Longer than this for one project would be a window that hangs. A debug build on a busy
/// machine is many times slower than the app.
const PATIENCE: Duration = Duration::from_secs(20);
const THREADS: usize = 4;

fn seeds() -> std::ops::Range<u64> {
    let Ok(range) = std::env::var("SEEDS") else {
        return 0..300;
    };
    let (from, to) = range.split_once("..").expect("SEEDS=from..to");
    from.parse().unwrap()..to.parse().unwrap()
}

/// A window around one tab, without a GPU.
struct Window {
    context: egui::Context,
    tab: Tab,
    state: UiState,
    time: f64,
}

/// A new context reads its fonts, which takes longer than a project.
fn context() -> egui::Context {
    let context = egui::Context::default();
    ui::install(&context);
    context.enable_accesskit();
    context
}

impl Window {
    fn new(context: &egui::Context, project: &str) -> Self {
        Self {
            context: context.clone(),
            tab: Tab::new(project.into(), "Hunted".into()),
            state: UiState::default(),
            time: context.input(|input| input.time),
        }
    }

    /// Computes the page, with fonts and images as they are asked for.
    fn load(&mut self) {
        while self.tab.has_work() {
            fixture::step(&mut self.tab);
            for resource in self.tab.take_requests() {
                match resource.kind {
                    ResourceKind::Font => self.tab.font(resource, Some(fixture::FONT_BYTES)),
                    ResourceKind::Image => {
                        let image = picture();
                        let source = pixmap_source(image.rgba, image.width, image.height).ok();
                        self.tab.image(resource, source);
                    }
                }
            }
        }
    }

    /// One pass over the whole shell.
    fn pass(&mut self) {
        self.time += 0.5;
        let size = egui::vec2(1440.0, 900.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(self.time),
            ..egui::RawInput::default()
        };
        let output = self.context.run_ui(input, |ui| {
            let shell = Shell {
                tabs: std::slice::from_mut(&mut self.tab),
                active: Some(0),
                projects: None,
                opened: &Default::default(),
                status: &Status::default(),
                running: true,
                problem: None,
                settings: &Settings::default(),
                agents: &crate::agents::Agents::unavailable(""),
                memory: None,
                state: &mut self.state,
            };
            ui::build(ui, shell, &mut Vec::new());
        });
        output.drop_without_applying_deltas();
    }

    /// The board on the CPU, by the engine's own drawing.
    fn paint(&mut self, zoom: f64) {
        self.tab.reach(Fault::Drawing);
        let (width, height) = (320, 200);
        let mut context = RenderContext::new(width, height);
        let view = View {
            scale: zoom,
            width: width.into(),
            height: height.into(),
            ..View::default()
        };
        draw(&mut context, &mut self.tab.model, &view);
        context.flush();
        let mut pixels = Pixmap::new(width, height);
        context.render(&mut pixels, &mut vello_cpu::Resources::new());
    }
}

fn picture() -> DecodedImage {
    DecodedImage {
        width: 3,
        height: 2,
        rgba: [200, 120, 40, 255].repeat(6),
        reversed: [false; 2],
    }
}

/// What the library does with a project.
fn cover(json: &str) {
    let start = Sketch::start(Design::Json(json.into()), PATIENCE);
    let Ok(Start::Sketch(mut sketch)) = start else {
        return;
    };
    while let Step::Fetch(wanted) = sketch.advance() {
        for (resource, _) in wanted {
            match resource.kind {
                ResourceKind::Font => sketch.font(resource, Some(fixture::FONT_BYTES)),
                ResourceKind::Image => sketch.image(resource, Some(picture())),
            }
        }
    }
    sketch.finish();
}

/// Everything the app does with the project of `seed`. The number of frames it drew.
fn use_project(context: &egui::Context, id: &str, seed: u64) -> usize {
    let mut rng = Rng::new(seed);
    let mut window = Window::new(context, id);
    let mut shown = 0;
    // The second time while it is open.
    for revision in 1..=2 {
        // What cannot be read at all is told by the tab, and shows nothing else of the app.
        let read = (0..8).find_map(|_| {
            let mut project = project::sound(id);
            project["revision"] = Value::from(revision);
            damage::apply(&mut project, &mut rng);
            let json = project.to_string();
            let document = Document::parse(&json);
            let ids = damage::ids(&project);
            document.ok().map(|document| (document, ids, json))
        });
        let Some((document, ids, json)) = read else {
            window.tab.refuse("unreadable".into());
            window.pass();
            continue;
        };
        for _ in 0..40 {
            let id = rng.pick(&ids);
            let _ = (document.path(id), document.locate(id), document.has(id));
            let _ = (document.node(id).map(|n| n.name()), document.overrides(id));
        }
        window.tab.receive(Arc::new(document));
        window.load();
        let pages = window.tab.document().map(|d| d.pages.clone());
        for page in pages.unwrap_or_default().iter().take(2) {
            window.tab.show_page(&page.id);
            window.load();
            window.pass();
            shown += window.tab.model.placed().count();
            window.paint(*rng.pick(&[0.1, 0.5, 1.0, 3.0]));
        }
        for _ in 0..2 {
            let id = rng.pick(&ids).clone();
            window.tab.reveal(&id);
            window.tab.select(Some(id));
            window.tab.reveal_layer();
            window.load();
            window.pass();
            let mut at = || f64::from(rng.below(900) as u32);
            window.tab.select_at(at(), at());
        }
        window.tab.set_live(Live::On);
        // It computes the same frames again, and takes as long as the rest in a debug build.
        if revision == 1 && seed.is_multiple_of(3) {
            cover(&json);
        }
        assert!(!window.tab.is_broken(), "a panic in the tab");
    }
    shown
}

/// Whether the project of `seed` made anything panic, or took too long.
fn hunt(context: &egui::Context, id: &str, seed: u64) -> Result<usize, String> {
    let started = Instant::now();
    let shown = guarded("a hunt", || use_project(context, id, seed)).map_err(|panic| {
        let text = panic.downcast_ref::<String>().cloned();
        let text = text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).into()));
        text.unwrap_or_default()
    })?;
    match started.elapsed() {
        took if took > PATIENCE => Err(format!("it took {took:?}")),
        _ => Ok(shown),
    }
}

/// What went wrong, how many projects had something to draw, and the slowest one.
fn hunt_all(seeds: impl Iterator<Item = u64>) -> (Vec<String>, u64, (Duration, u64)) {
    let (mut failed, mut drawn) = (Vec::new(), 0);
    let mut slowest = (Duration::ZERO, 0);
    let mut context = context();
    for seed in seeds {
        let started = Instant::now();
        let found = hunt(&context, "hunted", seed);
        slowest = slowest.max((started.elapsed(), seed));
        match found {
            Ok(shown) => drawn += u64::from(shown > 0),
            Err(why) => {
                failed.push(format!("seed {seed}: {why}"));
                // It may be in the middle of a pass.
                context = self::context();
            }
        }
    }
    (failed, drawn, slowest)
}

#[test]
fn damaged_projects_never_panic() {
    let seeds = seeds();
    let count = seeds.end - seeds.start;
    let found: Vec<_> = std::thread::scope(|scope| {
        let hunts = (0..THREADS).map(|first| {
            let seeds = seeds.clone().skip(first).step_by(THREADS);
            scope.spawn(move || hunt_all(seeds))
        });
        let hunts: Vec<_> = hunts.collect();
        hunts.into_iter().map(|hunt| hunt.join().unwrap()).collect()
    });
    let drawn: u64 = found.iter().map(|(_, drawn, _)| drawn).sum();
    let slowest = found.iter().map(|(_, _, slowest)| slowest).max();
    let (took, seed) = slowest.expect("a hunt");
    println!("{count} projects, {drawn} of them with something to draw");
    println!("the slowest, seed {seed}, took {took:?}");
    let failed: Vec<_> = found.into_iter().flat_map(|(failed, ..)| failed).collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    // Damage that leaves nothing would hide the rest of the app from the hunt.
    assert!(drawn * 10 > count * 8, "{drawn} of {count}");
}

/// The control: a panic is seen wherever the hunt looks.
#[test]
fn a_panic_on_purpose_is_found() {
    for fault in [Fault::Tab, Fault::Drawing, Fault::Panels] {
        let id = format!("control {fault:?}");
        let context = context();
        let found = hunt(&context, &id, 0);
        assert!(found.is_ok(), "{fault:?}: this one is no control");
        plan(fault, &id, true);
        let found = hunt(&context, &id, 0);
        assert!(found.is_err(), "{fault:?} was missed");
        plan(fault, &id, false);
    }
}
