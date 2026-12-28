//! Text of more than one line.
use super::{
    theme,
    widgets::{self, Type},
};
use egui::{pos2, text::LayoutJob, Galley, Rect, Role, Sense, Ui, WidgetInfo};
use std::sync::Arc;

/// Height of a line.
pub const LINE: f32 = 20.0;

/// Text of a few lines, cut with an ellipsis after `rows`.
pub fn wrapped(ui: &Ui, text: &str, style: &Type, width: f32, rows: usize) -> Arc<Galley> {
    let mut format = style.format();
    format.line_height = Some(LINE);
    let mut job = LayoutJob::single_section(text.into(), format);
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = rows;
    ui.painter().layout_job(job)
}

/// Paints `galley` in the vertical center of `rect`, readable by a screen reader; what was cut
/// shows on hover.
pub fn text(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let at = pos2(rect.left(), widgets::line_top(rect, &galley));
    let area = Rect::from_min_size(at, galley.size());
    let full = galley.job.text.clone();
    let id = ui.scope_id().with(("text", &full));
    let response = ui.interact(area, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &full));
    if galley.elided {
        response.on_hover_text(full);
    }
    ui.painter().galley(at, galley, theme::INK);
}
