//! The project and pages card.
use super::{
    icons::Icon,
    list::{List, Reveal},
    theme,
    widgets::{self, bold, hit, regular},
    Action, Shell,
};
use crate::{source::ProjectRef, tab::Tab};
use egui::{pos2, vec2, Align, Frame, Popup, PopupAnchor, Rect, RectAlign, Role, WidgetInfo};

const HEADER: f32 = 54.0;
/// The fixed part: the header and the "Pages" line.
const FIXED: f32 = 93.0;
const LIST: List = List {
    row: 40.0,
    gap: 4.0,
    top: 4.0,
    bottom: 9.0,
    side: 9.0,
};
const RADIUS: f32 = 9.0;
const BADGE: f32 = 20.0;
const GLYPH: f32 = 17.0;
/// Space inside a row, and between its parts.
const PADDING: f32 = 11.0;

/// Taller menus of projects scroll; the half row shows that there is more.
const MENU_HEIGHT: f32 = 8.5 * (LIST.row + LIST.gap);

pub(super) fn show(
    ui: &mut egui::Ui,
    card: Rect,
    index: usize,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let mut ui = widgets::card_ui(ui, card, "Project and pages");
    project(&ui, card, index, shell, actions);
    let divider = pos2(card.left(), card.top() + HEADER);
    widgets::line(ui.painter(), divider, card.width());
    pages(&mut ui, card, &mut shell.tabs[index]);
}

/// The header: the project in front, and a menu of the others.
fn project(ui: &egui::Ui, card: Rect, index: usize, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    let tab = &shell.tabs[index];
    let at =
        |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(card.min + vec2(x, y), vec2(w, h));
    let button = at(6.0, 6.0, card.width() - 12.0, HEADER - 12.0);
    let name = format!("{}, other projects", tab.name());
    let response = hit(ui, button, "project", Role::Button, &name);
    let menu = Popup::menu(&response);
    let open = menu.is_open();
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    if response.hovered() || open {
        ui.painter().rect_filled(button, 10.0, theme::TAB);
    }
    widgets::project_badge(ui.painter(), at(16.0, 17.0, BADGE, BADGE), &tab.project);
    let style = bold(theme::LARGE, theme::INK);
    let line = at(45.0, 16.0, 176.0, 22.0);
    widgets::label(ui.painter(), line, Align::Min, tab.name(), &style);
    let glyph = if open {
        Icon::ExpandLess
    } else {
        Icon::ExpandMore
    };
    let center = card.min + vec2(233.0, 27.0);
    widgets::icon(ui.painter(), center, glyph, 16.0, theme::MUTED);

    // The menu lies under the header, as wide as the card with its hairline.
    let header = at(-1.0, 0.0, card.width() + 2.0, HEADER);
    let room = ui.ctx().content_rect().bottom() - header.bottom() - 24.0;
    let frame = Frame::NONE
        .fill(theme::CARD)
        .stroke(theme::card_outline())
        .corner_radius(theme::CARD_RADIUS)
        .shadow(theme::card_shadows()[0]);
    menu.anchor(PopupAnchor::from(header))
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(6.0)
        .width(card.width())
        .frame(frame)
        .accessible_name("Other projects")
        .show(|ui| {
            if let Some(project) = projects(ui, card.width(), room, &tab.project, shell) {
                actions.push(Action::Open(project));
                ui.close();
            }
        });
}

/// The menu's content. Returns the project that was chosen.
fn projects(
    ui: &mut egui::Ui,
    width: f32,
    room: f32,
    current: &str,
    shell: &Shell<'_>,
) -> Option<ProjectRef> {
    let others: Vec<&ProjectRef> = match shell.projects {
        Some(Ok(projects)) => projects
            .iter()
            .filter(|project| project.project_id != current)
            .collect(),
        _ => Vec::new(),
    };
    if others.is_empty() {
        let text = match shell.projects {
            None => "Reading the projects…",
            Some(Err(error)) => &error.message,
            Some(Ok(_)) => "There is no other project.",
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), egui::Sense::hover());
        let style = regular(theme::TEXT, theme::MUTED);
        widgets::label(
            ui.painter(),
            rect.shrink2(vec2(16.0, 0.0)),
            Align::Min,
            text,
            &style,
        );
        return None;
    }
    let menu = List {
        top: LIST.side,
        ..LIST
    };
    let height = menu.height(others.len()).min(MENU_HEIGHT).min(room);
    let (body, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let mut chosen = None;
    menu.show(
        ui,
        body,
        "projects",
        others.len(),
        None,
        |ui, index, rect| {
            let project = others[index];
            let open = shell
                .tabs
                .iter()
                .any(|tab| tab.project == project.project_id);
            let name = match open {
                true => format!("{}, open in a tab", project.name),
                false => project.name.clone(),
            };
            let response = hit(ui, rect, &project.project_id, Role::MenuItem, &name);
            if response.hovered() {
                ui.painter().rect_filled(rect, RADIUS, theme::TAB);
            }
            let badge = pos2(rect.left() + PADDING, rect.center().y - BADGE / 2.0);
            let badge = Rect::from_min_size(badge, vec2(BADGE, BADGE));
            widgets::project_badge(ui.painter(), badge, &project.project_id);
            if open {
                dot(ui, rect);
            }
            let style = regular(theme::TEXT, theme::INK);
            text(ui, rect, badge.right() + PADDING, &project.name, &style);
            if response.clicked() {
                chosen = Some(project.clone());
            }
        },
    );
    chosen
}

fn pages(ui: &mut egui::Ui, card: Rect, tab: &mut Tab) {
    let Some(document) = tab.document() else {
        return;
    };
    let line = Rect::from_min_size(card.min + vec2(16.0, 70.0), vec2(226.0, 18.0));
    let title = bold(theme::SMALL, theme::MUTED);
    widgets::label(ui.painter(), line, Align::Min, "Pages", &title);
    let count = document.pages.len();
    let faint = bold(theme::SMALL, theme::FAINT);
    widgets::label(ui.painter(), line, Align::Max, &count.to_string(), &faint);

    let current = tab.page().map(|page| page.id.as_str());
    let front = document
        .pages
        .iter()
        .position(|page| Some(&*page.id) == current);
    // Another page came to the front: show its row once, then leave the list to the user.
    let seen_id = ui.scope_id().with(("page-in-front", &tab.project));
    let seen: Option<String> = ui.data(|data| data.get_temp(seen_id));
    let mut reveal = None;
    if let Some(page) = current.filter(|page| seen.as_deref() != Some(*page)) {
        reveal = front.map(Reveal::Nearest);
        let page = page.to_owned();
        ui.data_mut(|data| data.insert_temp(seen_id, page));
    }

    // Stops above the card's round corners, which the rows would reach.
    let body = Rect::from_min_max(card.min + vec2(0.0, FIXED), card.max - vec2(0.0, 2.0));
    let mut chosen = None;
    let salt = ("pages", &tab.project);
    LIST.show(ui, body, salt, count, reveal, |ui, index, rect| {
        let page = &document.pages[index];
        let selected = front == Some(index);
        let response = hit(ui, rect, &page.id, Role::ListItem, &page.name);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &page.name));
        let (fill, glyph, style) = if selected {
            let style = bold(theme::TEXT, theme::ACCENT);
            (Some(theme::ACCENT_SOFT), theme::ACCENT, style)
        } else {
            let fill = response.hovered().then_some(theme::TAB);
            (fill, theme::FAINT, regular(theme::TEXT, theme::INK))
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(rect, RADIUS, fill);
        }
        let center = pos2(rect.left() + PADDING + GLYPH / 2.0, rect.center().y);
        widgets::icon(ui.painter(), center, Icon::Description, GLYPH, glyph);
        if selected {
            dot(ui, rect);
        }
        let left = rect.left() + PADDING + GLYPH + PADDING;
        text(ui, rect, left, &page.name, &style);
        if response.clicked() {
            chosen = Some(page.id.clone());
        }
    });
    if let Some(page) = chosen {
        tab.show_page(&page);
        ui.request_repaint();
    }
}

/// The accent dot at the right of a row.
fn dot(ui: &egui::Ui, row: Rect) {
    let center = pos2(row.right() - PADDING - 3.0, row.center().y);
    ui.painter().circle_filled(center, 3.0, theme::ACCENT);
}

/// A row's name, up to where its dot is.
fn text(ui: &egui::Ui, row: Rect, left: f32, name: &str, style: &widgets::Type) {
    let right = row.right() - PADDING - 6.0 - PADDING;
    let rect = Rect::from_min_max(pos2(left, row.top()), pos2(right, row.bottom()));
    widgets::label(ui.painter(), rect, Align::Min, name, style);
}
