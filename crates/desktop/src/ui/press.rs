//! Presses that would do more than was meant: a key that is held, and the second press of a
//! double click after the first one put something else under the pointer.
use egui::{Event, Key, PointerButton, Response, Ui};

/// How long after a click another one is taken for the second one of a double click.
pub const DOUBLE_CLICK: f64 = 0.5;

/// A click that came from the keyboard, or from a screen reader.
pub fn is_by_key(response: &Response) -> bool {
    response.clicked() && !response.clicked_by(PointerButton::Primary)
}

/// Whether a button was used. A key that is held repeats itself, and so would go on from what it
/// opened to the button that has the focus there.
pub fn clicked(ui: &Ui, button: &Response) -> bool {
    let repeats = || {
        let held = |event: &Event| {
            matches!(
                event,
                Event::Key {
                    key: Key::Enter | Key::Space,
                    repeat: true,
                    ..
                }
            )
        };
        ui.input(|input| input.events.iter().any(held))
    };
    button.clicked() && !(is_by_key(button) && repeats())
}

/// When a press last put something else where a button was, in egui's time.
#[derive(Debug, Clone, Copy, Default)]
pub struct Change(Option<f64>);

impl Change {
    pub fn now(ui: &Ui) -> Self {
        Self(Some(ui.input(|input| input.time)))
    }

    /// Another click now is the second one of a double click.
    pub fn is_fresh(self, ui: &Ui) -> bool {
        let now = ui.input(|input| input.time);
        self.0.is_some_and(|last| now - last < DOUBLE_CLICK)
    }

    /// [`clicked`], and not by the second press of the double click that made the change.
    pub fn clicked(self, ui: &Ui, button: &Response) -> bool {
        clicked(ui, button) && (is_by_key(button) || !self.is_fresh(ui))
    }
}
