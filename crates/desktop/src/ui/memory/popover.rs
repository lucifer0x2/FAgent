//! The list of the projects in RAM, over the right end of the status bar. It grows upward.
use super::{name_of, tabs_of, Question};
use crate::{
    memory::Resident,
    ui::{
        layout,
        list::List,
        press::{clicked, is_by_key, Change},
        theme,
        widgets::{self, bold, regular},
        Action, Shell,
    },
};
use egui::{
    pos2, vec2, Align, Frame, Id, Popup, PopupAnchor, PopupCloseBehavior, Rect, RectAlign,
    Response, Role, Sense, SetOpenCommand, Ui, WidgetInfo,
};

const WIDTH: f32 = 360.0;
/// Its right edge is that of the cards.
const SIDE: f32 = layout::SIDE;
const ABOVE_BAR: f32 = 8.0;
const HEADER: f32 = 55.0;
/// What stands in for the rows when there are none.
const EMPTY: f32 = 60.0;
const LIST: List = List {
    row: 40.0,
    gap: 4.0,
    top: 8.0,
    bottom: 8.0,
    side: 9.0,
};
/// More rows scroll.
const ROWS: usize = 8;

const BADGE: f32 = 20.0;
const GAP: f32 = 10.0;
const BUTTON: f32 = 28.0;
const AMOUNT: f32 = 54.0;

/// Comes last in a pass, so that a click or a key that closes it did nothing else before.
/// `item` is what opens it; `asked`: the question had this pass, and the clicks were its.
pub fn show(
    ui: &Ui,
    item: Option<&Response>,
    asked: bool,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let closing = std::mem::take(&mut shell.state.memory.closing);
    let Some((item, usage)) = item.zip(shell.memory) else {
        shell.state.memory.open = false;
        return;
    };
    let id = Popup::default_response_id(item);
    if closing {
        Popup::close_id(ui.ctx(), id);
    }
    let rows = match usage.projects.len() {
        0 => EMPTY,
        count => LIST.height(count.min(ROWS)),
    };
    let window = ui.ctx().content_rect();
    let bottom = window.bottom() - layout::STATUS_BAR - ABOVE_BAR;
    let corner = pos2(window.right() - SIDE - WIDTH, bottom - HEADER - rows);
    // A key that is held would open and close it in turn.
    let toggle = clicked(ui, item).then_some(SetOpenCommand::Toggle);
    // By its corner: placed by its lower edge, it would jump when a row comes or goes.
    let popup = Popup::from_response(item)
        .open_memory(toggle)
        .anchor(PopupAnchor::Position(corner))
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(0.0)
        .close_behavior(match asked {
            true => PopupCloseBehavior::IgnoreClicks,
            false => PopupCloseBehavior::CloseOnClickOutside,
        })
        .frame(Frame::NONE)
        .accessible_name("Projects in memory");
    // egui keeps the card in the window by the size it had: for a list that became shorter that
    // is too high up.
    let last = popup.get_expected_size();
    let resized = last.is_some_and(|last| last != vec2(WIDTH, HEADER + rows));
    // Whoever opened it with a key goes on in it with keys.
    let enter = is_by_key(item);
    let back = focus_back(ui, shell);
    popup.show(|ui| {
        let size = vec2(WIDTH, HEADER + rows);
        let (card, _) = ui.allocate_exact_size(size, Sense::hover());
        widgets::popover(ui.painter(), card);
        header(ui, card, &usage.total.to_string());
        let body = card.with_min_y(card.top() + HEADER);
        if usage.projects.is_empty() {
            return empty(ui, body);
        }
        let track = Rect::from_min_max(
            body.min + vec2(0.0, 4.0),
            body.max - vec2(3.0, f32::from(theme::CARD_RADIUS)),
        );
        let count = usage.projects.len();
        LIST.show_few(ui, (body, track), "memory", count, |ui, index, rect| {
            let project = &usage.projects[index];
            let button = row(ui, rect, project, shell);
            if enter && index == 0 || back == Some(button.id) {
                ui.ctx()
                    .memory_mut(|memory| memory.request_focus(button.id));
            }
            if button.gained_focus() {
                button.scroll_to_me(None);
            }
            if shell.state.memory.changed.clicked(ui, &button) {
                shell.state.memory.changed = Change::now(ui);
                unload(ui, &project.project, &button, shell, actions);
            }
        });
    });
    let open = Popup::is_id_open(ui.ctx(), id);
    // A closed one keeps the size it had.
    if open && resized {
        ui.ctx()
            .request_discard("the list of projects has another size");
    }
    shell.state.memory.open = open;
}

/// The button the question came from, as soon as egui lets it have the focus again: the layers
/// below a dialog have to wait for the pass after its last one.
fn focus_back(ui: &Ui, shell: &mut Shell<'_>) -> Option<Id> {
    let back = shell.state.memory.back?;
    if ui.ctx().memory(|memory| memory.top_modal_layer().is_some()) {
        ui.ctx().request_repaint();
        return None;
    }
    shell.state.memory.back = None;
    Some(back)
}

fn header(ui: &Ui, card: Rect, total: &str) {
    let line = Rect::from_min_size(card.min + vec2(17.0, 16.0), vec2(WIDTH - 34.0, 22.0));
    let style = bold(theme::LARGE, theme::INK);
    widgets::label(ui.painter(), line, Align::Min, "Projects in memory", &style);
    widgets::label(ui.painter(), line, Align::Max, total, &style);
    let rule = card.left_top() + vec2(0.0, HEADER - 1.0);
    widgets::line(ui.painter(), rule, WIDTH);
}

fn empty(ui: &Ui, body: Rect) {
    let text = "Nothing is loaded. Open a project to load it.";
    let line = Rect::from_min_size(body.min + vec2(17.0, 20.0), vec2(WIDTH - 34.0, 20.0));
    ui.interact(line, ui.scope_id().with("empty"), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let style = regular(theme::TEXT, theme::MUTED);
    widgets::label(ui.painter(), line, Align::Center, text, &style);
}

/// Badge, name, "Open", the amount and the button, which is returned.
fn row(ui: &Ui, row: Rect, resident: &Resident, shell: &Shell<'_>) -> Response {
    let (project, amount) = (&resident.project, resident.amount.to_string());
    let name = name_of(shell, project);
    let open = match tabs_of(shell.tabs, project).count() {
        0 => None,
        1 => Some("Open".to_owned()),
        tabs => Some(format!("{tabs} tabs")),
    };
    let told = match &open {
        Some(open) => format!("{name}, {amount}, {}", open.to_lowercase()),
        None => format!("{name}, {amount}"),
    };
    ui.interact(row, ui.scope_id().with(("row", project)), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &told));

    let painter = ui.painter();
    let middle = row.center().y;
    let from = |left: f32, right: f32| {
        Rect::from_min_max(pos2(left, middle - 10.0), pos2(right, middle + 10.0))
    };
    let badge = Rect::from_min_size(row.min + vec2(8.0, 10.0), vec2(BADGE, BADGE));
    widgets::project_badge(painter, badge, project);
    let button = Rect::from_center_size(
        pos2(row.right() - BUTTON / 2.0, middle),
        vec2(BUTTON, BUTTON),
    );
    // The widest amount may use the gap before it.
    let amounts = from(button.left() - 2.0 * GAP - AMOUNT, button.left() - GAP);
    let style = regular(theme::TEXT, theme::ICON);
    widgets::label(painter, amounts, Align::Max, &amount, &style);
    let mut right = amounts.left();
    if let Some(open) = open {
        let style = bold(theme::SMALL, theme::ACCENT);
        let side = widgets::width(painter, &open, &style) + 1.0;
        let text = from(right - side, right);
        widgets::label(painter, text, Align::Max, &open, &style);
        let dot = pos2(text.left() - 6.5, middle);
        painter.circle_filled(dot, 2.5, theme::ACCENT);
        right = dot.x - 2.5 - GAP;
    }
    let style = bold(theme::TEXT, theme::INK);
    let text = from(badge.right() + GAP, right);
    widgets::label(painter, text, Align::Min, name, &style);
    stop(ui, button, project, name)
}

/// The square that unloads a project.
fn stop(ui: &Ui, rect: Rect, project: &str, name: &str) -> Response {
    let name = format!("Unload {name} from memory");
    let response = widgets::hit(ui, rect, ("unload", project), Role::Button, &name);
    let ink = if response.hovered() {
        ui.painter().rect_filled(rect, 8.0, theme::DANGER_SOFT);
        theme::DANGER
    } else {
        theme::MUTED
    };
    let square = Rect::from_center_size(rect.center(), vec2(10.0, 10.0));
    ui.painter().rect_filled(square, 2.0, ink);
    response.on_hover_text(name)
}

/// At once, or after the question when tabs close with it.
fn unload(
    ui: &Ui,
    project: &str,
    button: &Response,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    if tabs_of(shell.tabs, project).next().is_none() {
        return actions.push(Action::Unload(project.to_owned()));
    }
    shell.state.memory.question = Some(Question {
        project: project.to_owned(),
        from: button.id,
        keyboard: is_by_key(button),
        fresh: true,
    });
    ui.ctx().request_repaint();
}
