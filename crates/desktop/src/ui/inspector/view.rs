//! The sections under the inspector's head, from top to bottom.
use super::{flow::Flow, sheet::Sheet, value::decimal, LEFT};
use crate::{
    tab::Tab,
    ui::{
        theme,
        widgets::{self, label, regular},
        Action,
    },
};
use egui::{Align, Pos2, Rect, Role, Sense, Ui, WidgetInfo};

/// Paints everything below the head and returns the content's bottom. `card` is the card's top
/// left corner.
pub(super) fn show(
    ui: &mut Ui,
    card: Pos2,
    tab: &Tab,
    sheet: &Sheet,
    actions: &mut Vec<Action>,
) -> f32 {
    let node = ui.scope_id().with((&tab.project, tab.selection()));
    let mut flow = Flow::new(ui, card, node, actions);
    for section in &sheet.sections {
        flow.section(section.title);
        flow.rows(&section.rows);
    }
    bounds(&mut flow, tab);
    if !sheet.motions.is_empty() && flow.toggle("Animations", true) {
        for motion in &sheet.motions {
            flow.motion(motion);
        }
        flow.end_motions();
    }
    scene(&mut flow, tab);
    if !sheet.more.is_empty() && flow.toggle("More properties", false) {
        flow.rows(&sheet.more);
    }
    flow.end()
}

/// Where the engine laid the node out, in pixels of its frame.
fn bounds(flow: &mut Flow<'_>, tab: &Tab) {
    flow.section("Computed bounds");
    let Some(bounds) = tab.selected_bounds() else {
        let frame = tab.selected_frame();
        let error = frame.and_then(|frame| tab.frame_error(&frame.id));
        return flow.note(error.unwrap_or("Shown once its frame is loaded."));
    };
    if bounds.hidden {
        return flow.note("Hidden: it takes no layout space.");
    }
    let unit = flow.at(220.0, 0.0, 44.0);
    let style = regular(theme::SMALL, theme::MUTED);
    label(flow.ui.painter(), unit, Align::Max, "px", &style);
    let sides = [
        [("X", bounds.x), ("Y", bounds.y)],
        [("W", bounds.width), ("H", bounds.height)],
    ];
    for (index, pair) in sides.into_iter().enumerate() {
        flow.line();
        if index == 0 {
            let top = flow.at(139.5, 1.0, 1.0).min;
            widgets::bar(flow.ui.painter(), top, 42.0);
        }
        for ((name, value), x) in pair.into_iter().zip([LEFT, 149.5]) {
            let half = flow.at(x, 0.0, 114.5);
            flow.pair(half, name, &decimal(value.into()).into());
        }
    }
    if bounds.kind == "text" {
        flow.value("Text lines", &bounds.lines.to_string().into());
    }
    // The numbers above are those of layout, the ones on the board of what is seen.
    let shapes = (tab.shape(&bounds.id), tab.shape(&bounds.frame_id));
    if let ((Some(node), Some(frame)), Some(_)) = (shapes, bounds.quad) {
        let [x, y] = [0, 1].map(|k| decimal(node.rect[k] - frame.rect[k]));
        flow.value("Turned, seen at", &format!("{x}, {y}").into());
    }
}

/// The scene the numbers above come from: the web inspector's names for the same values.
fn scene(flow: &mut Flow<'_>, tab: &Tab) {
    let shown = tab.selected_bounds().map(|bounds| bounds.frame_id);
    let frame = shown.or_else(|| Some(tab.selected_frame()?.id.clone()));
    let Some(frame) = frame.and_then(|frame| tab.model.frame(&frame)) else {
        return;
    };
    flow.section("Scene source");
    flow.value("Revision", &frame.revision.to_string().into());
    flow.value("Renderer", &frame.summary.renderer_version.as_str().into());
    let space = frame.summary.coordinate_space.as_str();
    flow.value("Coordinates", &space.into());
}

/// Text painted at `rect`, for screen readers and with a tooltip.
pub(super) fn describe(
    ui: &Ui,
    rect: Rect,
    salt: impl std::hash::Hash + std::fmt::Debug,
    text: &str,
    tip: Option<&str>,
) {
    let response = ui.interact(rect, ui.scope_id().with(("text", salt)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    if let Some(tip) = tip {
        response.on_hover_text(tip);
    }
}
