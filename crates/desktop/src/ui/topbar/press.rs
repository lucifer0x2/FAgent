//! Presses in the bar, which is the window's title bar on macOS: on its free space they move or
//! zoom the window, on a control they never do.
use crate::ui::{Action, WindowAction};
use egui::{PointerButton, Rect, Response, Sense, Ui};

/// Free space of the bar moves the window; a double click zooms it. Elsewhere the system draws
/// its own title bar. Comes before the bar's controls, which lie on top of it.
pub fn title_bar(ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let id = ui.scope_id().with("title-bar");
    let response = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    if ui.input(|input| input.pointer.primary_clicked()) {
        // egui counts clicks by place and time only: the first of two may have closed the tab
        // that was here.
        let clicked = response.clicked();
        let before =
            ui.data_mut(|data| std::mem::replace(data.get_temp_mut_or(id, false), clicked));
        if before && response.double_clicked() {
            actions.push(Action::Window(WindowAction::Zoom));
        }
    } else if response.drag_started_by(PointerButton::Primary) {
        actions.push(Action::Window(WindowAction::Drag));
    }
}

/// Whether a control of the bar was used: by a click, the keyboard or a screen reader, or by a
/// press that ends over it, however long and far it went in between; for egui that is no click.
/// Every control of the bar goes through here: one that senses clicks only would leave the drag
/// to the title bar below it, and the window would move.
pub fn pressed(ui: &Ui, control: &Response) -> bool {
    let response = control.interact(Sense::drag());
    let id = response.id.with("held");
    let holds = response.is_pointer_button_down_on();
    let held = ui.data_mut(|data| std::mem::replace(data.get_temp_mut_or(id, false), holds));
    let ends = ui.input(|input| input.pointer.primary_released());
    response.clicked() || held && ends && response.contains_pointer()
}
