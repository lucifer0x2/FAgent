//! The pill under the board: select, hand, zoom with its menu, fit and full screen; and the
//! keys that do the same.
use super::{
    canvas, icons::Icon, layout::Cards, theme, widgets, Action, Shell, Tool, WindowAction,
};
use crate::{board::Area, lod::Preset, tab::Tab};
use egui::{
    pos2, vec2, Align, Key, Modifiers, Popup, PopupKind, Pos2, Rect, RectAlign, Response, Role,
    Sense, Ui, WidgetInfo,
};

/// The zooms the menu offers.
const ZOOMS: [f64; 3] = [0.5, 1.0, 2.0];

const MENU_WIDTH: f32 = 196.0;
const MENU_PADDING: f32 = 6.0;
const MENU_ROW: f32 = 32.0;
/// The line between the zooms and the detail, with the title under it.
const MENU_TITLE: f32 = 40.0;

pub(super) fn show(
    ui: &mut Ui,
    cards: &Cards,
    board: Rect,
    index: usize,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let now = ui.input(|input| input.time);
    let aim = canvas::free_area(board, cards);
    let mut card = widgets::card_ui(ui, cards.controls, "Canvas controls");
    let ui = &mut card;
    let at = |x: f32, y: f32| cards.controls.min + vec2(x, y);
    let square = |x: f32, side: f32| Rect::from_center_size(at(x, 24.0), vec2(side, side));
    let tab = &mut shell.tabs[index];

    let hand = is_hand(ui, shell.state.tool);
    for (tool, x, glyph, size, name, key) in [
        (Tool::Select, 28.0, Icon::Select, 20.0, "Select tool", "V"),
        (Tool::Hand, 74.0, Icon::Hand, 22.0, "Hand tool", "H"),
    ] {
        let on = hand == (tool == Tool::Hand);
        let response = button(ui, square(x, 36.0), glyph, size, name, key, on);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
        if response.clicked() {
            shell.state.tool = tool;
        }
    }
    widgets::bar(ui.painter(), at(105.0, 13.0), 22.0);
    if button(
        ui,
        square(130.0, 32.0),
        Icon::Remove,
        18.0,
        "Zoom out",
        "−",
        false,
    )
    .clicked()
    {
        tab.zoom_step(false, aim, now);
    }
    let zoom = Rect::from_min_size(at(147.0, 8.0), vec2(56.0, 32.0));
    zoom_menu(ui, zoom, tab, aim, now, shell.settings.detail, actions);
    if button(
        ui,
        square(220.0, 32.0),
        Icon::Add,
        18.0,
        "Zoom in",
        "+",
        false,
    )
    .clicked()
    {
        tab.zoom_step(true, aim, now);
    }
    widgets::bar(ui.painter(), at(244.0, 13.0), 22.0);
    if button(
        ui,
        square(274.0, 36.0),
        Icon::FitScreen,
        22.0,
        "Zoom to fit",
        "0",
        false,
    )
    .clicked()
    {
        tab.fit();
    }
    let full = square(325.0, 36.0);
    if button(ui, full, Icon::Fullscreen, 20.0, "Full screen", "", false).clicked() {
        actions.push(Action::Window(WindowAction::Fullscreen));
    }
    // The cards are drawn by now: whichever of them set the camera off, the next pass follows.
    if tab.is_moving() {
        ui.request_repaint();
    }
}

fn button(
    ui: &Ui,
    rect: Rect,
    glyph: Icon,
    size: f32,
    name: &str,
    key: &str,
    on: bool,
) -> Response {
    let response = widgets::hit(ui, rect, name, Role::Button, name);
    let (fill, color) = match (on, response.hovered()) {
        (true, _) => (Some(theme::ACCENT_SOFT), theme::ACCENT),
        (false, true) => (Some(theme::TAB), theme::ICON),
        (false, false) => (None, theme::ICON),
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 10.0, fill);
    }
    widgets::icon(ui.painter(), rect.center(), glyph, size, color);
    if key.is_empty() {
        response.on_hover_text(name)
    } else {
        response.on_hover_text(format!("{name} ({key})"))
    }
}

/// The zoom as people read it: whole percents, one decimal under 10%.
fn percent(zoom: f64) -> String {
    let percent = zoom * 100.0;
    if percent < 9.95 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    }
}

/// The zoom percentage, and the menu it opens.
fn zoom_menu(
    ui: &mut Ui,
    rect: Rect,
    tab: &mut Tab,
    aim: Area,
    now: f64,
    detail: Preset,
    actions: &mut Vec<Action>,
) {
    let shown = percent(tab.camera.zoom);
    let response = widgets::hit(ui, rect, "zoom", Role::Button, &format!("Zoom, {shown}"));
    let popup = Popup::from_toggle_button_response(&response)
        .kind(PopupKind::Menu)
        .align(RectAlign::TOP)
        .gap(16.0)
        .frame(egui::Frame::NONE)
        .accessible_name("Zoom and level of detail");
    if response.hovered() || popup.is_open() {
        ui.painter().rect_filled(rect, 10.0, theme::TAB);
    }
    let style = widgets::bold(theme::LARGE, theme::ICON);
    widgets::label(ui.painter(), rect, Align::Center, &shown, &style);
    popup.show(|ui| {
        let rows = (1 + ZOOMS.len() + Preset::ALL.len()) as f32;
        let height = 2.0 * MENU_PADDING + rows * MENU_ROW + MENU_TITLE;
        let (menu, _) = ui.allocate_exact_size(vec2(MENU_WIDTH, height), Sense::hover());
        widgets::card(ui.painter(), menu);
        let mut at = menu.min + vec2(MENU_PADDING, MENU_PADDING);
        if menu_row(ui, &mut at, "Zoom to fit", "0", None) {
            tab.fit();
        }
        for zoom in ZOOMS {
            let key = if zoom == 1.0 { "1" } else { "" };
            if menu_row(ui, &mut at, &percent(zoom), key, None) {
                tab.zoom_to(zoom, aim, now);
            }
        }
        widgets::line(ui.painter(), pos2(menu.left(), at.y + 6.0), menu.width());
        let title = Rect::from_min_size(at + vec2(10.0, 14.0), vec2(160.0, 22.0));
        let style = widgets::bold(theme::SMALL, theme::MUTED);
        widgets::label(ui.painter(), title, Align::Min, "Level of detail", &style);
        at.y += MENU_TITLE;
        for preset in Preset::ALL {
            let on = preset == detail;
            if menu_row(ui, &mut at, preset.label(), "", Some(on)) && !on {
                actions.push(Action::Detail(preset));
            }
        }
    });
}

/// One row at `at`, which moves on to the next. `on` is for a choice among rows. True when it
/// was chosen.
fn menu_row(ui: &Ui, at: &mut Pos2, name: &str, key: &str, on: Option<bool>) -> bool {
    let rect = Rect::from_min_size(*at, vec2(MENU_WIDTH - 2.0 * MENU_PADDING, MENU_ROW));
    at.y += MENU_ROW;
    let response = widgets::hit(ui, rect, name, Role::Button, name);
    if let Some(on) = on {
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
    }
    let painter = ui.painter();
    let on = on == Some(true);
    if on {
        painter.rect_filled(rect, 8.0, theme::ACCENT_SOFT);
        let dot = pos2(rect.right() - 13.0, rect.center().y);
        painter.circle_filled(dot, 3.0, theme::ACCENT);
    } else if response.hovered() {
        painter.rect_filled(rect, 8.0, theme::TAB);
    }
    let style = if on {
        widgets::bold(theme::TEXT, theme::ACCENT)
    } else {
        widgets::regular(theme::TEXT, theme::INK)
    };
    let text = rect.shrink2(vec2(10.0, 0.0));
    widgets::label(painter, text, Align::Min, name, &style);
    let hint = widgets::regular(theme::SMALL, theme::FAINT);
    widgets::label(painter, text, Align::Max, key, &hint);
    response.clicked()
}

/// The hand tool is chosen, or lent by the space bar.
pub(super) fn is_hand(ui: &Ui, tool: Tool) -> bool {
    // A focused button takes the space bar as its click.
    tool == Tool::Hand
        || (!ui.egui_wants_keyboard_input() && ui.input(|input| input.key_down(Key::Space)))
}

/// The board's keys, while no text field and no menu has them. The zoom keys also work with
/// Cmd/Ctrl, where egui would scale the whole shell instead.
pub(super) fn keys(ui: &Ui, tab: &mut Tab, tool: &mut Tool, aim: Area, now: f64) {
    if ui.text_edit_focused() || Popup::is_any_open(ui) {
        return;
    }
    let pressed = |modifiers: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(modifiers, key));
    let plain = |key| pressed(Modifiers::NONE, key);
    let zoom = |key| pressed(Modifiers::NONE, key) || pressed(Modifiers::COMMAND, key);
    if zoom(Key::Plus) || zoom(Key::Equals) {
        tab.zoom_step(true, aim, now);
    }
    if zoom(Key::Minus) {
        tab.zoom_step(false, aim, now);
    }
    if zoom(Key::Num0) {
        tab.fit();
    }
    if plain(Key::Num1) {
        tab.zoom_to(1.0, aim, now);
    }
    if plain(Key::V) {
        *tool = Tool::Select;
    }
    if plain(Key::H) {
        *tool = Tool::Hand;
    }
    if plain(Key::Escape) {
        tab.select(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_zooms_keep_a_decimal() {
        let shown = [0.005, 0.0994, 0.0996, 0.641, 12.5].map(percent);
        assert_eq!(shown, ["0.5%", "9.9%", "10%", "64%", "1250%"]);
    }
}
