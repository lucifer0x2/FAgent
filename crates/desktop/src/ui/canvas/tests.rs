use super::super::{build, Pick, Tool, UiState};
use super::*;
use crate::{
    service::Status,
    settings::Settings,
    tab::fixture::{self, node},
};
use egui::{Event, Key, Modifiers, PointerButton};
use serde_json::json;
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Asked {
    Copied(String),
    /// The name of the file.
    Export(String),
    Other,
}

/// The shell around one tab, in the design's window, without a GPU.
pub struct Window {
    context: egui::Context,
    pub tabs: Vec<Tab>,
    pub state: UiState,
    actions: Vec<Action>,
    time: f64,
    /// A text field over the shell has the keyboard.
    pub typing: bool,
    pub size: egui::Vec2,
    /// The tab in front.
    pub front: usize,
    /// What a screen reader gets, once it is asked for.
    pub tree: Option<egui::accesskit::TreeUpdate>,
    latch: crate::scroll::Latch,
}

impl Window {
    /// Two frames side by side; `box` is a rectangle in the middle of the first.
    pub fn open() -> Self {
        let frame = json!({"width":400,"height":600,"radius":32,"fill":"#ffffff"});
        let mut tab = fixture::tab(json!([
            node("home", None, "page", json!({})),
            node("left", Some("home"), "frame", frame.clone()),
            node("right", Some("home"), "frame", frame),
            node(
                "box",
                Some("left"),
                "rectangle",
                json!({"x":100,"y":200,"width":200,"height":200,"fill":"#112233"})
            ),
        ]));
        fixture::load(&mut tab);
        let context = egui::Context::default();
        super::super::install(&context);
        let mut window = Self {
            context,
            tabs: vec![tab],
            state: UiState::default(),
            actions: Vec::new(),
            time: 0.0,
            typing: false,
            size: vec2(1440.0, 900.0),
            front: 0,
            tree: None,
            latch: Default::default(),
        };
        window.settle();
        window
    }

    /// One pass; returns when egui wants the next one.
    pub fn pass(&mut self, mut events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        self.latch.hold(&self.context, &mut events, self.time);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut output = self.context.run_ui(input, |ui| {
            let shell = Shell {
                tabs: &mut self.tabs,
                active: Some(self.front),
                projects: None,
                status: &Status::default(),
                running: true,
                problem: None,
                settings: &Settings::default(),
                agents: &crate::agents::Agents::unavailable(""),
                opened: &Default::default(),
                state: &mut self.state,
                memory: None,
            };
            build(ui, shell, &mut self.actions);
            if self.typing {
                let field = Rect::from_min_size(pos2(500.0, 100.0), vec2(80.0, 20.0));
                ui.put(field, egui::TextEdit::singleline(&mut String::new()))
                    .request_focus();
            }
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        self.tree = output.platform_output.accesskit_update.take();
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    /// Passes for as long as egui asks for them; returns how many.
    pub fn settle(&mut self) -> usize {
        for count in 1..200 {
            if self.pass(Vec::new()) > Duration::from_secs(1) {
                return count;
            }
        }
        panic!("the window never rests");
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }

    fn button(&mut self, button: PointerButton, pos: Pos2, pressed: bool) {
        self.button_with(button, pos, pressed, Modifiers::NONE);
    }

    pub fn button_with(
        &mut self,
        button: PointerButton,
        pos: Pos2,
        pressed: bool,
        modifiers: Modifiers,
    ) {
        self.pass(vec![Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        }]);
    }

    pub fn click(&mut self, at: Pos2) {
        self.click_with(PointerButton::Primary, at);
    }

    pub fn click_with(&mut self, button: PointerButton, at: Pos2) {
        self.pass(vec![Event::PointerMoved(at)]);
        self.button(button, at, true);
        self.button(button, at, false);
    }

    fn drag(&mut self, from: Pos2, by: egui::Vec2) {
        self.pass(vec![Event::PointerMoved(from)]);
        self.button(PointerButton::Primary, from, true);
        for step in 1..=4 {
            self.pass(vec![Event::PointerMoved(from + by * (step as f32 / 4.0))]);
        }
        self.button(PointerButton::Primary, from + by, false);
    }

    /// One step of two fingers on a trackpad.
    fn pull(&mut self, y: f32) {
        self.pass(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: Modifiers::NONE,
        }]);
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[0]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[0]
    }

    pub fn context(&self) -> &egui::Context {
        &self.context
    }

    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    /// What was asked for, in words.
    pub fn asked(&self) -> Vec<Asked> {
        let said = |action: &Action| match action {
            Action::Copy(text) => {
                // Of a link the part that names the node.
                let node = text.rsplit('&').next().unwrap_or(text);
                Asked::Copied(node.to_owned())
            }
            Action::Pick(Pick::Export(export)) => Asked::Export(export.file_name.clone()),
            _ => Asked::Other,
        };
        self.actions.iter().map(said).collect()
    }

    /// Where a frame-local point of `left` is in the window.
    pub fn at(&self, x: f64, y: f64) -> Pos2 {
        let frame = &self.tab().board().frames[0];
        let (x, y) = self.tab().camera.canvas(frame.x + x, frame.y + y);
        pos2(x as f32, y as f32 + super::super::layout::TOP_BAR)
    }

    /// The middle of the name above `left`.
    pub fn name(&self) -> Pos2 {
        self.at(0.0, 0.0) + vec2(34.0, -LABEL_GAP.1 - LABEL_HEIGHT / 2.0)
    }
}

#[test]
fn a_click_selects_and_a_double_click_fits_the_frame() {
    let mut window = Window::open();
    let page = window.tab().camera;
    window.click(window.at(200.0, 300.0));
    assert_eq!(window.tab().selection(), Some("box"));
    window.click(window.at(200.0, 300.0));
    window.settle();
    let camera = window.tab().camera;
    assert!(camera.zoom > page.zoom, "one frame is larger than two");
    let (x, _) = camera.canvas(200.0, 0.0);
    assert!((x - 710.0).abs() < 1.0, "between the side cards: {x}");
    window.click(window.name());
    assert_eq!(window.tab().selection(), Some("left"));
    window.key(Key::Escape, Modifiers::NONE);
    assert_eq!(window.tab().selection(), None);
}

#[test]
fn enter_steps_into_a_node_and_shift_enter_out_of_it() {
    let mut window = Window::open();
    let selected = |window: &Window| window.tab().selection().map(str::to_owned);
    window.click(window.at(50.0, 100.0));
    assert_eq!(selected(&window).as_deref(), Some("left"));
    window.key(Key::Enter, Modifiers::NONE);
    assert_eq!(selected(&window).as_deref(), Some("box"));
    window.key(Key::Enter, Modifiers::NONE);
    assert_eq!(selected(&window).as_deref(), Some("box"), "it has no child");
    window.key(Key::Enter, Modifiers::SHIFT);
    assert_eq!(selected(&window).as_deref(), Some("left"));
    window.key(Key::Enter, Modifiers::SHIFT);
    assert_eq!(selected(&window).as_deref(), Some("left"));

    // The board itself may have the focus, while the pointer is on something else.
    let focus = |window: &Window, id| window.context.memory_mut(|memory| memory.request_focus(id));
    let board = window.context.viewport(|viewport| {
        let layer = egui::LayerId::background();
        let mut widgets = viewport.prev_pass.widgets.get_layer(layer);
        let is_board = |widget: &&egui::WidgetRect| {
            widget.sense.senses_drag()
                && widget.rect.width() == 1440.0
                && widget.rect.height() > 700.0
        };
        widgets.find(is_board).unwrap().id
    });
    window.pass(vec![Event::PointerMoved(window.at(50.0, 100.0))]);
    focus(&window, board);
    window.settle();
    assert_eq!(
        window.context.memory(|memory| memory.focused()),
        Some(board)
    );
    window.key(Key::Enter, Modifiers::NONE);
    assert_eq!(selected(&window).as_deref(), Some("box"));

    // A row of the layers card has the arrow keys, and Enter with them.
    window.click(pos2(140.0, 411.0));
    window.settle();
    assert_eq!(selected(&window).as_deref(), Some("left"));
    assert!(window.context.memory(|memory| memory.focused()).is_some());
    window.key(Key::Enter, Modifiers::NONE);
    assert_eq!(selected(&window).as_deref(), Some("left"));
    // A click on the board gives it back.
    window.click(window.at(50.0, 100.0));
    window.key(Key::Enter, Modifiers::NONE);
    assert_eq!(selected(&window).as_deref(), Some("box"));
    // Not in a text field, nor in a menu.
    window.typing = true;
    window.pass(Vec::new());
    window.key(Key::Enter, Modifiers::SHIFT);
    assert_eq!(selected(&window).as_deref(), Some("box"));
}

#[test]
fn the_hand_tool_and_the_space_bar_pan_without_selecting() {
    let mut window = Window::open();
    window.key(Key::H, Modifiers::NONE);
    assert_eq!(window.state.tool, Tool::Hand);
    window.click(window.at(200.0, 300.0));
    window.click(window.name());
    assert_eq!(window.tab().selection(), None);
    let before = window.tab().camera;
    window.drag(window.name(), vec2(60.0, 40.0));
    let after = window.tab().camera;
    assert!((after.x - before.x - 60.0).abs() < 0.01 && (after.y - before.y - 40.0).abs() < 0.01);
    window.key(Key::V, Modifiers::NONE);
    window.pass(vec![Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    window.click(window.at(200.0, 300.0));
    assert_eq!(
        (window.state.tool, window.tab().selection()),
        (Tool::Select, None)
    );
}

#[test]
fn a_name_does_not_stop_a_drag() {
    let mut window = Window::open();
    let before = window.tab().camera;
    window.drag(window.name(), vec2(30.0, 0.0));
    assert!((window.tab().camera.x - before.x - 30.0).abs() < 0.01);
    assert_eq!(window.tab().selection(), None);
}

#[test]
fn a_scroll_moves_the_board_only_when_no_card_is_under_the_pointer() {
    let mut window = Window::open();
    let start = window.tab().camera;
    // Pages, layers and the inspector have less than a card of content here: they leave the
    // scroll unused.
    for at in [pos2(140.0, 180.0), pos2(140.0, 600.0), pos2(1290.0, 400.0)] {
        window.pass(vec![Event::PointerMoved(at)]);
        window.pull(-40.0);
        window.settle();
        assert_eq!(window.tab().camera, start, "{at:?}");
    }
    window.pass(vec![Event::PointerMoved(pos2(720.0, 200.0))]);
    window.pull(-40.0);
    window.settle();
    assert!((window.tab().camera.y - start.y + 40.0).abs() < 0.01);
}

#[test]
fn a_scroll_that_began_beside_the_board_does_not_move_it_later() {
    use egui::{MouseWheelSource::*, MouseWheelUnit::*, TouchPhase::*};
    let step = |unit, phase, source, y| Event::MouseWheel {
        unit,
        delta: vec2(0.0, y),
        phase,
        source,
        modifiers: Modifiers::NONE,
    };
    let board = pos2(720.0, 200.0);
    let mut window = Window::open();
    let start = window.tab().camera;
    // The tab strip, the bar beside it, pages, layers, the inspector, the zoom controls and the
    // status bar.
    for at in [
        pos2(100.0, 30.0),
        pos2(700.0, 30.0),
        pos2(140.0, 180.0),
        pos2(140.0, 600.0),
        pos2(1290.0, 400.0),
        pos2(737.0, 805.0),
        pos2(720.0, 890.0),
    ] {
        window.pass(vec![Event::PointerMoved(at)]);
        window.pass(vec![step(Line, Move, Wheel, -3.0)]);
        window.pass(vec![Event::PointerMoved(board)]);
        window.settle();
        assert_eq!(window.tab().camera, start, "a wheel at {at:?}");
        window.pass(vec![
            Event::PointerMoved(at),
            step(Point, Start, Trackpad, -20.0),
        ]);
        window.pass(vec![step(Point, End, Trackpad, 0.0)]);
        for _ in 0..3 {
            let momentum = step(Point, Move, Momentum, -9.0);
            window.pass(vec![Event::PointerMoved(board), momentum]);
        }
        assert_eq!(window.tab().camera, start, "momentum from {at:?}");
    }
    window.pass(vec![
        Event::PointerMoved(board),
        step(Point, Start, Trackpad, 0.0),
        step(Point, Move, Trackpad, -20.0),
    ]);
    assert!((window.tab().camera.y - start.y + 20.0).abs() < 0.01);
}

#[test]
fn a_pan_and_a_zoom_in_one_frame_both_reach_the_board() {
    let mut window = Window::open();
    let at = pos2(720.0, 200.0);
    window.pass(vec![Event::PointerMoved(at)]);
    let start = window.tab().camera;
    let step = |phase, y: f32, modifiers| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, y),
        phase,
        source: egui::MouseWheelSource::Trackpad,
        modifiers,
    };
    let mut events = vec![
        step(egui::TouchPhase::Start, 0.0, Modifiers::NONE),
        step(egui::TouchPhase::Move, -20.0, Modifiers::NONE),
        step(egui::TouchPhase::Move, -2.0, Modifiers::COMMAND),
    ];
    crate::scroll::Trackpad::default().arrange(&mut events, window.time);
    window.pass(events);
    let mut panned = start;
    panned.y -= 20.0;
    let y = f64::from(at.y - super::super::layout::TOP_BAR);
    panned.zoom_at((-2.0_f64 / 200.0).exp(), at.x.into(), y);
    let camera = window.tab().camera;
    assert!((camera.zoom / panned.zoom - 1.0).abs() < 1e-6);
    let off = (camera.x - panned.x).hypot(camera.y - panned.y);
    assert!(off < 1.0, "{camera:?} {panned:?}");
}

#[test]
fn moves_repaint_until_they_end_and_then_the_window_rests() {
    let mut window = Window::open();
    let page = window.tab().camera;
    // As the layers card does, outside of the board's own pass.
    window.tabs[0].focus("box".into());
    let passes = window.settle();
    assert!((18..40).contains(&passes), "about 300 ms: {passes}");
    assert_ne!(window.tab().camera, page);
    assert_eq!(window.settle(), 1, "nothing asks for more");
    window.key(Key::Num0, Modifiers::NONE);
    window.settle();
    assert_eq!(window.tab().camera, page);
}

#[test]
fn zoom_keys_work_with_and_without_the_command_key_but_not_while_typing() {
    let mut window = Window::open();
    let start = window.tab().camera.zoom;
    window.key(Key::Plus, Modifiers::SHIFT);
    window.key(Key::Equals, Modifiers::COMMAND);
    window.settle();
    let zoom = window.tab().camera.zoom;
    assert!((zoom / start - 1.25 * 1.25).abs() < 1e-9, "{start} {zoom}");
    assert_eq!(
        window.context.zoom_factor(),
        1.0,
        "the shell keeps its size"
    );
    window.key(Key::Num1, Modifiers::NONE);
    window.settle();
    assert!((window.tab().camera.zoom - 1.0).abs() < 1e-9);
    // Nor do they scale the shell while a menu or a text field has the keys.
    window.click(pos2(737.0, 805.0));
    assert!(egui::Popup::is_any_open(&window.context));
    window.key(Key::Equals, Modifiers::COMMAND);
    window.pass(Vec::new());
    assert_eq!(window.context.zoom_factor(), 1.0);
    window.key(Key::Escape, Modifiers::NONE);
    window.typing = true;
    window.pass(Vec::new());
    for key in [Key::Num0, Key::Minus, Key::H] {
        window.key(key, Modifiers::NONE);
    }
    window.key(Key::Minus, Modifiers::COMMAND);
    window.pass(Vec::new());
    assert_eq!(window.context.zoom_factor(), 1.0);
    assert_eq!(window.state.tool, Tool::Select);
    assert!((window.tab().camera.zoom - 1.0).abs() < 1e-9);
}

#[test]
fn the_zoom_menu_sets_the_zoom_and_the_detail_and_keeps_the_selection() {
    let mut window = Window::open();
    window.click(window.at(200.0, 300.0));
    let percentage = pos2(737.0, 805.0);
    let row = |index: f32| pos2(720.0, 58.0 + 723.0 - 8.0 - 6.0 - 32.0 * (index + 0.5));
    window.click(percentage);
    window.pass(Vec::new());
    // From the bottom: Off, Fast, Balanced, Detail, the title, 200%.
    window.click(row(0.0));
    assert!(
        matches!(
            window.actions[..],
            [Action::Detail(crate::lod::Preset::Off)]
        ),
        "one choice was made"
    );
    window.click(percentage);
    window.pass(Vec::new());
    window.click(row(4.0) - vec2(0.0, 40.0));
    window.settle();
    assert!((window.tab().camera.zoom - 2.0).abs() < 1e-9);
    window.click(percentage);
    window.pass(Vec::new());
    window.click(pos2(400.0, 140.0));
    assert!(!egui::Popup::is_any_open(&window.context));
    assert_eq!(
        window.tab().selection(),
        Some("box"),
        "that click closed the menu"
    );
    // A click on the name of a frame is one beside the menu, too.
    window.key(Key::Num0, Modifiers::NONE);
    window.settle();
    window.click(percentage);
    window.pass(Vec::new());
    window.click(window.name());
    assert!(!egui::Popup::is_any_open(&window.context));
    assert_eq!(window.tab().selection(), Some("box"));
    window.click(window.name());
    assert_eq!(window.tab().selection(), Some("left"));
    window.click(pos2(400.0, 140.0));
    assert_ne!(window.tab().selection(), Some("left"));
}

#[test]
fn names_move_closer_and_then_hide_as_rows_come_together() {
    assert_eq!(label_gap(100.0), Some(13.0), "the design's gap");
    assert_eq!(label_gap(33.0), Some(10.0));
    assert_eq!(label_gap(29.0), None);
}

#[test]
fn rounded_points_go_around_the_box_and_touch_every_side() {
    let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(110.0, 80.0));
    let points = rounded(rect, [24.0, 0.0, 40.0, 8.0]);
    assert_eq!(points[0].round(), pos2(10.0, 44.0));
    assert!(points.contains(&rect.right_top()));
    let plain = rounded(rect, [24.5; 4]);
    assert!(plain.iter().all(|at| rect.expand(0.01).contains(*at)));
    let bounds = Rect::from_points(&plain);
    assert!((bounds.min - rect.min).length() < 0.01 && (bounds.max - rect.max).length() < 0.01);
    // Clockwise on screen: the shoelace sum is positive with y down.
    let sum: f32 = (0..plain.len())
        .map(|i| (plain[i], plain[(i + 1) % plain.len()]))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    assert!(sum > 0.0);
}

#[test]
fn smoothed_corners_are_drawn_along_their_curve() {
    let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(210.0, 180.0));
    let shape = |radius: f64, smoothing: f64| Shape {
        rect: [0.0, 0.0, 100.0, 80.0],
        radii: [radius; 4],
        smoothing,
        quad: None,
    };
    // At twice its size: a corner of 48 px that starts at 48 × 1.6 px from the corner.
    let points = outline(rect, &shape(24.0, 0.6), 2.0);
    assert_eq!(points[0].round(), pos2(87.0, 20.0));
    let middle = 48.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
    let diagonal = rect.min + vec2(middle, middle);
    let near = |points: &[Pos2]| points.iter().any(|at| at.distance(diagonal) < 3.0);
    assert!(near(&points));
    for (i, at) in points.iter().enumerate() {
        assert!(rect.expand(0.01).contains(*at), "{at:?}");
        assert!(at.distance(points[(i + 1) % points.len()]) > 0.05, "{at:?}");
    }
    // It is not the round one, which a pill and a shape without smoothing still are.
    let round = outline(rect, &shape(24.0, 0.0), 2.0);
    assert_eq!(round, rounded(rect, [48.0; 4]));
    assert_ne!(points.len(), round.len());
    let pill = outline(rect, &shape(40.0, 1.0), 2.0);
    assert_eq!(pill, rounded(rect, [80.0; 4]));
    // As large as anything can be.
    let side = 4e6;
    let huge = Rect::from_min_size(pos2(0.0, 0.0), vec2(side, side));
    let points = outline(huge, &shape(f64::from(side) / 4.0, 1.0), 1.0);
    assert!(points.len() < 20_000, "{}", points.len());
    let endless = Rect::from_min_size(pos2(0.0, 0.0), vec2(f32::INFINITY, 9.0));
    outline(endless, &shape(4.0, 1.0), 1.0);
}

#[test]
fn a_pill_has_no_two_points_in_one_place() {
    // A side made of two arcs, their radii a little too long for it or just as long.
    for radius in [30.4, 30.0, 400.0] {
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(110.0, 80.0));
        let points = rounded(rect, [radius; 4]);
        for (i, at) in points.iter().enumerate() {
            let next = points[(i + 1) % points.len()];
            assert!(at.distance(next) > 0.05, "{radius}: {at:?} {next:?}");
            assert!(rect.expand(0.01).contains(*at), "{radius}: {at:?}");
        }
    }
}

#[test]
fn a_corner_as_large_as_a_project_can_ask_for_has_a_bounded_number_of_points() {
    // 60,000 px at 64 times their size, and what a server may send that checks nothing.
    for side in [4e6, 1e12, f32::INFINITY] {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(side, side));
        let points = rounded(rect, [side / 2.0; 4]);
        assert!(points.len() < 20_000, "{side}: {}", points.len());
    }
}
