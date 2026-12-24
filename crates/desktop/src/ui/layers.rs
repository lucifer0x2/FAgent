//! The layers card: the page's frames as a tree that opens one level at a time.
use super::{
    icons::Icon,
    list::{List, Reveal},
    theme,
    widgets::{self, bold, regular},
};
use crate::{board::Node, layers::Row, tab::Tab};
use egui::{
    pos2, vec2, Align, Color32, EventFilter, Id, Key, Modifiers, Painter, Rect, Response, Role,
    Sense, Stroke, StrokeKind, WidgetInfo,
};

const HEADER: f32 = 54.0;
const LIST: List = List {
    row: 34.0,
    gap: 0.0,
    top: 7.0,
    bottom: 8.0,
    side: 0.0,
};
/// A row's content starts here, one step further right per level.
const PADDING: f32 = 12.0;
const STEP: f32 = 16.0;
/// Deeper rows keep this indent, so that a name still has room.
const MAX_STEPS: usize = 8;
const CHEVRON: f32 = 14.0;
const GLYPH: f32 = 17.0;
const GAP: f32 = 6.0;
/// The names, a size below the rest of the shell: the tree is dense.
const TEXT: f32 = 13.0;

/// What the pointer did to a row.
enum Pressed {
    Toggle(usize),
    Select(usize),
}

pub(super) fn show(ui: &mut egui::Ui, card: Rect, tab: &mut Tab) {
    let mut ui = widgets::card_ui(ui, card, "Layers");
    if header(&ui, card) {
        tab.layers.close_all();
    }
    let followed = tab.reveal_layer().map(Reveal::Center);
    let body = Rect::from_min_max(pos2(card.left(), card.top() + HEADER + 1.0), card.max);
    let list = ui.interact(body, focus_id(&ui), Sense::focusable_noninteractive());
    list.widget_info(|| WidgetInfo::labeled(Role::Tree, true, "Layers"));
    let moved = keys(&ui, &list, tab).map(Reveal::Nearest);

    let Some(page) = tab.page() else {
        return;
    };
    if page.frames.is_empty() {
        let line = Rect::from_min_size(body.min + vec2(16.0, 7.0), vec2(228.0, LIST.row));
        let style = regular(TEXT, theme::FAINT);
        let text = "This page has no frames.";
        widgets::label(ui.painter(), line, Align::Min, text, &style);
        return;
    }
    let salt = ("layers", &tab.project, &page.id);
    let count = tab.layers.rows().len();
    let mut pressed = None;
    LIST.show(
        &mut ui,
        body,
        salt,
        count,
        moved.or(followed),
        |ui, index, rect| {
            pressed = row(ui, card, rect, index, tab).or(pressed.take());
        },
    );
    let ring_id = list.id.with("clicked");
    match pressed {
        Some(Pressed::Toggle(index)) => tab.layers.toggle(index),
        Some(Pressed::Select(index)) => tab.select_layer(index),
        None => {
            focus_ring(&ui, body, &list, ring_id);
            return;
        }
    }
    // The arrow keys go on from the row that was clicked.
    list.request_focus();
    ui.data_mut(|data| data.insert_temp(ring_id, true));
    ui.request_repaint();
}

fn focus_id(ui: &egui::Ui) -> Id {
    ui.scope_id().with("layers-list")
}

/// Returns true when every layer is to be closed.
fn header(ui: &egui::Ui, card: Rect) -> bool {
    let title = Rect::from_min_size(card.min + vec2(16.0, 16.0), vec2(196.0, 22.0));
    let style = bold(15.0, theme::INK);
    widgets::label(ui.painter(), title, Align::Min, "Layers", &style);
    let button = Rect::from_center_size(card.min + vec2(234.0, 27.0), vec2(32.0, 32.0));
    let collapse = widgets::icon_button(ui, button, Icon::Layers, 18.0, "Collapse all layers");
    let divider = pos2(card.left(), card.top() + HEADER);
    widgets::line(ui.painter(), divider, card.width());
    collapse.clicked()
}

/// The arrow keys while the list has the focus. Returns the row they moved to.
fn keys(ui: &egui::Ui, list: &Response, tab: &mut Tab) -> Option<usize> {
    if !list.has_focus() {
        return None;
    }
    let arrows = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(list.id, arrows));
    let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let current = tab.layers.current();
    let mut to = None;
    if pressed(Key::ArrowDown) {
        to = Some(current.map_or(0, |row| row + 1));
    }
    if pressed(Key::ArrowUp) {
        to = Some(current.map_or(0, |row| row.saturating_sub(1)));
    }
    if pressed(Key::ArrowRight) {
        if let Some(row) = current {
            tab.layers.open(row);
        }
    }
    if pressed(Key::ArrowLeft) {
        if let Some(row) = current {
            if tab.layers.rows()[row].open {
                tab.layers.close(row);
            } else {
                to = tab.layers.parent(row);
            }
        }
    }
    let to = to.filter(|row| *row < tab.layers.rows().len() && Some(*row) != current)?;
    tab.select_layer(to);
    ui.request_repaint();
    Some(to)
}

/// The list shows its focus once a key was used, not after a click.
fn focus_ring(ui: &egui::Ui, body: Rect, list: &Response, clicked: Id) {
    let by_click = list.has_focus()
        && ui.data(|data| data.get_temp(clicked).unwrap_or(false))
        && !ui.input(|input| input.keys_down.iter().next().is_some());
    ui.data_mut(|data| data.insert_temp(clicked, by_click));
    if list.has_focus() && !by_click {
        let ring = Stroke::new(2.0, theme::ACCENT.gamma_multiply(0.6));
        let radius = theme::CARD_RADIUS - 3;
        ui.painter()
            .rect_stroke(body.shrink(3.0), radius, ring, StrokeKind::Inside);
    }
}

fn row(ui: &mut egui::Ui, card: Rect, rect: Rect, index: usize, tab: &Tab) -> Option<Pressed> {
    let layer = tab.layers.rows().get(index)?;
    let node = tab.document()?.node(&layer.id)?;
    let selected = tab.layers.selected() == Some(&*layer.id);
    let name = node.name();

    // One stop for the Tab key: the rows take clicks, the list takes the focus.
    let id = ui.scope_id().with(("layer", &layer.id));
    let response = ui.interact(rect, id, Sense::CLICK);
    let left = rect.left() + PADDING + STEP * layer.depth.min(MAX_STEPS) as f32;
    let chevron = Rect::from_min_max(
        pos2(left - GAP, rect.top()),
        pos2(left + CHEVRON + GAP / 2.0, rect.bottom()),
    );
    let disclosure = layer
        .expandable
        .then(|| ui.interact(chevron, id.with("disclosure"), Sense::CLICK));
    describe(ui, layer, name, selected, &response, disclosure.as_ref());

    let fill = match selected {
        true => Some(theme::ACCENT_SOFT),
        false => response.contains_pointer().then_some(theme::TAB),
    };
    if let Some(fill) = fill {
        // Cut out of the card, so that a row at its bottom follows the round corners.
        let clip = rect.intersect(ui.clip_rect());
        ui.painter()
            .with_clip_rect(clip)
            .rect_filled(card, theme::CARD_RADIUS, fill);
    }
    let shade = |color: Color32| {
        if layer.hidden {
            color.gamma_multiply(0.5)
        } else {
            color
        }
    };
    let (mark, glyph, ink) = match selected {
        true => (theme::ACCENT, theme::ACCENT, theme::ACCENT),
        false => (theme::MUTED, theme::ICON, theme::INK),
    };
    let painter = ui.painter().clone();
    if let Some(disclosure) = &disclosure {
        let center = pos2(left + CHEVRON / 2.0, rect.center().y);
        if disclosure.hovered() {
            let fill = theme::INK.gamma_multiply(0.08);
            painter.rect_filled(Rect::from_center_size(center, vec2(20.0, 20.0)), 6.0, fill);
        }
        let icon = if layer.open {
            Icon::ExpandMore
        } else {
            Icon::ChevronRight
        };
        widgets::icon(&painter, center, icon, CHEVRON, shade(mark));
    }
    let left = left + CHEVRON + GAP;
    let center = pos2(left + GLYPH / 2.0, rect.center().y);
    widgets::icon(&painter, center, icon(node), GLYPH, shade(glyph));
    let style = match selected {
        true => bold(TEXT, shade(ink)),
        false => regular(TEXT, shade(ink)),
    };
    let text = Rect::from_min_max(
        pos2(left + GLYPH + GAP, rect.top()),
        pos2(rect.right() - 8.0, rect.bottom()),
    );
    widgets::label(&painter, text, Align::Min, name, &style);

    let clicked = response.clicked();
    let toggled = disclosure.is_some_and(|disclosure| disclosure.clicked());
    let cut = |painter: &Painter| widgets::width(painter, name, &style) > text.width();
    if response.hovered() && cut(&painter) {
        response.on_hover_text(name);
    }
    match (toggled, clicked) {
        (true, _) => Some(Pressed::Toggle(index)),
        (_, true) => Some(Pressed::Select(index)),
        _ => None,
    }
}

/// What assistive technology reads.
fn describe(
    ui: &egui::Ui,
    layer: &Row,
    name: &str,
    selected: bool,
    row: &Response,
    disclosure: Option<&Response>,
) {
    row.widget_info(|| WidgetInfo::selected(Role::TreeItem, true, selected, name));
    ui.ctx().accesskit_node_builder(row.id, |node| {
        node.set_level(layer.depth + 1);
        if layer.expandable {
            node.set_expanded(layer.open);
        }
    });
    if let Some(disclosure) = disclosure {
        let verb = if layer.open { "Close" } else { "Open" };
        disclosure
            .widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{verb} {name}")));
    }
}

fn icon(node: &Node) -> Icon {
    match node.kind.as_str() {
        "frame" | "group" => Icon::Tag,
        "text" => Icon::Title,
        // Four parts of one shape, as design tools mark a component.
        "instance" => Icon::GridView,
        _ => Icon::CropSquare,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Document;
    use egui::{Event, PointerButton, Pos2, RawInput, Shape};
    use serde_json::json;
    use std::{sync::Arc, time::Instant};

    /// Ten rows high: 62 pt above the first row, 8 pt below the last.
    const CARD: Rect = Rect {
        min: pos2(20.0, 20.0),
        max: pos2(280.0, 430.0),
    };

    /// The card on its own, in an egui context without a window.
    struct Window {
        context: egui::Context,
        tab: Tab,
        texts: Vec<(String, Pos2)>,
        time: f64,
    }

    impl Window {
        /// A page of `frames` frames; each has one group with three texts.
        fn open(frames: usize) -> Self {
            let node = |id: String, parent: Option<String>, sort: usize, kind: &str| {
                json!({"id":id,"parentId":parent,"sortKey":sort,"kind":kind,
                    "props":{"name":id}})
            };
            let mut nodes = vec![node("page".into(), None, 0, "page")];
            for at in 0..frames {
                let (frame, group) = (format!("f{at}"), format!("f{at}-group"));
                nodes.push(node(frame.clone(), Some("page".into()), at, "frame"));
                nodes.push(node(group.clone(), Some(frame), 0, "group"));
                for text in 0..3 {
                    let id = format!("f{at}-text{text}");
                    nodes.push(node(id, Some(group.clone()), text, "rectangle"));
                }
            }
            let snapshot = json!({
                "schemaVersion":4,"projectId":"p","slug":"p","name":"P","revision":1,
                "nodes":nodes,"tokens":[],"styles":[],"assets":[],"fonts":[],
                "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
            });
            let json = snapshot.to_string();
            let mut tab = Tab::new("p".into(), "P".into());
            tab.receive(Arc::new(Document::parse(&json).unwrap()), json);
            tab.run(Instant::now());
            assert_eq!(tab.error, None);
            let context = egui::Context::default();
            crate::ui::install(&context);
            let mut window = Self {
                context,
                tab,
                texts: Vec::new(),
                time: 0.0,
            };
            window.settle();
            window
        }

        fn pass(&mut self, events: Vec<Event>) {
            self.time += 0.1;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(980.0, 600.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let tab = &mut self.tab;
            let mut output = self.context.run_ui(input, |ui| show(ui, CARD, tab));
            output.textures_delta.clear();
            self.texts.clear();
            for shape in output.shapes {
                if let Shape::Text(text) = shape.shape {
                    let at = text.visual_bounding_rect().center();
                    self.texts.push((text.galley.text().to_owned(), at));
                }
            }
        }

        /// Passes until scrolling has ended.
        fn settle(&mut self) {
            for _ in 0..10 {
                self.pass(Vec::new());
            }
        }

        /// The height of a row, if it is laid out.
        fn at(&self, name: &str) -> Option<f32> {
            let text = self.texts.iter().find(|(text, _)| text == name);
            text.map(|(_, at)| at.y)
        }

        /// One step of two fingers on a trackpad.
        fn pull(&mut self, y: f32) {
            self.pass(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, y),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Trackpad,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn click(&mut self, x: f32, y: f32) {
            let pos = pos2(x, y);
            self.pass(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.pass(vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.settle();
        }

        fn press(&mut self, key: Key) {
            for pressed in [true, false] {
                self.pass(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.settle();
        }

        fn rows(&self) -> usize {
            self.tab.layers.rows().len()
        }
    }

    #[test]
    fn a_row_selects_and_moves_the_camera_and_its_chevron_only_opens() {
        let mut window = Window::open(3);
        let y = window.at("f1").unwrap();
        window.click(CARD.left() + PADDING + 7.0, y);
        assert_eq!((window.tab.selection(), window.rows()), (None, 4));
        assert_eq!(window.tab.focused(), None);
        let y = window.at("f1-group").unwrap();
        window.click(CARD.center().x, y);
        assert_eq!(window.tab.selection(), Some("f1-group"));
        assert_eq!(window.tab.focused(), Some("f1-group"));
        assert_eq!(window.rows(), 4, "a click on the name opens nothing");
        window.click(CARD.left() + 234.0, CARD.top() + 27.0);
        assert_eq!(window.rows(), 3, "the header closes all layers");
    }

    #[test]
    fn the_list_stops_at_its_ends_while_fingers_pull_on() {
        let mut window = Window::open(200);
        window.pass(vec![Event::PointerMoved(CARD.center())]);
        let first = window.at("f0").unwrap();
        for _ in 0..20 {
            window.pull(60.0);
            assert_eq!(window.at("f0"), Some(first));
        }
        window.pull(-20_000.0);
        window.settle();
        let last = window.at("f199").unwrap();
        assert!(CARD.bottom() - last < 40.0, "{last}");
        for _ in 0..20 {
            window.pull(-60.0);
            assert_eq!(window.at("f199"), Some(last));
        }
        window.settle();
        window.pull(20.0);
        window.settle();
        assert_eq!(window.at("f199"), Some(last + 20.0));
    }

    #[test]
    fn a_selection_on_the_board_scrolls_to_its_row_and_one_in_the_card_does_not() {
        let mut window = Window::open(200);
        assert!(window.texts.len() < 40, "only rows in view are laid out");
        assert_eq!(window.at("f100-text1"), None);
        window.tab.select(Some("f100-text1".into()));
        window.settle();
        let middle = (CARD.top() + HEADER + 1.0 + CARD.bottom()) / 2.0;
        assert!((window.at("f100-text1").unwrap() - middle).abs() < 3.0);
        assert_eq!(window.rows(), 204);

        let y = window.at("f102").unwrap();
        window.click(CARD.center().x, y);
        assert_eq!(window.tab.selection(), Some("f102"));
        assert_eq!(window.at("f102"), Some(y));

        // Closed by hand, it stays closed.
        window.tab.select(Some("f100-text2".into()));
        window.settle();
        let y = window.at("f100").unwrap();
        window.click(CARD.left() + PADDING + 7.0, y);
        assert_eq!((window.rows(), window.at("f100")), (200, Some(y)));
    }

    #[test]
    fn the_arrow_keys_walk_the_tree() {
        let mut window = Window::open(30);
        let y = window.at("f0").unwrap();
        window.click(CARD.center().x, y);
        window.press(Key::ArrowRight);
        assert_eq!(window.rows(), 31);
        window.press(Key::ArrowDown);
        assert_eq!(window.tab.selection(), Some("f0-group"));
        window.press(Key::ArrowLeft);
        assert_eq!(window.tab.selection(), Some("f0"));
        window.press(Key::ArrowLeft);
        assert_eq!(window.rows(), 30);
        window.press(Key::ArrowUp);
        assert_eq!(window.tab.selection(), Some("f0"));
        for _ in 0..12 {
            window.press(Key::ArrowDown);
        }
        assert_eq!(window.tab.selection(), Some("f12"));
        assert_eq!(window.tab.focused(), Some("f12"));
        assert!(window.at("f12").unwrap() < CARD.bottom() - 17.0);
    }
}
