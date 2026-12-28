//! The projects in RAM: their total in the status bar, the popover it opens, which lists them
//! and unloads one, and the question before an unload that closes tabs.
use super::{
    icons::Icon,
    press::Change,
    theme,
    widgets::{self, bold},
    Shell,
};
use crate::{memory::Usage, source::ProjectRef, tab::Tab};
use egui::{pos2, vec2, Align, Id, Popup, Pos2, Rect, Response, Role, Ui};

mod popover;
mod question;
#[cfg(test)]
mod tests;

pub(super) use popover::show as popover;
pub(super) use question::show as question;

/// What of it is open.
#[derive(Default)]
pub struct MemoryState {
    open: bool,
    /// Close the popover with the next pass.
    closing: bool,
    question: Option<Question>,
    /// A button in the list that gets the focus back once the question is gone.
    back: Option<Id>,
    /// After a click on a button in the list something else is under the pointer: the question,
    /// or the row that moved there.
    changed: Change,
    /// Where and when a click answered the question. Whatever that covered is under the pointer
    /// then.
    answered: Option<(Pos2, f64)>,
}

/// "Unload … from memory?", for a project with open tabs.
struct Question {
    project: String,
    /// The button that raised it.
    from: Id,
    /// The user is at the keyboard, as far as one can tell: the focus is shown, and goes back to
    /// `from`.
    keyboard: bool,
    /// Its first button does not have the focus yet.
    fresh: bool,
}

impl MemoryState {
    /// The list of projects is on screen.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The question is on screen: nothing below it may react.
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    pub fn close(&mut self) {
        self.question = None;
        self.closing = true;
    }

    /// As if the button of an open project had been clicked.
    #[cfg(test)]
    pub(crate) fn ask(&mut self, project: &str) {
        self.question = Some(Question {
            project: project.to_owned(),
            from: Id::NULL,
            keyboard: false,
            fresh: true,
        });
    }
}

/// The total, ending 20 points before the right end of the `bar`. `None` while there is none:
/// another process has the projects, or nothing runs. It also gives way to what the bar shows
/// up to `end`, which only a very long server name reaches.
pub(super) fn item(ui: &Ui, bar: Rect, end: f32, usage: Option<&Usage>) -> Option<Response> {
    let total = usage?.total.to_string();
    let side = widgets::width(ui.painter(), &total, &bold(theme::SMALL, theme::INK));
    let right = bar.right() - 20.0;
    let content = Rect::from_min_max(
        pos2(right - side - 23.0, bar.top() + 9.0),
        pos2(right, bar.top() + 27.0),
    );
    let area = content.expand2(vec2(8.0, 5.0));
    if area.left() < end {
        return None;
    }
    let name = format!("Memory in use: {total}");
    let response = widgets::hit(ui, area, "memory", Role::Button, &name);
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    if open || response.hovered() {
        ui.painter().rect_filled(area, 8.0, theme::TAB);
    }
    let (glyph, ink) = match open {
        true => (theme::INK, theme::INK),
        false => (theme::MUTED, theme::ICON),
    };
    let center = pos2(content.left() + 8.0, content.center().y);
    widgets::icon(ui.painter(), center, Icon::Memory, 16.0, glyph);
    // A little wider than the text, so that rounding never cuts it.
    let line = content.with_min_x(content.left() + 22.0);
    let style = bold(theme::SMALL, ink);
    widgets::label(ui.painter(), line, Align::Max, &total, &style);
    Some(response)
}

/// The tabs of a project, in their order in the bar.
fn tabs_of<'a>(tabs: &'a [Tab], project: &'a str) -> impl Iterator<Item = &'a Tab> {
    tabs.iter().filter(move |tab| tab.project == project)
}

/// A project's name as an open tab has it, else the list's. Until one of them has it, the ID:
/// agents know the project by it.
fn name_of<'a>(shell: &'a Shell<'_>, project: &'a str) -> &'a str {
    let listed = || {
        let projects: &[ProjectRef] = shell.projects?.as_ref().ok()?;
        let found = projects.iter().find(|listed| listed.project_id == project);
        found.map(|listed| listed.name.as_str())
    };
    let named = |name: &&str| !name.trim().is_empty();
    tabs_of(shell.tabs, project)
        .map(Tab::name)
        .find(named)
        .or_else(|| listed().filter(named))
        .unwrap_or(project)
}
