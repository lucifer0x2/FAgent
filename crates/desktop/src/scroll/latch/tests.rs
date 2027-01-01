use super::super::{mark, Trackpad};
use super::*;
use egui::{pos2, vec2, Area, Context, Id, Modifiers, Order, RawInput, Rect, ScrollArea, Ui};
use MouseWheelSource::{Momentum, Trackpad as Fingers, Wheel};
use TouchPhase::{End, Move, Start};

const LEFT: Pos2 = pos2(100.0, 200.0);
const RIGHT: Pos2 = pos2(300.0, 200.0);

/// Two lists of 5000 pt side by side in a window of 400, a popup with a third one over the left
/// list, and what the app does around them.
struct Lists {
    context: Context,
    latch: Latch,
    trackpad: Trackpad,
    time: f64,
    popup: bool,
    /// How far each list is scrolled: left, right, popup.
    painted: [f32; 3],
    /// What a board on the left and one on the right would be zoomed by.
    zoom: [f32; 2],
    /// Where egui has the pointer.
    pointer: Option<Pos2>,
}

fn list(ui: &mut Ui, name: &str, painted: &mut f32) {
    ScrollArea::vertical()
        .id_salt(name)
        .auto_shrink(false)
        .show_viewport(ui, |ui, view| {
            ui.set_height(5000.0);
            *painted = view.top();
        });
}

impl Lists {
    fn new() -> Self {
        let context = Context::default();
        crate::ui::install(&context);
        let mut lists = Self {
            context,
            latch: Latch::default(),
            trackpad: Trackpad::default(),
            time: 0.0,
            popup: false,
            painted: [0.0; 3],
            zoom: [1.0; 2],
            pointer: None,
        };
        lists.frame(vec![Event::PointerMoved(LEFT)]);
        lists.frame(Vec::new());
        lists
    }

    fn frame(&mut self, mut events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        self.latch.hold(&self.context, &mut events, self.time);
        self.trackpad.arrange(&mut events, self.time);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let mut output = self.context.run_ui(input, |ui| {
            crate::ui::settled(ui, |ui| {
                for (index, name) in ["left", "right"].into_iter().enumerate() {
                    let min = pos2(200.0 * index as f32, 0.0);
                    let rect = Rect::from_min_size(min, vec2(200.0, 400.0));
                    mark(ui, rect, Id::unique(name));
                    if ui.rect_contains_pointer(rect) {
                        self.zoom[index] *= ui.input(|input| input.zoom_delta());
                    }
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    list(&mut ui, name, &mut self.painted[index]);
                }
                if self.popup {
                    Area::new(Id::unique("popup"))
                        .order(Order::Foreground)
                        .fixed_pos(pos2(20.0, 100.0))
                        .show(ui, |ui| {
                            ui.set_max_size(vec2(160.0, 200.0));
                            list(ui, "popup", &mut self.painted[2]);
                        });
                }
            });
            self.pointer = ui.input(|input| input.pointer.latest_pos());
        });
        // Nothing is painted here.
        output.textures_delta.clear();
    }

    fn rest(&mut self) {
        for _ in 0..60 {
            self.frame(Vec::new());
        }
    }
}

/// A step down as macOS sends it: winit tells of the event's position first.
fn step(at: Pos2, phase: TouchPhase, source: MouseWheelSource, y: f32) -> [Event; 2] {
    step_with(at, phase, source, y, Modifiers::NONE)
}

fn step_with(
    at: Pos2,
    phase: TouchPhase,
    source: MouseWheelSource,
    y: f32,
    modifiers: Modifiers,
) -> [Event; 2] {
    let unit = match source {
        Wheel => MouseWheelUnit::Line,
        _ => MouseWheelUnit::Point,
    };
    let wheel = Event::MouseWheel {
        unit,
        delta: vec2(0.0, -y),
        phase,
        source,
        modifiers,
    };
    [Event::PointerMoved(at), wheel]
}

/// Two fingers that move the left list by 60 pt and let go.
fn flick(lists: &mut Lists) {
    lists.frame(step(LEFT, Start, Fingers, 20.0).to_vec());
    lists.frame(step(LEFT, Move, Fingers, 40.0).to_vec());
    lists.frame(step(LEFT, End, Fingers, 0.0).to_vec());
    assert_eq!(lists.painted, [60.0, 0.0, 0.0]);
}

const SPEEDS: [f32; 5] = [38.0, 30.0, 20.0, 9.0, 2.0];

#[test]
fn what_egui_still_owes_of_a_wheel_step_stays_behind() {
    let mut lists = Lists::new();
    lists.frame(step(LEFT, Move, Wheel, 3.0).to_vec());
    let left = lists.painted[0];
    assert!(left > 0.0);
    lists.frame(vec![Event::PointerMoved(RIGHT)]);
    lists.rest();
    assert_eq!(lists.painted, [left, 0.0, 0.0]);
}

#[test]
fn momentum_stays_behind_when_its_steps_follow_the_pointer() {
    let mut lists = Lists::new();
    flick(&mut lists);
    lists.frame(step(LEFT, Start, Momentum, 40.0).to_vec());
    for speed in SPEEDS {
        lists.frame(step(RIGHT, Move, Momentum, speed).to_vec());
    }
    lists.rest();
    assert_eq!(lists.painted, [100.0, 0.0, 0.0]);
}

/// The steps keep the position the gesture began at, and the mouse tells of its own. Whichever
/// came last in a frame had the pointer, and with it the frame's steps.
#[test]
fn momentum_stays_behind_when_its_steps_keep_their_position() {
    let mut lists = Lists::new();
    flick(&mut lists);
    lists.frame(step(LEFT, Start, Momentum, 40.0).to_vec());
    for (index, speed) in SPEEDS.into_iter().enumerate() {
        let mouse = Event::PointerMoved(RIGHT + vec2(index as f32, 0.0));
        let mut events = step(LEFT, Move, Momentum, speed).to_vec();
        events.insert(if index % 2 == 0 { 2 } else { 0 }, mouse);
        lists.frame(events);
        assert_eq!(lists.pointer, Some(RIGHT + vec2(index as f32, 0.0)));
    }
    // The mouse rests, the momentum does not.
    lists.frame(step(LEFT, Move, Momentum, 1.0).to_vec());
    assert_eq!(lists.pointer, Some(RIGHT + vec2(4.0, 0.0)));
    lists.rest();
    assert_eq!(lists.painted, [100.0, 0.0, 0.0]);
}

#[test]
fn a_step_in_the_frame_of_the_move_stays_behind() {
    for (phase, source) in [(Start, Fingers), (Move, Wheel)] {
        let mut lists = Lists::new();
        let mut events = step(LEFT, phase, source, 20.0).to_vec();
        events.push(Event::PointerMoved(RIGHT));
        lists.frame(events);
        lists.rest();
        assert_eq!(lists.painted[1], 0.0, "{source:?}");
    }
}

#[test]
fn a_zoom_stays_behind() {
    const CMD: Modifiers = Modifiers::COMMAND;
    let mut lists = Lists::new();
    lists.frame(step_with(LEFT, Start, Fingers, 20.0, CMD).to_vec());
    let zoom = lists.zoom[0];
    assert!(zoom < 1.0);
    lists.frame(step_with(LEFT, End, Fingers, 0.0, CMD).to_vec());
    lists.frame(step(RIGHT, Start, Momentum, 18.0).to_vec());
    lists.frame(step(RIGHT, Move, Momentum, 9.0).to_vec());
    assert_eq!(lists.zoom, [zoom, 1.0], "momentum");
    let mut events = step_with(LEFT, Start, Fingers, 20.0, CMD).to_vec();
    events.push(Event::PointerMoved(RIGHT));
    lists.frame(events);
    assert_eq!(lists.zoom, [zoom, 1.0], "in the frame of the move");
    lists.frame(step_with(LEFT, Move, Wheel, 3.0, CMD).to_vec());
    let zoom = lists.zoom[0];
    lists.frame(vec![Event::PointerMoved(RIGHT)]);
    lists.rest();
    assert_eq!(lists.zoom, [zoom, 1.0], "a wheel");
}

#[test]
fn a_popup_that_closes_leaves_nothing_to_the_list_under_it() {
    for source in [Momentum, Wheel] {
        let mut lists = Lists::new();
        lists.popup = true;
        lists.rest();
        lists.frame(step(LEFT, Start, Fingers, 20.0).to_vec());
        lists.frame(step(LEFT, End, Fingers, 0.0).to_vec());
        lists.frame(step(LEFT, Move, source, 5.0).to_vec());
        assert!(lists.painted[2] > 20.0);
        lists.popup = false;
        for _ in 0..5 {
            lists.frame(match source {
                Momentum => step(LEFT, Move, Momentum, 5.0).to_vec(),
                _ => Vec::new(),
            });
        }
        assert_eq!(lists.painted[..2], [0.0, 0.0], "{source:?}");
    }
}

#[test]
fn a_new_gesture_on_the_other_list_moves_it_at_once_and_whole() {
    let mut lists = Lists::new();
    flick(&mut lists);
    lists.frame(step(LEFT, Start, Momentum, 40.0).to_vec());
    lists.frame(step(LEFT, Move, Momentum, 30.0).to_vec());
    // In the frame that brings the pointer, after a last step of the momentum.
    let mut events = step(LEFT, Move, Momentum, 25.0).to_vec();
    events.extend(step(LEFT, End, Momentum, 0.0));
    events.push(Event::PointerMoved(RIGHT));
    events.extend(step(RIGHT, Start, Fingers, 9.0));
    events.extend(step(RIGHT, Move, Fingers, 11.0));
    lists.frame(events);
    assert_eq!(lists.painted, [130.0, 20.0, 0.0]);
    lists.frame(step(RIGHT, Move, Fingers, 40.0).to_vec());
    lists.frame(step(RIGHT, End, Fingers, 0.0).to_vec());
    lists.frame(step(RIGHT, Start, Momentum, 30.0).to_vec());
    assert_eq!(lists.painted, [130.0, 90.0, 0.0]);
}

#[test]
fn a_new_wheel_step_on_the_other_list_moves_it_whole() {
    let mut alone = Lists::new();
    alone.frame(step(RIGHT, Move, Wheel, 3.0).to_vec());
    let first = alone.painted[1];
    alone.rest();
    let whole = alone.painted[1];
    assert!(first > 0.0 && whole > first);
    let mut lists = Lists::new();
    lists.frame(step(LEFT, Move, Wheel, 3.0).to_vec());
    lists.frame(step(RIGHT, Move, Wheel, 3.0).to_vec());
    assert_eq!(lists.painted, [first, first, 0.0]);
    lists.rest();
    assert_eq!(lists.painted, [first, whole, 0.0]);
}

#[test]
fn a_program_that_tells_no_phases_moves_the_other_list_with_its_next_push() {
    let mut lists = Lists::new();
    for speed in [4.0, 26.0, 30.0] {
        lists.frame(step(LEFT, Move, Fingers, speed).to_vec());
    }
    // What it still owes, with a step that is two in one.
    for speed in [25.0, 9.0, 7.0, 12.0, 3.0, 1.0] {
        lists.frame(step(RIGHT, Move, Fingers, speed).to_vec());
    }
    assert_eq!(lists.painted, [60.0, 0.0, 0.0]);
    for speed in [18.0, 25.0, 10.0] {
        lists.frame(step(RIGHT, Move, Fingers, speed).to_vec());
    }
    assert_eq!(lists.painted, [60.0, 53.0, 0.0]);
    // And after a pause with any step.
    lists.time += 0.2;
    lists.frame(step(LEFT, Move, Fingers, 1.0).to_vec());
    assert_eq!(lists.painted, [61.0, 53.0, 0.0]);
}

#[test]
fn momentum_goes_on_when_the_pointer_comes_back() {
    let mut lists = Lists::new();
    flick(&mut lists);
    lists.frame(step(LEFT, Start, Momentum, 40.0).to_vec());
    let mut events = vec![Event::PointerGone];
    events.extend(step(LEFT, Move, Momentum, 30.0));
    lists.frame(events);
    for _ in 0..20 {
        lists.frame(step(LEFT, Move, Momentum, 20.0).to_vec());
        assert_eq!(
            lists.pointer, None,
            "the steps do not bring the pointer back"
        );
    }
    lists.frame(vec![Event::PointerMoved(RIGHT)]);
    lists.frame(step(LEFT, Move, Momentum, 12.0).to_vec());
    assert_eq!(lists.painted, [100.0, 0.0, 0.0]);
    lists.frame(vec![Event::PointerMoved(LEFT)]);
    lists.frame(step(LEFT, Move, Momentum, 10.0).to_vec());
    assert_eq!(
        lists.painted,
        [110.0, 0.0, 0.0],
        "whole, although egui forgot the gesture"
    );
}

#[test]
fn a_gesture_in_a_window_that_lost_the_pointer_finds_it() {
    let mut lists = Lists::new();
    flick(&mut lists);
    lists.frame(vec![Event::PointerGone]);
    lists.rest();
    // The window was hidden and is back under a mouse that has not moved.
    lists.frame(step(LEFT, Start, Fingers, 7.0).to_vec());
    assert_eq!(lists.painted, [67.0, 0.0, 0.0]);
}

#[test]
fn a_pinch_goes_to_what_is_under_the_pointer_whatever_the_momentum_does() {
    let mut lists = Lists::new();
    flick(&mut lists);
    let mut events = step(LEFT, Start, Momentum, 40.0).to_vec();
    events.extend([Event::PointerMoved(RIGHT), Event::Zoom(1.5)]);
    lists.frame(events);
    assert_eq!(lists.zoom, [1.0, 1.5]);
    assert_eq!(lists.painted, [60.0, 0.0, 0.0]);
}

#[test]
fn a_gesture_that_began_before_the_pointer_was_known_goes_to_the_first_list_it_meets() {
    let mut lists = Lists::new();
    lists.frame(vec![Event::PointerGone]);
    // The window was not in front yet: its first steps come without their position.
    let [_, start] = step(LEFT, Start, Fingers, 5.0);
    let [_, early] = step(LEFT, Move, Fingers, 5.0);
    lists.frame(vec![start]);
    lists.frame(vec![early]);
    assert_eq!(lists.painted, [0.0; 3]);
    for _ in 0..3 {
        lists.frame(step(LEFT, Move, Fingers, 20.0).to_vec());
    }
    lists.frame(step(LEFT, End, Fingers, 0.0).to_vec());
    lists.frame(step(LEFT, Start, Momentum, 10.0).to_vec());
    assert_eq!(lists.painted, [70.0, 0.0, 0.0]);
    // From then on it belongs there.
    lists.frame(step(RIGHT, Move, Momentum, 9.0).to_vec());
    assert_eq!(lists.painted, [70.0, 0.0, 0.0]);
}
