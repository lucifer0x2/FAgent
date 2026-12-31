use super::super::{build, SettingsForm, UiState, WindowAction};
use super::*;
use crate::{
    core::front_after,
    login,
    service::Status,
    settings::{Engine, Settings},
    tab::fixture,
};
use egui::{
    accesskit, Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase,
    Vec2,
};
use serde_json::json;
use std::time::Duration;

const SIZE: Vec2 = vec2(1440.0, 900.0);
/// Free space of the bar, right of the FAgent mark.
const FREE: Pos2 = pos2(195.0, 10.0);
const BOARD: Pos2 = pos2(700.0, 450.0);

/// The shell around several projects, without a GPU. It does with tabs what the app does.
struct Window {
    size: Vec2,
    context: egui::Context,
    tabs: Vec<Tab>,
    active: Option<usize>,
    state: UiState,
    settings: Settings,
    status: Status,
    reloads: Vec<usize>,
    time: f64,
    /// Everything with an accessible name.
    named: Vec<(accesskit::Role, String, Rect)>,
    /// The name of what has the focus.
    focus: Option<String>,
    moves: Vec<WindowAction>,
}

impl Window {
    fn open(count: usize) -> Self {
        let context = egui::Context::default();
        super::super::install(&context);
        context.enable_accesskit();
        let mut window = Self {
            size: SIZE,
            context,
            tabs: (1..=count).map(tab).collect(),
            active: Some(0),
            state: UiState::default(),
            settings: Settings::default(),
            status: Status::default(),
            reloads: Vec::new(),
            time: 0.0,
            named: Vec::new(),
            focus: None,
            moves: Vec::new(),
        };
        window.settle();
        window
    }

    /// One pass; returns when egui wants the next one.
    fn pass(&mut self, events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut output = self.context.run_ui(input, |ui| {
            let shell = Shell {
                tabs: &mut self.tabs,
                active: self.active,
                projects: None,
                status: &self.status,
                running: true,
                problem: None,
                settings: &self.settings,
                agents: &crate::agents::Agents::unavailable(""),
                opened: &Default::default(),
                state: &mut self.state,
                memory: None,
            };
            build(ui, shell, &mut actions);
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        self.focus = focus.and_then(|(_, node)| node.label().map(str::to_owned));
        let named = tree.nodes.iter().filter_map(|(_, node)| {
            let at = node.bounds()?;
            let [x0, y0, x1, y1] = [at.x0, at.y0, at.x1, at.y1].map(|side| side as f32);
            let rect = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
            Some((node.role(), node.label()?.to_owned(), rect))
        });
        self.named = named.collect();
        let acted = !actions.is_empty();
        for action in actions {
            match action {
                Action::Select(index) => self.active = index,
                Action::Close(index) => {
                    self.tabs.remove(index);
                    self.active = front_after(self.active, index, self.tabs.len());
                }
                Action::Window(action) => self.moves.push(action),
                Action::Reload(index) => self.reloads.push(index),
                _ => {}
            }
        }
        if acted {
            return Duration::ZERO;
        }
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    fn settle(&mut self) {
        for _ in 0..300 {
            if self.pass(Vec::new()) > Duration::from_secs(1) {
                return;
            }
        }
        panic!("the window never rests");
    }

    fn at(&self, name: &str) -> Rect {
        let found = self.named.iter().find(|(_, label, _)| label == name);
        found.unwrap_or_else(|| panic!("nothing named {name:?}")).2
    }

    /// The tab of a project and what closes it.
    fn tab(&self, number: usize) -> Rect {
        self.at(&name(number))
    }

    fn cross(&self, number: usize) -> Rect {
        self.at(&format!("Close {}", name(number)))
    }

    /// Where the tabs are seen: from the first one's place to the `+`.
    fn shown(&self) -> Rect {
        let left = self.at("Projects").right() + 12.0;
        let add = self.at("Open another project");
        Rect::from_min_max(pos2(left, 0.0), pos2(add.left() - 20.0, layout::TOP_BAR))
    }

    fn in_view(&self, number: usize) -> bool {
        let (tab, shown) = (self.tab(number), self.shown().expand(0.5));
        shown.contains_rect(tab)
    }

    fn point(&mut self, at: Pos2) {
        self.pass(vec![Event::PointerMoved(at)]);
    }

    fn click(&mut self, at: Pos2) {
        self.point(at);
        self.pass(vec![button(at, true)]);
        self.pass(vec![button(at, false)]);
    }

    /// Presses at the first point and lets go at the last one.
    fn drag(&mut self, path: &[Pos2]) {
        self.point(path[0]);
        self.pass(vec![button(path[0], true)]);
        for at in path {
            self.point(*at);
        }
        self.pass(vec![button(path[path.len() - 1], false)]);
    }

    fn scroll(&mut self, at: Pos2, unit: MouseWheelUnit, delta: Vec2) {
        let source = match unit {
            MouseWheelUnit::Point => MouseWheelSource::Trackpad,
            _ => MouseWheelSource::Unknown,
        };
        let step = |phase, delta| Event::MouseWheel {
            unit,
            delta,
            phase,
            source,
            modifiers: Modifiers::NONE,
        };
        self.point(at);
        if unit == MouseWheelUnit::Point {
            self.pass(vec![step(TouchPhase::Start, Vec2::ZERO)]);
        }
        self.pass(vec![step(TouchPhase::Move, delta)]);
        self.settle();
    }

    /// Scrolls the tabs to the left by some points.
    fn pull(&mut self, points: f32) {
        let at = self.shown().center();
        self.scroll(at, MouseWheelUnit::Point, vec2(0.0, -points));
    }
}

fn name(number: usize) -> String {
    match number {
        1 => "Notes".into(),
        _ => format!("Synthetic storefront project {number}"),
    }
}

/// A project with a board that a scroll can move.
fn tab(number: usize) -> Tab {
    let frame = json!({"width":400,"height":600,"fill":"#ffffff"});
    let nodes = json!([
        fixture::node("home", None, "page", json!({})),
        fixture::node("frame", Some("home"), "frame", frame),
    ]);
    let mut tab = fixture::named(&format!("project-{number}"), &name(number), nodes);
    fixture::load(&mut tab);
    tab
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Every control of the bar that the pointer can reach.
fn controls(window: &Window) -> Vec<(String, Rect)> {
    let roles = [accesskit::Role::Button, accesskit::Role::Tab];
    let bar = window.named.iter().filter(|(role, _, rect)| {
        roles.contains(role) && rect.bottom() <= layout::TOP_BAR && rect.right() < SIZE.x
    });
    bar.map(|(_, name, rect)| (name.clone(), *rect)).collect()
}

#[test]
fn no_control_moves_or_zooms_the_window() {
    for settings in [false, true] {
        let open = || {
            let mut window = Window::open(3);
            // Its state is a button that reads the project again.
            window.tabs[0].live = Live::Off;
            window.state.settings = settings.then(|| {
                let off = login::State::Off;
                SettingsForm::new(&Settings::default(), off, Section::Connection)
            });
            window.settle();
            window
        };
        let all = controls(&open());
        assert_eq!(all.len(), 10, "{all:?}");
        for (name, rect) in all {
            let at = rect.right_center() - vec2(12.0, 0.0);
            let mut window = open();
            window.drag(&[at, at + vec2(4.0, 1.0), at + vec2(9.0, 2.0), FREE]);
            assert_eq!(window.moves, [], "dragged from {name:?}");
            window.point(at);
            window.pass(vec![button(at, true)]);
            window.time += 2.0;
            window.settle();
            window.pass(vec![button(FREE, false)]);
            assert_eq!(window.moves, [], "held on {name:?}");
            assert_eq!((window.tabs.len(), window.active), (3, Some(0)));
            window.click(at);
            window.click(at);
            assert_eq!(window.moves, [], "two clicks on {name:?}");
        }
    }
}

#[test]
fn the_tab_key_walks_over_the_tabs_and_leaves_them() {
    let mut window = Window::open(3);
    let mut order = Vec::new();
    for _ in 0..40 {
        window.pass(vec![Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        window.settle();
        let focused = window.context.memory(|memory| memory.focused());
        assert!(
            focused.is_none() || window.focus.is_some(),
            "stop {} has no name",
            order.len() + 1
        );
        order.extend(focused.filter(|id| order.last() != Some(id)));
    }
    let mut once = order.clone();
    once.dedup();
    let before = once.len();
    let once: std::collections::HashSet<_> = once.into_iter().collect();
    assert!(
        once.len() >= 15,
        "it stays among {} of {before}",
        once.len()
    );
}

#[test]
fn a_press_that_just_misses_a_close_button_does_not_move_the_window() {
    let mut window = Window::open(3);
    let at = window.cross(2).right_center() + vec2(3.0, 0.0);
    assert!(at.x < window.tab(3).left());
    window.drag(&[at, at + vec2(5.0, 0.0), at + vec2(15.0, 0.0)]);
    assert_eq!((window.moves.len(), window.tabs.len()), (0, 3));
}

#[test]
#[cfg(target_os = "macos")]
fn free_space_moves_the_window_and_two_clicks_zoom_it() {
    let mut window = Window::open(3);
    let right_of_tabs = window.at("Open another project").right_center() + vec2(60.0, 0.0);
    for from in [FREE, right_of_tabs] {
        window.drag(&[from, from + vec2(4.0, 0.0), from + vec2(10.0, 0.0)]);
        assert_eq!(std::mem::take(&mut window.moves), [WindowAction::Drag]);
        window.time += 1.0;
        window.click(from);
        assert_eq!(window.moves, []);
        window.click(from);
        assert_eq!(std::mem::take(&mut window.moves), [WindowAction::Zoom]);
        window.time += 1.0;
    }
}

#[test]
fn a_press_that_moved_or_took_long_still_closes_the_tab_it_ends_on() {
    // egui's own click allows 6 points and 0.8 seconds.
    let mut window = Window::open(4);
    let at = window.cross(2).center() - vec2(8.0, 6.0);
    window.drag(&[at, at + vec2(8.0, 4.0), at + vec2(16.0, 12.0)]);
    assert_eq!(window.tabs.len(), 3);
    assert_eq!(window.tabs[1].project, "project-3");

    // The move past the limit and the release can come in one pass.
    window.point(at);
    window.pass(vec![button(at, true)]);
    let end = at + vec2(16.0, 12.0);
    window.pass(vec![Event::PointerMoved(end), button(end, false)]);
    assert_eq!(window.tabs.len(), 2);

    window.point(at);
    window.pass(vec![button(at, true)]);
    window.time += 3.0;
    window.settle();
    window.pass(vec![button(at, false)]);
    assert_eq!(window.tabs.len(), 1);
    window.settle();
    assert_eq!(window.active, Some(0));
}

#[test]
fn a_press_that_leaves_the_close_button_closes_nothing() {
    let mut window = Window::open(3);
    let at = window.cross(2).center();
    window.drag(&[at, at - vec2(40.0, 0.0)]);
    window.drag(&[at, at + vec2(0.0, 60.0)]);
    window.drag(&[at, window.cross(3).center()]);
    assert_eq!((window.tabs.len(), window.active), (3, Some(0)));
    // From the tab onto its own close button, too.
    window.drag(&[at - vec2(60.0, 0.0), at]);
    assert_eq!((window.tabs.len(), window.active), (3, Some(1)));
}

#[test]
fn the_close_button_is_the_whole_right_end_of_a_tab() {
    let window = Window::open(3);
    let (tab, cross) = (window.tab(2), window.cross(2));
    assert!(cross.width() >= 24.0 && cross.height() == tab.height());
    assert_eq!(cross.max, tab.max);
    for at in [cross.min, cross.max, cross.right_top(), cross.left_bottom()] {
        let mut window = Window::open(3);
        window.click(at + (cross.center() - at) * 0.05);
        assert_eq!(window.tabs.len(), 2, "{at:?}");
    }
}

#[test]
fn tabs_keep_their_width_and_the_rest_of_the_bar_its_place() {
    let few = Window::open(2);
    let many = Window::open(20);
    for number in 2..=20 {
        assert_eq!(many.tab(number).width(), few.tab(2).width());
    }
    for name in ["Projects", "Settings"] {
        assert_eq!(many.at(name), few.at(name));
    }
    assert!(many.at("Open another project").right() < many.at("Settings").left() - 100.0);
    assert!(!many.in_view(5));
}

#[test]
fn the_smallest_window_shows_a_whole_tab_and_that_there_are_more() {
    let mut window = Window::open(9);
    window.size = vec2(980.0, 600.0);
    window.active = Some(4);
    for (live, width) in [(Live::On, 140.0), (Live::Reconnecting, 100.0)] {
        window.tabs[4].live = live;
        window.settle();
        let (tab, shown) = (window.tab(5), window.shown());
        assert!(window.in_view(5) && tab.width() >= width, "{tab:?}");
        assert!(tab.left() > shown.left() && tab.right() < shown.right());
    }
}

#[test]
fn every_kind_of_scroll_moves_the_tabs_sideways_and_stops_at_the_ends() {
    use MouseWheelUnit::{Line, Point};
    for (unit, delta) in [
        (Point, vec2(0.0, -120.0)),
        (Point, vec2(-120.0, 0.0)),
        (Line, vec2(0.0, -3.0)),
        (Line, vec2(-3.0, 0.0)),
    ] {
        // Over the whole height of the bar.
        for y in [1.0, 29.0, 56.0] {
            let mut window = Window::open(9);
            let start = window.tab(1).left();
            let at = pos2(600.0, y);
            window.scroll(at, unit, delta);
            let moved = start - window.tab(1).left();
            assert!(moved > 100.0, "{unit:?} {delta:?} at {y}: {moved}");
            if unit == Point {
                assert_eq!(moved, 120.0);
            }
            window.scroll(at, unit, delta * 100.0);
            assert_eq!(window.tab(9).right(), window.shown().right());
            window.scroll(at, unit, delta * -100.0);
            assert_eq!(window.tab(1).left(), start);
        }
    }
}

#[test]
fn a_scroll_over_the_bar_never_reaches_the_board() {
    let mut window = Window::open(9);
    let camera = window.tabs[0].camera;
    for x in [30.0, 195.0, 270.0, 600.0, 1060.0, 1200.0, 1394.0] {
        for delta in [vec2(0.0, -400.0), vec2(0.0, 400.0), vec2(300.0, 0.0)] {
            window.scroll(pos2(x, 29.0), MouseWheelUnit::Point, delta);
            assert_eq!(window.tabs[0].camera, camera, "{delta:?} at {x}");
        }
    }
    window.scroll(BOARD, MouseWheelUnit::Point, vec2(0.0, -40.0));
    assert_ne!(window.tabs[0].camera, camera, "over the board it does");
}

#[test]
fn the_tab_in_front_comes_into_view_and_then_stays_where_the_user_scrolls_it() {
    let mut window = Window::open(9);
    let start = window.tab(1).left();
    window.active = Some(8);
    window.settle();
    assert!(window.in_view(9));
    // Not only its edge: the next one shows that there is more.
    window.active = Some(4);
    window.settle();
    assert!(window.in_view(5));
    assert!(window.tab(5).left() > start + 20.0);

    window.pull(-4000.0);
    assert_eq!(window.tab(1).left(), start);
    window.point(BOARD);
    window.settle();
    window.tabs[4].live = Live::Reconnecting;
    window.settle();
    assert_eq!(window.tab(1).left(), start, "a longer state moves nothing");

    // Opening a project adds it at the end.
    window.tabs.push(tab(10));
    window.active = Some(9);
    window.settle();
    assert!(window.in_view(10));
    // Back from the project library, the same tab may be far away.
    window.pull(-4000.0);
    for active in [None, Some(9)] {
        window.active = active;
        window.settle();
    }
    assert!(window.in_view(10));
}

#[test]
fn several_tabs_close_one_after_another_under_a_still_pointer() {
    for (scrolled, first) in [(0.0, 2), (250.0, 3), (1000.0, 7), (4000.0, 7), (4000.0, 9)] {
        for front in [0, first - 1] {
            let mut window = Window::open(9);
            window.active = Some(front);
            window.settle();
            window.pull(-4000.0);
            window.pull(scrolled);
            let at = window.cross(first).center();
            assert!(window.shown().contains(at), "{scrolled} {first}");
            for left in (4..9).rev() {
                window.click(at);
                window.settle();
                let place = (scrolled, first, front);
                assert_eq!(window.tabs.len(), left, "{place:?}");
            }
            assert_eq!(window.moves, []);
            // Then no empty space stays at the end.
            window.point(BOARD);
            window.settle();
            let last: usize = window.tabs[3].project["project-".len()..].parse().unwrap();
            assert!(window.tab(last).right() >= window.shown().right());
        }
    }
}

#[test]
fn a_tab_that_takes_a_cut_place_comes_into_view_when_the_pointer_leaves() {
    let mut window = Window::open(9);
    window.active = Some(2);
    window.settle();
    window.pull(-4000.0);
    // The third tab is cut at the left; its close button is not.
    window.pull(500.0);
    assert!(!window.in_view(3));
    let at = window.cross(3).center();
    window.click(at);
    window.settle();
    assert_eq!(window.active, Some(2), "the next project is in front");
    assert_eq!(window.cross(4).center(), at);
    window.point(BOARD);
    window.settle();
    assert!(window.in_view(4));
}

#[test]
fn a_click_where_a_tab_was_closed_does_not_zoom_the_window() {
    let mut window = Window::open(2);
    let at = window.cross(2).center();
    window.click(at);
    window.click(at);
    window.click(at);
    assert_eq!((window.tabs.len(), window.moves.len()), (1, 0));
}

#[test]
fn a_cut_name_is_whole_in_a_tooltip() {
    let mut window = Window::open(3);
    let tooltips = |window: &mut Window, at: Pos2| {
        window.point(at);
        for _ in 0..5 {
            window.time += 0.5;
            window.pass(Vec::new());
        }
        let layers = window.context.memory(|memory| {
            let visible = memory.areas().visible_layer_ids().into_iter();
            visible.filter(|layer| layer.order == egui::Order::Tooltip)
        });
        layers.count()
    };
    let (short, long) = (window.tab(1).center(), window.tab(2).center());
    assert_eq!(tooltips(&mut window, short), 0);
    assert_eq!(tooltips(&mut window, long), 1);
}

#[test]
fn the_front_after_a_close_is_the_same_project_or_the_next_one() {
    for (front, closed, left, after) in [
        (Some(3), 1, 4, Some(2)),
        (Some(1), 3, 4, Some(1)),
        (Some(1), 1, 4, Some(1)),
        (Some(4), 4, 4, Some(3)),
        (Some(0), 0, 0, None),
        (None, 0, 3, None),
    ] {
        assert_eq!(front_after(front, closed, left), after);
    }
}

#[test]
fn a_tab_reloads_by_hand_where_other_servers_may_write() {
    let mut window = Window::open(2);
    window.status.database = Some("SQLite".into());
    window.settle();
    let has = |window: &Window| window.named.iter().any(|(_, name, _)| name == "Reload");
    assert!(!has(&window), "everything arrives by itself");
    window.settings.engine = Engine::Postgresql;
    window.settle();
    assert!(has(&window));
    window.click(window.at("Reload").center());
    assert_eq!(window.reloads, [0]);
}
