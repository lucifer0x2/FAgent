//! The read-only inspector card: what is selected, its authored properties in words, where it
//! was laid out, and its link and image files. Everything under the header scrolls in the card.
use super::{
    icons::Icon,
    layout::Cards,
    theme,
    widgets::{self, bold, icon, icon_button, label, regular},
    Action, Shell,
};
use crate::tab::Tab;
use egui::{pos2, vec2, Align, Color32, Id, Pos2, Rect, Shadow, Stroke, StrokeKind, Ui};
pub(super) use head::EXPORT_RUNS;
pub(super) use link::{copy as copy_link, copy_id, export};
pub(super) use sheet::name;
use sheet::Sheet;
use std::{sync::Arc, time::Duration};
pub(super) use value::decimal;

mod changes;
mod flow;
mod head;
mod link;
mod made;
mod motion;
mod reader;
mod rows;
mod scope;
mod setting;
mod sheet;
mod swatch;
mod value;
mod vector;
mod view;

/// The fixed header and the hairline under it.
const HEADER: f32 = 55.0;
/// The card's content column: 248 pt between two margins of 16.
const LEFT: f32 = 16.0;
const RIGHT: f32 = 264.0;

pub(super) fn show(
    ui: &mut Ui,
    cards: &Cards,
    index: usize,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let tab = &shell.tabs[index];
    link::key(ui, tab, shell, actions);
    let copied = tab.selection().map(|node| {
        [
            (link::control(tab, node), "Link copied"),
            (link::id_control(tab, node), "ID copied"),
        ]
    });
    let hidden = &mut shell.tabs[index].inspector_hidden;
    let Some(card) = cards.inspector else {
        let copied = copied.into_iter().flatten();
        let copied = copied.filter(|(control, _)| just_copied(ui, *control));
        // There is room for one note: that of the last.
        let copied =
            copied.max_by(|(a, _), (b, _)| copied_at(ui, *a).total_cmp(&copied_at(ui, *b)));
        let copied = copied.map(|(_, note)| note);
        return put_away(ui, cards.free.right_top(), hidden, copied);
    };
    let mut ui = widgets::card_ui(ui, card, "Inspect");
    header(&ui, card, hidden);
    let tab = &shell.tabs[index];
    // The project may be without the node: not read yet, or an agent has just removed it.
    let selected = tab.selection();
    let selected = selected.and_then(|id| Some((id, sheet_of(&ui, tab, id)?)));
    let Some((id, sheet)) = selected else {
        return nothing_selected(&ui, card);
    };
    let body = Rect::from_min_max(card.min + vec2(0.0, HEADER), card.max);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    ui.set_clip_rect(body.intersect(ui.clip_rect()));
    ui.spacing_mut().scroll.bar_outer_margin = 3.0;
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("properties", &tab.project))
        // Clear of the card's round corners.
        .scroll_bar_rect(body.shrink2(vec2(0.0, 10.0)))
        .auto_shrink([false, false]);
    if is_new(&ui, tab, id) {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    let scrolled = scroll.show(&mut ui, |ui| {
        // Everything below is placed from the top left corner of the card, as in the design.
        let card = ui.max_rect().min - vec2(0.0, HEADER);
        let open = head::show(ui, card, tab, id, &sheet, shell, actions);
        let bottom = view::show(ui, card, tab, &sheet, actions);
        let content = Rect::from_min_max(ui.max_rect().min, pos2(card.x + body.width(), bottom));
        ui.allocate_rect(content, egui::Sense::hover());
        open
    });
    if let Some(component) = scrolled.inner {
        shell.tabs[index].reveal(&component);
    }
}

fn header(ui: &Ui, card: Rect, hidden: &mut bool) {
    let painter = ui.painter();
    let at =
        |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(card.min + vec2(x, y), vec2(w, h));
    let title = bold(theme::LARGE, theme::INK);
    label(
        painter,
        at(17.0, 16.0, 133.0, 22.0),
        Align::Min,
        "Inspect",
        &title,
    );
    let note = regular(theme::SMALL, theme::MUTED);
    label(
        painter,
        at(158.0, 18.0, 75.0, 18.0),
        Align::Max,
        "Read only",
        &note,
    );
    let button = Rect::from_center_size(card.min + vec2(253.0, 27.0), vec2(28.0, 28.0));
    if icon_button(ui, button, Icon::DockToLeft, 18.0, "Hide inspector").clicked() {
        *hidden = true;
    }
    widgets::line(painter, card.min + vec2(0.0, HEADER - 1.0), card.width());
}

/// The button that brings the card back, where its corner was. It is all there is to say what
/// Cmd + C or the board's menu `copied`.
fn put_away(ui: &Ui, corner: Pos2, hidden: &mut bool, copied: Option<&str>) {
    let button = Rect::from_min_size(corner + vec2(-18.0 - 40.0, 20.0), vec2(40.0, 40.0));
    widgets::card(ui.painter(), button);
    let inner = button.shrink(6.0);
    if icon_button(ui, inner, Icon::DockToLeft, 18.0, "Show inspector").clicked() {
        *hidden = false;
    }
    if let Some(copied) = copied {
        let note = Rect::from_min_max(button.min - vec2(108.0, 0.0), button.left_bottom());
        let note = note.translate(vec2(-8.0, 0.0));
        widgets::card(ui.painter(), note);
        let style = bold(theme::SMALL, theme::ACCENT);
        label(ui.painter(), note, Align::Center, copied, &style);
    }
}

fn nothing_selected(ui: &Ui, card: Rect) {
    let painter = ui.painter();
    // 150 pt of content, a little under the middle of the card.
    let top = (card.center().y - 57.0).round();
    let left = card.left() + LEFT;
    let art = pos2(left + 81.0, top);
    let frame = |x: f32, y: f32| Rect::from_min_size(art + vec2(x, y), vec2(52.0, 38.0));
    let outline = |width: f32, color: [u8; 3]| {
        Stroke::new(width, Color32::from_rgb(color[0], color[1], color[2]))
    };
    let back = outline(1.0, [0xbc, 0xd3, 0xff]);
    painter.rect(
        frame(10.0, 4.0),
        8.0,
        theme::ACCENT_SOFT,
        back,
        StrokeKind::Inside,
    );
    let shadow = Shadow {
        offset: [0, 3],
        blur: 8,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0x28, 0x66, 0xec, 0x1c),
    };
    painter.add(shadow.as_shape(frame(21.0, 14.0), 8));
    let front = outline(1.5, [0x90, 0xb3, 0xff]);
    painter.rect(
        frame(21.0, 14.0),
        8.0,
        theme::CARD,
        front,
        StrokeKind::Inside,
    );
    icon(
        painter,
        art + vec2(47.0, 33.0),
        Icon::Tag,
        24.0,
        theme::ACCENT,
    );
    let cursor = art + vec2(68.0, 50.0);
    for halo in [
        vec2(-2.0, 0.0),
        vec2(2.0, 0.0),
        vec2(0.0, 2.0),
        vec2(0.0, -2.0),
    ] {
        icon(painter, cursor + halo, Icon::Select, 28.0, theme::CARD);
    }
    icon(painter, cursor, Icon::Select, 28.0, theme::ACCENT);
    let line =
        |y: f32, height: f32| Rect::from_min_size(pos2(left, top + y), vec2(RIGHT - LEFT, height));
    let title = bold(theme::LARGE, theme::INK);
    label(
        painter,
        line(78.0, 22.0),
        Align::Center,
        "Nothing selected",
        &title,
    );
    let note = regular(theme::SMALL, theme::MUTED);
    for (y, text) in [
        (106.0, "Select a frame or layer on the canvas"),
        (126.0, "or in Layers to inspect its properties."),
    ] {
        label(painter, line(y, 20.0), Align::Center, text, &note);
    }
}

/// What a [`Sheet`] was made from: project, node, revision, and whether that has a scene.
type Source = (String, String, u64, bool);

/// The sheet of the selected node, made again only when its source changes.
fn sheet_of(ui: &Ui, tab: &Tab, id: &str) -> Option<Arc<Sheet>> {
    let document = tab.document()?;
    let frame = tab.selected_frame();
    let scene = frame.and_then(|frame| tab.model.frame(&frame.id));
    // An older one may have been computed under another theme.
    let scene = scene.filter(|scene| scene.revision == document.revision);
    let source: Source = (
        tab.project.clone(),
        id.into(),
        document.revision,
        scene.is_some(),
    );
    let slot = ui.scope_id().with("sheet");
    let kept: Option<Arc<(Source, Arc<Sheet>)>> = ui.data(|data| data.get_temp(slot));
    if let Some(kept) = kept.filter(|kept| kept.0 == source) {
        return Some(kept.1.clone());
    }
    let theme = |id: &str| {
        let node = scene.and_then(|scene| scene.node(id));
        let theme = node.map(|node| node.effective_theme.as_str());
        theme
            .unwrap_or_else(|| scope::theme(document, id))
            .to_owned()
    };
    let sheet = Arc::new(sheet::sheet(document, id, &theme)?);
    ui.data_mut(|data| data.insert_temp(slot, Arc::new((source, sheet.clone()))));
    Some(sheet)
}

/// Another node than the tab showed before.
fn is_new(ui: &Ui, tab: &Tab, id: &str) -> bool {
    let slot = ui.scope_id().with(("selection", &tab.project));
    ui.data_mut(|data| {
        let before: Option<String> = data.get_temp(slot);
        let new = before.as_deref() != Some(id);
        if new {
            data.insert_temp(slot, id.to_owned());
        }
        new
    })
}

/// How long a control says that it copied something.
const COPIED: f64 = 1.6;

fn copy(ui: &Ui, control: Id, text: String, actions: &mut Vec<Action>) {
    actions.push(Action::Copy(text));
    let now = ui.input(|input| input.time);
    ui.data_mut(|data| data.insert_temp(control.with("copied"), now));
}

/// Long ago for a control that never did.
fn copied_at(ui: &Ui, control: Id) -> f64 {
    let at: Option<f64> = ui.data(|data| data.get_temp(control.with("copied")));
    at.unwrap_or(f64::NEG_INFINITY)
}

fn just_copied(ui: &Ui, control: Id) -> bool {
    let left = copied_at(ui, control) + COPIED - ui.input(|input| input.time);
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left));
    }
    left > 0.0
}

#[cfg(test)]
mod tests;
