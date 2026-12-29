//! A project that makes the app panic: its tab says so and the others go on, wherever it was.
use super::{tests::App, *};
use crate::{
    guard::{plan, Fault, Panic},
    tab::fixture::{self, node},
};
use egui::{pos2, vec2, Event, PointerButton, Pos2, Rect};
use serde_json::json;
use std::time::Duration;

const SIZE: egui::Vec2 = vec2(1440.0, 900.0);
const FAULTS: [Fault; 3] = [Fault::Tab, Fault::Drawing, Fault::Panels];

/// Two computed tabs, whose projects no other test has, and the window around them.
struct Shell {
    app: App,
    context: egui::Context,
    /// Without a GPU the drawing panics in its place, where the window has it.
    gpu: Option<(Gpu, Painter)>,
}

impl Shell {
    fn new(bad: &str, good: &str) -> Self {
        let mut app = App::new(&[]);
        for id in [bad, good] {
            let frame = json!({"width":400,"height":300,"fill":"#ffffff"});
            app.core.tabs.push(fixture::named(
                id,
                id,
                json!([
                    node("page", None, "page", json!({"name":"Home"})),
                    node("frame", Some("page"), "frame", frame),
                ]),
            ));
        }
        app.core.active = Some(0);
        let gpu = Gpu::new(crate::render::instance(), None).ok().map(|gpu| {
            let painter = Painter::new(&gpu, wgpu::TextureFormat::Rgba8Unorm);
            (gpu, painter)
        });
        let mut shell = Self {
            app,
            context: egui::Context::default(),
            gpu,
        };
        ui::install(&shell.context);
        shell.frames(3);
        shell
    }

    fn tab(&self, index: usize) -> &Tab {
        &self.app.core.tabs[index]
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(Vec::new());
        }
    }

    /// One frame as `App::redraw` has it. Returns false when a project broke in it.
    fn frame(&mut self, events: Vec<Event>) -> bool {
        self.app.core.load();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            events,
            ..egui::RawInput::default()
        };
        let pass = self.app.core.pass(&self.context, input);
        let Some(pass) = pass.expect("a tab takes the blame") else {
            // As `App::renew`.
            self.context.tex_manager().write().take_delta().clear();
            self.context = egui::Context::default();
            ui::install(&self.context);
            return false;
        };
        pass.output.drop_without_applying_deltas();
        let front = self.app.core.front();
        let drawn = match &mut self.gpu {
            Some((gpu, painter)) => {
                let canvas = pass.canvas.expect("a board is in front");
                gpu.draw(|| {
                    let screen = (1440, 900);
                    self.app.core.draw_board(gpu, painter, canvas, 1.0, screen);
                })
            }
            None => crate::guard::guarded("the drawing", || {
                let index = self.app.core.active.unwrap();
                self.app.core.tabs[index].reach(Fault::Drawing);
                Some(())
            }),
        };
        let is_drawn = drawn.is_ok();
        if let Err(panic) = drawn {
            self.app.core.blame(front, panic).expect("a tab is there");
            if let Some((gpu, painter)) = &mut self.gpu {
                *painter = Painter::new(gpu, wgpu::TextureFormat::Rgba8Unorm);
                self.app.core.gpu_replaced();
            }
        }
        for action in pass.actions {
            self.app.core.act(action, None);
        }
        is_drawn
    }

    /// Drags over the board, and returns how far its camera went.
    fn pan(&mut self) -> f64 {
        let index = self.app.core.active.unwrap();
        self.frames(3);
        // The first look at the page is over.
        std::thread::sleep(Duration::from_millis(5));
        let before = self.tab(index).camera.x;
        let at = |step: f32| pos2(700.0 + step, 300.0);
        self.frame(vec![Event::PointerMoved(at(0.0))]);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![button(at(0.0), true)]);
        for step in 1..=5 {
            self.frame(vec![Event::PointerMoved(at(step as f32 * 10.0))]);
        }
        self.frame(vec![button(at(50.0), false)]);
        self.tab(index).camera.x - before
    }

    fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
    }
}

#[test]
fn a_panic_anywhere_breaks_its_tab_only_and_trying_again_mends_it() {
    for fault in FAULTS {
        let (bad, good) = (format!("bad {fault:?}"), format!("good {fault:?}"));
        let mut shell = Shell::new(&bad, &good);
        assert!(shell.frame(Vec::new()) && !shell.tab(0).is_broken());
        shell.app.core.tabs[0].select(Some("frame".into()));

        plan(fault, &bad, true);
        fixture::receive(
            &mut shell.app.core.tabs[0],
            2,
            json!([
                node("page", None, "page", json!({"name":"Home"})),
                node(
                    "frame",
                    Some("page"),
                    "frame",
                    json!({"width":400,"height":300})
                ),
            ]),
        );
        shell.frame(Vec::new());
        let tab = shell.tab(0);
        assert!(tab.is_broken() && tab.error.is_some(), "{fault:?}");
        assert!(tab.document().is_none() && tab.selection().is_none());
        assert_eq!((tab.project.as_str(), tab.name()), (&*bad, &*bad));
        // It stays quiet from then on, and its name is in the session.
        assert!(shell.frame(Vec::new()) && shell.frame(Vec::new()));
        assert_eq!(shell.tab(0).saved().name, bad);

        // The other one works as before.
        shell.app.core.act(Action::Select(Some(1)), None);
        assert!(shell.frame(Vec::new()));
        let moved = shell.pan();
        assert!((moved - 50.0).abs() < 1.0, "{fault:?}: moved by {moved}");
        shell.app.core.tabs[1].select_at(600.0, 300.0);
        assert!(!shell.tab(1).is_broken());

        // Too early: the cause is still there.
        shell.app.core.act(Action::Reload(0), None);
        shell.app.core.act(Action::Select(Some(0)), None);
        shell.frames(2);
        assert!(shell.tab(0).is_broken());
        plan(fault, &bad, false);
        shell.app.core.act(Action::Reload(0), None);
        shell.frames(3);
        let tab = shell.tab(0);
        assert!(!tab.is_broken() && tab.error.is_none(), "{fault:?}");
        assert_eq!(tab.document().map(|document| document.revision), Some(2));
        assert_eq!((tab.remaining(), tab.model.placed().count()), (0, 1));
        shell.click(pos2(700.0, 300.0));
    }
}

#[test]
fn a_new_revision_is_tried_without_being_asked() {
    let mut shell = Shell::new("bad revision", "good revision");
    let tab = &mut shell.app.core.tabs[0];
    tab.fail();
    let page = node("page", None, "page", json!({}));
    fixture::receive(tab, 2, json!([page]));
    assert!(!tab.is_broken() && tab.error.is_none());
    fixture::load(tab);
    assert_eq!(tab.document().unwrap().revision, 2);
}

/// An agent that commits every few seconds would otherwise have the GPU half made anew all day.
#[test]
fn a_project_that_keeps_breaking_is_left_to_the_user() {
    let mut shell = Shell::new("bad again", "good again");
    let page = || json!([node("page", None, "page", json!({"name":"Home"}))]);
    plan(Fault::Tab, "bad again", true);
    let commit = |shell: &mut Shell, revision| {
        fixture::receive(&mut shell.app.core.tabs[0], revision, page());
        let is_tried = !shell.tab(0).is_broken();
        shell.frame(Vec::new());
        assert!(shell.tab(0).is_broken() && shell.tab(0).error.is_some());
        is_tried
    };
    let tried = [2, 3, 4, 5, 6].map(|revision| commit(&mut shell, revision));
    assert_eq!(tried, [true, true, true, false, false]);
    assert!(!shell.tab(0).has_work(), "it waits quietly");

    // The user's try counts from the start again.
    shell.app.core.act(Action::Reload(0), None);
    assert!(shell.tab(0).is_broken());
    let tried = [7, 8, 9].map(|revision| commit(&mut shell, revision));
    assert_eq!(tried, [true, true, false]);
    plan(Fault::Tab, "bad again", false);
    shell.app.core.act(Action::Reload(0), None);
    shell.frames(2);
    let tab = shell.tab(0);
    assert!(!tab.is_broken() && tab.error.is_none());
    let revision = tab.document().map(|document| document.revision);
    assert_eq!(revision, Some(9), "the newest that came meanwhile");
}

/// The button of a message about damaged data: no pass is there to catch it.
#[test]
fn a_panic_on_the_way_to_a_node_stays_in_the_tab() {
    let mut shell = Shell::new("bad way", "good way");
    shell.app.core.act(Action::Select(Some(1)), None);
    let show = |project: &str| Action::Show {
        project: project.into(),
        node: "frame".into(),
    };
    plan(Fault::Tab, "bad way", true);
    shell.app.core.act(show("bad way"), None);
    assert!(shell.tab(0).is_broken() && !shell.tab(1).is_broken());
    assert_eq!(shell.app.core.active, Some(0));
    shell.app.core.act(show("good way"), None);
    shell.frame(Vec::new());
    assert_eq!(shell.tab(1).selection(), Some("frame"));
    plan(Fault::Tab, "bad way", false);
}

#[test]
fn a_panic_without_a_project_in_front_goes_on() {
    let mut app = App::new(&["library"]);
    let panic = || Box::new("a bug") as Panic;
    assert_eq!(app.core.front(), None, "the library is in front");
    assert!(app.core.blame(None, panic()).is_err());
    app.core.active = Some(0);
    let front = app.core.front();
    assert!(front.is_some());
    app.core.show_settings(ui::Section::Connection);
    assert_eq!(app.core.front(), None, "the settings are");
    app.core.ui.settings = None;
    assert!(app.core.blame(front, panic()).is_ok());
    // Its own project is out of the way now: the next one is somebody else's.
    assert_eq!(app.core.front(), None);
    assert!(app.core.tabs[0].is_broken());
}
