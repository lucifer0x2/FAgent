//! The pill under the board: select, hand, Dev Mode, zoom with its menu, fit and full screen; and
//! the keys that do the same.
use super::{
    canvas,
    icons::Icon,
    layout::{self, Cards},
    menu::{Row, PADDING, ROW},
    press, theme, widgets, Action, Shell, Tool, UiState, WindowAction,
};
use crate::{board::Area, lod::Preset, session::DevMode, tab::Tab};
use egui::{
    lerp, pos2, vec2, Align, Event, Id, Key, Modifiers, Popup, PopupKind, Pos2, Rect, RectAlign,
    Response, Role, Sense, SetOpenCommand, Ui, Vec2, WidgetInfo,
};

/// The zooms the menu offers.
const ZOOMS: [f64; 3] = [0.5, 1.0, 2.0];

const MENU_WIDTH: f32 = 196.0;
/// The line between the zooms and the detail, with the title under it.
const MENU_TITLE: f32 = 40.0;

/// What is in the pill, from its left end on.
struct Places {
    select: Rect,
    hand: Rect,
    dev: Rect,
    /// The lines around the zoom, by their left end.
    bars: [f32; 2],
    minus: Rect,
    zoom: Rect,
    plus: Rect,
    fit: Rect,
    full: Rect,
}

impl Places {
    /// A pill that is narrower than in the design has less room between them, and all of the same
    /// size.
    fn of(pill: Rect) -> Self {
        let least = layout::LEAST_CONTROLS;
        let share = (pill.width() - least) / (layout::CONTROLS.x - least);
        let mut left = pill.left();
        // The next one, after the room it has in the narrowest pill and in the design's.
        let mut next = |least: f32, most: f32, side: Vec2| {
            left += lerp(least..=most, share.clamp(0.0, 1.0)).round();
            let place = Rect::from_min_size(pos2(left, pill.center().y - side.y / 2.0), side);
            left += side.x;
            place
        };
        let (large, small, bar) = (vec2(36.0, 36.0), vec2(32.0, 32.0), vec2(1.0, 22.0));
        let [select, hand, dev] = [10.0, 4.0, 4.0].map(|least| next(least, 10.0, large));
        let before = next(9.0, 13.0, bar);
        let minus = next(6.0, 8.0, small);
        let zoom = next(1.0, 1.0, vec2(56.0, 32.0));
        let plus = next(1.0, 1.0, small);
        let after = next(6.0, 8.0, bar);
        Self {
            select,
            hand,
            dev,
            bars: [before.left(), after.left()],
            minus,
            zoom,
            plus,
            fit: next(8.0, 11.0, large),
            full: next(6.0, 15.0, large),
        }
    }
}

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
    let places = Places::of(cards.controls);
    let tab = &mut shell.tabs[index];

    let hand = is_hand(ui, shell.state.tool);
    for (tool, rect, glyph, size, name, key) in [
        (
            Tool::Select,
            places.select,
            Icon::Select,
            20.0,
            "Select tool",
            "V",
        ),
        (Tool::Hand, places.hand, Icon::Hand, 22.0, "Hand tool", "H"),
    ] {
        let on = hand == (tool == Tool::Hand);
        let response = button(ui, rect, glyph, size, name, key, on);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
        if response.clicked() {
            shell.state.tool = tool;
        }
    }
    dev_mode(ui, places.dev, &mut shell.state.dev_mode);
    for left in places.bars {
        widgets::bar(
            ui.painter(),
            pos2(left, places.zoom.center().y - 11.0),
            22.0,
        );
    }
    if button(ui, places.minus, Icon::Remove, 18.0, "Zoom out", "−", false).clicked() {
        tab.zoom_step(false, aim, now);
    }
    zoom_menu(
        ui,
        places.zoom,
        tab,
        aim,
        now,
        shell.settings.detail,
        actions,
    );
    if button(ui, places.plus, Icon::Add, 18.0, "Zoom in", "+", false).clicked() {
        tab.zoom_step(true, aim, now);
    }
    if button(
        ui,
        places.fit,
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
    let full = button(
        ui,
        places.full,
        Icon::Fullscreen,
        20.0,
        "Full screen",
        "",
        false,
    );
    if press::clicked(ui, &full) {
        actions.push(Action::Window(WindowAction::Fullscreen));
    }
    // The cards are drawn by now: whichever of them set the camera off, the next pass follows.
    if tab.is_moving() {
        ui.request_repaint();
    }
}

/// The switch between a board that says sizes and distances and one that does not. It goes with every
/// tool.
fn dev_mode(ui: &Ui, rect: Rect, dev_mode: &mut DevMode) {
    let (name, on) = ("Dev Mode", dev_mode.0);
    let key = match cfg!(target_os = "macos") {
        true => "⇧D",
        false => "Shift + D",
    };
    let response = button(ui, rect, Icon::Code, 22.0, name, key, on);
    if press::clicked(ui, &response) {
        dev_mode.0 = !on;
    }
    // A button that stays down.
    let on = dev_mode.0;
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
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
    let toggle = press::clicked(ui, &response).then_some(SetOpenCommand::Toggle);
    let popup = Popup::from_response(&response)
        .open_memory(toggle)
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
        let height = 2.0 * PADDING + rows * ROW + MENU_TITLE;
        let (menu, _) = ui.allocate_exact_size(vec2(MENU_WIDTH, height), Sense::hover());
        widgets::card(ui.painter(), menu);
        let mut at = menu.min + vec2(PADDING, PADDING);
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
fn menu_row(ui: &mut Ui, at: &mut Pos2, name: &str, key: &str, on: Option<bool>) -> bool {
    let rect = Rect::from_min_size(*at, vec2(MENU_WIDTH - 2.0 * PADDING, ROW));
    at.y += ROW;
    let row = Row {
        name,
        key,
        on,
        ..Row::default()
    };
    row.show(ui, rect)
}

/// The hand tool is chosen, or lent by the space bar.
pub(super) fn is_hand(ui: &Ui, tool: Tool) -> bool {
    // A focused button takes the space bar as its click.
    tool == Tool::Hand
        || (!ui.egui_wants_keyboard_input() && ui.input(|input| input.key_down(Key::Space)))
}

/// The board's keys, while no text field and no menu has them. The zoom keys also work with
/// Cmd/Ctrl.
pub(super) fn keys(ui: &Ui, board: Id, tab: &mut Tab, state: &mut UiState, aim: Area, now: f64) {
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
        state.tool = Tool::Select;
    }
    if plain(Key::H) {
        state.tool = Tool::Hand;
    }
    if is_pressed_once(ui, Modifiers::SHIFT, Key::D) {
        state.dev_mode.0 = !state.dev_mode.0;
    }
    if plain(Key::Escape) {
        tab.select(None);
    }
    // A control that has the focus takes them as its click.
    let focused = ui.memory(|memory| memory.focused());
    if focused.is_some_and(|focused| focused != board) {
        return;
    }
    // First the one with more to it: without Shift is with it as well.
    if is_pressed_once(ui, Modifiers::SHIFT, Key::Enter) {
        tab.select_parent();
    } else if is_pressed_once(ui, Modifiers::NONE, Key::Enter) {
        tab.select_child();
    }
}

/// Whether a key went down, for what a key that is held must not do over and over.
fn is_pressed_once(ui: &Ui, with: Modifiers, wanted: Key) -> bool {
    let is_new = |event: &Event| match event {
        Event::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => *key == wanted && modifiers.matches_logically(with),
        _ => false,
    };
    ui.input_mut(|input| {
        let is_new = input.events.iter().any(is_new);
        input.consume_key(with, wanted);
        is_new
    })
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
