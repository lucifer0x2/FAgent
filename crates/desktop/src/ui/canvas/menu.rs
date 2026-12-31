//! The menu of a right click on the board: the layers under the pointer, to select another one,
//! and what the inspector does with the selected one.
use crate::{
    tab::Tab,
    ui::{
        icons::Icon,
        inspector,
        menu::{Row, PADDING, ROW},
        widgets, Action, ExportFormat, Shell,
    },
};
use egui::{
    os::OperatingSystem, pos2, vec2, Event, Frame, Id, PointerButton, Popup, PopupAnchor,
    PopupKind, Pos2, Rect, Response, Sense, SetOpenCommand, Ui,
};
use std::sync::Arc;

const WIDTH: f32 = 232.0;
/// The most layers it lists.
pub(super) const MOST: usize = 8;
/// The line between the layers and the actions, with the room around it.
const DIVIDER: f32 = 13.0;

const ACTIONS: [(Choice, &str, Icon); 4] = [
    (Choice::CopyLink, "Copy link", Icon::Link),
    (Choice::CopyId, "Copy ID", Icon::ContentCopy),
    (
        Choice::Export(ExportFormat::Png),
        "Export PNG",
        Icon::Download,
    ),
    (
        Choice::Export(ExportFormat::Svg),
        "Export SVG",
        Icon::Download,
    ),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    /// By its place in the list.
    Layer(usize),
    CopyLink,
    CopyId,
    Export(ExportFormat),
}

/// What the clicks of a pass ask for.
#[derive(Debug, Clone, Copy)]
pub(super) struct Clicks {
    /// Ctrl was held when the primary button went down, on macOS, where that is a right click.
    with_ctrl: bool,
}

impl Clicks {
    /// To be called in every pass: a click ends in a later one than it began, and Ctrl may be let go
    /// before the button is.
    pub fn of(ui: &Ui) -> Self {
        let slot = Id::unique("a press with Ctrl");
        if ui.ctx().os() != OperatingSystem::Mac {
            return Self { with_ctrl: false };
        }
        let mut held: bool = ui.data(|data| data.get_temp(slot)).unwrap_or_default();
        let mut with_ctrl = false;
        ui.input(|input| {
            for event in &input.events {
                match event {
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers,
                        ..
                    } => held = modifiers.ctrl,
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        ..
                    } => with_ctrl = held,
                    _ => {}
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(slot, held));
        Self { with_ctrl }
    }

    /// Whether a click on `response` asks for the menu. The one with Ctrl is a plain click to egui.
    pub fn ask(self, response: &Response) -> bool {
        let is_primary = response.clicked_by(PointerButton::Primary);
        response.secondary_clicked() || (self.with_ctrl && is_primary)
    }
}

/// A click that asked for the menu, and has selected what is there.
pub(super) struct Asked {
    /// Where it was. The pointer itself may have left the window in the same pass.
    pub at: Pos2,
    /// To be listed.
    pub layers: Vec<String>,
}

pub(super) fn show(
    ui: &Ui,
    board: &Response,
    asked: Option<Asked>,
    index: usize,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let id = Popup::default_response_id(board);
    let is_asked = asked.is_some();
    if let Some(asked) = asked {
        ui.data_mut(|data| data.insert_temp(id, Arc::new(asked)));
    }
    let tab = &shell.tabs[index];
    // There was none, or a revision without it came: a menu that is not shown closes.
    let Some(node) = tab.selection().map(str::to_owned) else {
        return;
    };
    if !is_asked && !Popup::is_id_open(ui.ctx(), id) {
        return;
    }
    let Some(asked) = ui.data(|data| data.get_temp::<Arc<Asked>>(id)) else {
        return;
    };
    let popup = Popup::from_response(board)
        .open_memory(is_asked.then_some(SetOpenCommand::Bool(true)))
        .anchor(PopupAnchor::Position(asked.at))
        .kind(PopupKind::Menu)
        .frame(Frame::NONE)
        .accessible_name("Layers and actions");
    let is_exporting = shell.state.exporting.is_some();
    let shown = popup.show(|ui| rows(ui, tab, &node, &asked.layers, is_exporting));
    match shown.and_then(|shown| shown.inner) {
        Some(Choice::Layer(at)) => shell.tabs[index].select(Some(asked.layers[at].clone())),
        Some(Choice::CopyLink) => inspector::copy_link(ui, tab, &node, shell, actions),
        Some(Choice::CopyId) => inspector::copy_id(ui, tab, &node, actions),
        Some(Choice::Export(format)) => actions.extend(inspector::export(tab, &node, format)),
        None => {}
    }
}

fn rows(
    ui: &mut Ui,
    tab: &Tab,
    selected: &str,
    layers: &[String],
    is_exporting: bool,
) -> Option<Choice> {
    let layers = layers.iter().enumerate().filter_map(|(at, id)| {
        // One that is gone meanwhile has no name.
        let name = inspector::name(tab.document()?, id)?;
        let kind = tab.document()?.node(id)?.kind();
        Some((at, id, name, Icon::of_kind(kind)))
    });
    let layers: Vec<_> = layers.collect();
    let count = layers.len() + ACTIONS.len();
    let height = 2.0 * PADDING + count as f32 * ROW + DIVIDER;
    let (menu, _) = ui.allocate_exact_size(vec2(WIDTH, height), Sense::hover());
    widgets::popover(ui.painter(), menu);
    let mut chosen = None;
    let mut top = menu.top() + PADDING;
    let mut next = || {
        let row = Rect::from_min_size(
            pos2(menu.left() + PADDING, top),
            vec2(WIDTH - 2.0 * PADDING, ROW),
        );
        top += ROW;
        row
    };
    for (at, id, name, icon) in &layers {
        let row = Row {
            name,
            index: *at,
            icon: Some(*icon),
            on: Some(id.as_str() == selected),
            ..Row::default()
        };
        if row.show(ui, next()) {
            chosen = Some(Choice::Layer(*at));
        }
    }
    let line = pos2(menu.left(), next().top() + (DIVIDER / 2.0).floor());
    widgets::line(ui.painter(), line, WIDTH);
    for (at, (choice, name, icon)) in ACTIONS.into_iter().enumerate() {
        let is_export = matches!(choice, Choice::Export(_));
        let row = Row {
            name,
            index: MOST + at,
            icon: Some(icon),
            key: match choice {
                Choice::CopyLink if cfg!(target_os = "macos") => "⌘C",
                Choice::CopyLink => "Ctrl+C",
                _ => "",
            },
            disabled: (is_export && is_exporting).then_some(inspector::EXPORT_RUNS),
            ..Row::default()
        };
        let rect = next().translate(vec2(0.0, DIVIDER - ROW));
        if row.show(ui, rect) {
            chosen = Some(choice);
        }
    }
    chosen
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
