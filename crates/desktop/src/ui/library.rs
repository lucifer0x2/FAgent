//! The project library: all projects as cards, and what to do when there is none or nothing
//! runs.
use super::{backdrop, icons::Icon, theme, widgets, Action, Shell};
use crate::recent;
use egui::{
    pos2, vec2, Align, Event, FontId, Key, Popup, Rect, RectAlign, Role, Stroke, StrokeKind, Ui,
    WidgetInfo,
};
use std::time::{Duration, Instant};

mod art;
mod generated;
mod grid;
mod illustration;
mod list;
mod message;

use grid::Columns;
pub use list::Order;

/// The title row: its height, the room above it in the design's window and in a low one, and
/// the gap to the cards.
const TITLE: f32 = 44.0;
const ABOVE: f32 = 66.0;
const ABOVE_LOW: f32 = 24.0;
const BELOW: f32 = 26.0;

pub(super) fn show(ui: &mut Ui, page: Rect, shell: &mut Shell<'_>, actions: &mut Vec<Action>) {
    backdrop::dots(ui, page);
    if let Some(problem) = shell.problem.filter(|_| !shell.running) {
        return message::blocked(ui, page, problem, actions);
    }
    let columns = Columns::new(page);
    // Two rows of cards fit under the design's room above.
    let above = (page.height() - 740.0).clamp(ABOVE_LOW, ABOVE);
    let title = Rect::from_min_size(
        pos2(columns.left, page.top() + above),
        vec2(columns.width, TITLE),
    );
    let area = Rect::from_min_max(pos2(page.left(), title.bottom() + BELOW), page.max);
    let projects = match shell.projects {
        None => {
            heading(ui, title, None);
            return grid::placeholder(ui, area, columns);
        }
        Some(Err(error)) => return message::failed(ui, page, &error.message, actions),
        Some(Ok(projects)) if projects.is_empty() => {
            return if shell.status.database.is_some() {
                message::welcome(ui, page, shell, actions)
            } else {
                message::empty_server(ui, page, shell, actions)
            };
        }
        Some(Ok(projects)) => projects,
    };
    heading(ui, title, Some(projects.len()));
    let place = |place| art::at(title.min + vec2(columns.width - 1128.0, 0.0), place);
    search(
        ui,
        place([658.0, 1.0, 304.0, 42.0]),
        &mut shell.state.search,
    );
    sort(ui, place([974.0, 1.0, 154.0, 42.0]), &mut shell.state.order);

    let (state, tabs) = (&mut *shell.state, &*shell.tabs);
    let found = list::select(projects, &state.search, state.order, shell.opened);
    if found.is_empty() {
        if message::no_match(ui, area, &state.search) {
            state.search.clear();
        }
        return;
    }
    let (seconds, now) = (recent::now(), Instant::now());
    let covers = &mut state.covers;
    let clicked = grid::show(ui, area, columns, &found, |ui, index, project| {
        let tab = tabs.iter().find(|tab| tab.project == project.project_id);
        let shown = covers.show(ui.ctx(), project, index, now);
        let document = tab.and_then(|tab| tab.document());
        let pages = document.map(|document| document.pages.len());
        let at = shell.opened.get(&project.project_id).copied();
        grid::Card {
            shown,
            open: tab.is_some(),
            detail: grid::detail(pages.or(shown.pages), project, at, seconds),
        }
    });
    // As on the board, a click beside the list of the projects in memory only closes it.
    let closes = state.memory.is_open() && ui.input(|input| input.pointer.any_click());
    if let Some(project) = clicked.filter(|_| !closes) {
        actions.push(Action::Open(project.clone()));
    }
    // "12 min ago" goes on while nothing else happens.
    ui.ctx().request_repaint_after(Duration::from_secs(60));
}

/// "All projects" and how many there are.
fn heading(ui: &Ui, rect: Rect, count: Option<usize>) {
    let painter = ui.painter();
    let style = widgets::bold(30.0, theme::INK).spacing(-0.75);
    let drawn = widgets::label(painter, rect, Align::Min, "All projects", &style);
    let Some(count) = count else {
        return;
    };
    let (count, style) = (count.to_string(), widgets::bold(theme::TEXT, theme::MUTED));
    let width = (widgets::width(painter, &count, &style) + 16.0).max(26.0);
    let left = rect.left() + (drawn.width() + 12.0).max(163.0);
    let pill = Rect::from_min_size(pos2(left, rect.top() + 10.0), vec2(width, 26.0));
    painter.rect_filled(pill, 13.0, art::rgb(0xe2e6ed));
    widgets::label(painter, pill, Align::Center, &count, &style);
}

/// The white box of the search field and the sort menu.
fn field(ui: &Ui, rect: Rect, active: bool) {
    let border = if active {
        Stroke::new(1.5, theme::ACCENT)
    } else {
        Stroke::new(1.0, theme::OUTLINE)
    };
    ui.painter()
        .rect(rect, 11.0, theme::CARD, border, StrokeKind::Inside);
}

/// `/` goes to the field from anywhere on the page; Escape clears and leaves it.
fn search(ui: &mut Ui, rect: Rect, text: &mut String) {
    let id = ui.scope_id().with("search");
    let focused = ui.memory(|memory| memory.has_focus(id));
    if !focused && !Popup::is_any_open(ui.ctx()) {
        let slash = ui.input_mut(|input| {
            let before = input.events.len();
            let is_slash = |event: &Event| matches!(event, Event::Text(text) if text == "/");
            input.events.retain(|event| !is_slash(event));
            input.events.len() < before
        });
        if slash {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
    }
    field(ui, rect, focused);
    let place = |place| art::at(rect.min, place);
    let glass = rect.min + vec2(24.0, 21.0);
    widgets::icon(ui.painter(), glass, Icon::Search, 20.0, theme::MUTED);
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .hint_text(
            egui::RichText::new("Search projects")
                .size(theme::LARGE)
                .color(theme::MUTED),
        )
        .font(FontId::proportional(theme::LARGE))
        .text_color(theme::INK)
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(214.0);
    let response = ui.put(place([44.0, 1.0, 214.0, 40.0]), edit);
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_label("Search projects");
    });
    // egui takes the focus away on Escape.
    if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
        text.clear();
    }
    if text.is_empty() {
        if !focused {
            let key = place([267.0, 10.0, 23.0, 22.0]);
            let line = Stroke::new(1.0, theme::LINE);
            let fill = art::rgb(0xf5f6f8);
            ui.painter().rect(key, 5.0, fill, line, StrokeKind::Inside);
            let style = widgets::bold(theme::TEXT, theme::MUTED);
            widgets::label(ui.painter(), key, Align::Center, "/", &style);
        }
        return;
    }
    let clear = place([266.0, 8.0, 26.0, 26.0]);
    if widgets::icon_button(ui, clear, Icon::Close, 16.0, "Clear search").clicked() {
        text.clear();
        ui.memory_mut(|memory| memory.request_focus(id));
    }
}

fn sort(ui: &mut Ui, rect: Rect, order: &mut Order) {
    let name = format!("Sort by {}", order.text().to_lowercase());
    let response = widgets::hit(ui, rect, "sort", Role::ComboBox, &name);
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    field(ui, rect, open);
    if response.hovered() && !open {
        ui.painter().rect_filled(rect.shrink(1.0), 10.0, theme::TAB);
    }
    let painter = ui.painter();
    let place = |place| art::at(rect.min, place);
    let icon = |x: f32, icon| {
        widgets::icon(painter, rect.min + vec2(x, 21.0), icon, 18.0, theme::MUTED);
    };
    icon(23.0, Icon::Sort);
    icon(136.0, Icon::ExpandMore);
    let style = widgets::bold(theme::TEXT, theme::INK);
    let text = place([41.0, 11.0, 86.0, 20.0]);
    widgets::label(painter, text, Align::Min, order.text(), &style);

    let menu = Popup::menu(&response)
        .align(RectAlign::BOTTOM_END)
        .gap(6.0)
        .width(rect.width())
        .frame(egui::Frame::popup(ui.style()).inner_margin(6));
    menu.show(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for option in Order::ALL {
            let size = vec2(rect.width() - 12.0, 34.0);
            let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let response = widgets::hit(ui, row, option.text(), Role::RadioButton, option.text());
            let front = *order == option;
            response.widget_info(|| {
                WidgetInfo::selected(Role::RadioButton, true, front, option.text())
            });
            let (fill, ink) = if front {
                (theme::ACCENT_SOFT, theme::ACCENT)
            } else if response.hovered() {
                (theme::TAB, theme::INK)
            } else {
                (theme::CARD, theme::INK)
            };
            ui.painter().rect_filled(row, 7.0, fill);
            let text = Rect::from_min_max(row.min + vec2(10.0, 0.0), row.max);
            let style = widgets::bold(theme::TEXT, ink);
            widgets::label(ui.painter(), text, Align::Min, option.text(), &style);
            if response.clicked() {
                *order = option;
                ui.close();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Modifiers, RawInput};

    struct Page {
        context: Context,
        text: String,
    }

    impl Page {
        /// One pass over the search field and a card beside it; true when the field has the
        /// focus afterwards.
        fn pass(&mut self, events: Vec<Event>) -> bool {
            let mut focused = false;
            let input = RawInput {
                events,
                ..RawInput::default()
            };
            let mut output = self.context.run_ui(input, |ui| {
                let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(304.0, 42.0));
                search(ui, rect, &mut self.text);
                widgets::hit(ui, rect.translate(vec2(0.0, 60.0)), 0, Role::Button, "Card");
                let id = ui.scope_id().with("search");
                focused = ui.memory(|memory| memory.has_focus(id));
            });
            output.textures_delta.clear();
            focused
        }

        fn key(&mut self, key: Key) -> bool {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }])
        }
    }

    #[test]
    fn slash_goes_to_the_search_and_escape_clears_and_leaves_it() {
        let context = Context::default();
        crate::ui::install(&context);
        let mut page = Page {
            context,
            text: String::new(),
        };
        let typed = |text: &str| vec![Event::Text(text.into())];
        assert!(!page.pass(Vec::new()));
        assert!(!page.pass(typed("a")), "other keys do not");
        assert!(page.pass(typed("/")));
        assert_eq!(page.text, "", "the slash itself is not typed");
        assert!(page.pass(typed("a/b")) && page.pass(typed("/")));
        assert_eq!(page.text, "a/b/", "in the field it is a letter");
        assert!(!page.key(Key::Escape));
        assert_eq!(page.text, "");
        assert!(!page.pass(Vec::new()));
        // Also while something else has the focus.
        page.key(Key::Tab);
        page.key(Key::Tab);
        assert!(page.pass(typed("/")));
    }
}
