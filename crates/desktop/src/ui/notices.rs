//! Messages over the page, newest last, shown until dismissed.
use super::{
    icons::Icon,
    theme,
    widgets::{icon_button, regular},
    UiState,
};
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, CornerRadius, Rect, StrokeKind, Ui,
};

const WIDTH: f32 = 520.0;
/// Later ones wait until an earlier one is dismissed.
const SHOWN: usize = 4;

pub(super) fn show(ui: &mut Ui, page: Rect, state: &mut UiState) {
    let side = WIDTH.min(page.width() - 32.0);
    let mut top = page.top() + 16.0;
    let mut dismissed = None;
    for (index, notice) in state.notices.iter().enumerate().take(SHOWN) {
        let mut job =
            LayoutJob::single_section(notice.clone(), regular(theme::TEXT, theme::INK).format());
        job.wrap = TextWrapping {
            max_width: side - 72.0,
            max_rows: 4,
            ..TextWrapping::default()
        };
        let galley = ui.painter().layout_job(job);
        let height = (galley.size().y + 24.0).max(44.0);
        let card = Rect::from_min_size(
            pos2((page.center().x - side / 2.0).round(), top),
            vec2(side, height),
        );
        let id = ui.scope_id().with(("notice", index));
        ui.interact(card, id, egui::Sense::click())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, notice));
        let radius = CornerRadius::same(12);
        for shadow in theme::card_shadows() {
            ui.painter().add(shadow.as_shape(card, radius));
        }
        let outline = theme::card_outline();
        ui.painter()
            .rect(card, radius, theme::CARD, outline, StrokeKind::Outside);
        let at = pos2(card.left() + 18.0, card.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, theme::INK);
        let close =
            Rect::from_center_size(pos2(card.right() - 24.0, card.center().y), vec2(28.0, 28.0));
        ui.push_id(index, |ui| {
            if icon_button(ui, close, Icon::Close, 16.0, "Dismiss").clicked() {
                dismissed = Some(index);
            }
        });
        top = card.bottom() + 10.0;
    }
    if let Some(index) = dismissed {
        state.notices.remove(index);
    }
}
