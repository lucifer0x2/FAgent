//! What runs, at the bottom: `Local`, `SQLite`, `MCP on` with its address, and the renderer.
//! Every item opens its settings section.
use super::{
    icons::Icon,
    layout, theme,
    widgets::{bar, bold, hit, icon, icon_button, label, regular, width},
    Action, Section, Shell,
};
use egui::{pos2, vec2, Align, Rect, Role, Sense, Ui};

/// From the end of an item's text to the divider, and from there to the next icon.
const BEFORE_BAR: f32 = 24.0;
const AFTER_BAR: f32 = 17.0;

pub(super) fn show(ui: &mut Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    egui::Panel::bottom("status")
        .frame(egui::Frame::NONE.fill(theme::CARD))
        .show_separator_line(false)
        .exact_size(layout::STATUS_BAR)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            super::widgets::line(ui.painter(), rect.min, rect.width());
            let end = connection(ui, rect, shell, actions);
            renderer(ui, rect, end, shell);
        });
}

/// Returns where the items end.
fn connection(ui: &mut Ui, rect: Rect, shell: &Shell<'_>, actions: &mut Vec<Action>) -> f32 {
    let status = shell.status;
    let mut left = rect.left() + 20.0;
    if status.mode.is_empty() {
        return left;
    }
    let mode = (Icon::Computer, status.mode.as_str(), Section::Connection);
    let mcp = match status.listener {
        Some(_) => "MCP on",
        None => "MCP off",
    };
    let database = status.database.as_deref();
    let local = database.map(|name| {
        [
            (Icon::Database, name, Section::Database),
            (Icon::Bolt, mcp, Section::Mcp),
        ]
    });
    for (index, (glyph, text, section)) in std::iter::once(mode)
        .chain(local.into_iter().flatten())
        .enumerate()
    {
        if index > 0 {
            bar(
                ui.painter(),
                pos2(left + BEFORE_BAR, rect.top() + 10.0),
                16.0,
            );
            left += BEFORE_BAR + AFTER_BAR;
        }
        let style = bold(theme::SMALL, theme::ICON);
        let side = 23.0 + width(ui.painter(), text, &style);
        let area = Rect::from_min_size(pos2(left, rect.top() + 9.0), vec2(side, 18.0));
        let button = hit(
            ui,
            area.expand2(vec2(8.0, 4.0)),
            text,
            Role::Button,
            &format!("{text}: settings"),
        );
        if button.hovered() {
            let around = area.expand2(vec2(8.0, 4.0));
            ui.painter().rect_filled(around, 7.0, theme::TAB);
        }
        let center = pos2(left + 8.0, area.center().y);
        icon(ui.painter(), center, glyph, 16.0, theme::MUTED);
        let line = Rect::from_min_max(pos2(left + 23.0, area.top()), area.max + vec2(1.0, 0.0));
        label(ui.painter(), line, Align::Min, text, &style);
        if button.clicked() {
            actions.push(Action::Settings(section));
        }
        left += side;
    }
    if let Some(origin) = &status.listener {
        let address = origin.trim_start_matches("http://");
        let style = regular(theme::SMALL, theme::MUTED);
        let side = width(ui.painter(), address, &style) + 1.0;
        left += 16.0;
        let line = Rect::from_min_size(pos2(left, rect.top() + 9.0), vec2(side, 18.0));
        label(ui.painter(), line, Align::Min, address, &style);
        left += side + 7.0;
        let copy = Rect::from_center_size(pos2(left + 7.0, line.center().y), vec2(24.0, 24.0));
        if icon_button(ui, copy, Icon::ContentCopy, 14.0, "Copy MCP URL").clicked() {
            actions.push(Action::CopyMcpUrl);
        }
        left += 19.0;
    }
    left
}

/// The GPU backend, and before it the frames still loading.
fn renderer(ui: &mut Ui, rect: Rect, end: f32, shell: &Shell<'_>) {
    let backend = shell.renderer.split_whitespace().next().unwrap_or_default();
    let name = format!("wgpu {backend}");
    let style = bold(theme::SMALL, theme::ICON);
    let side = width(ui.painter(), &name, &style).max(96.0) + 1.0;
    let line = Rect::from_min_size(
        pos2(rect.right() - 16.0 - side, rect.top() + 9.0),
        vec2(side, 18.0),
    );
    let mut left = line.left() - 23.0;
    if left > end {
        label(ui.painter(), line, Align::Min, &name, &style);
        let center = pos2(left + 8.0, line.center().y);
        icon(ui.painter(), center, Icon::Memory, 16.0, theme::MUTED);
        let area = Rect::from_min_max(pos2(left, line.top()), line.max);
        ui.interact(area, ui.scope_id().with("renderer"), Sense::hover())
            .on_hover_text(shell.renderer);
    }

    let front = shell.active.and_then(|index| shell.tabs.get(index));
    let Some(tab) = front.filter(|tab| tab.remaining() > 0) else {
        return;
    };
    let frames = tab.page().map_or(0, |page| page.frames.len());
    let text = format!(
        "Loading {} of {frames}",
        frames.saturating_sub(tab.remaining())
    );
    let style = regular(theme::SMALL, theme::MUTED);
    let side = width(ui.painter(), &text, &style) + 1.0;
    left -= 24.0 + side;
    if left - 24.0 > end {
        let line = Rect::from_min_size(pos2(left, line.top()), vec2(side, 18.0));
        label(ui.painter(), line, Align::Min, &text, &style);
        let spinner = Rect::from_center_size(pos2(left - 14.0, line.center().y), vec2(12.0, 12.0));
        egui::Spinner::new()
            .color(theme::ACCENT)
            .paint_at(ui, spinner);
    }
}
