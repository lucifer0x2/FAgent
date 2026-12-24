//! The top of the inspector: what the node is, its ID, its link and its image files.
use super::{copy, just_copied, link, sheet::Sheet, LEFT, RIGHT};
use crate::{
    tab::Tab,
    ui::{
        icons::Icon,
        theme,
        widgets::{bold, hit, icon, label, regular, width},
        Action, Export, ExportFormat, Pick, Shell,
    },
};
use egui::{pos2, vec2, Align, Pos2, Rect, Role, Ui};

const NO_LINK: &str = "Links need a server: turn on MCP in Settings, or connect to one";

pub(super) fn show(
    ui: &mut Ui,
    card: Pos2,
    tab: &Tab,
    id: &str,
    sheet: &Sheet,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(card + vec2(x, y), vec2(w, h));
    let painter = ui.painter();
    let tile = at(16.0, 68.0, 38.0, 38.0);
    painter.rect_filled(tile, 10.0, theme::ACCENT_SOFT);
    let kind = tab.document().and_then(|document| document.node(id));
    let glyph = kind.map_or(Icon::Tag, |node| glyph(&node.kind));
    icon(painter, tile.center(), glyph, 20.0, theme::ACCENT);
    let lines = [
        (
            "name",
            at(65.0, 66.0, 199.0, 20.0),
            &sheet.name,
            bold(15.0, theme::INK),
        ),
        (
            "kind",
            at(65.0, 89.0, 199.0, 18.0),
            &sheet.kind,
            regular(13.0, theme::MUTED),
        ),
    ];
    for (salt, rect, text, style) in lines {
        label(painter, rect, Align::Min, text, &style);
        let cut = width(painter, text, &style) > rect.width();
        super::view::describe(ui, rect, salt, text, cut.then_some(text.as_str()));
    }
    node_id(ui, card, id, actions);

    let origin = link::origin(shell.running, shell.status, shell.settings);
    let copied = ui.scope_id().with(("link", id));
    let done = just_copied(ui, copied);
    let button = Pill {
        text: if done { "Copied" } else { "Copy link" },
        name: "Copy link",
        // The app's own listener serves agents, not web pages.
        tip: match shell.status.listener {
            Some(_) => "Copy a link that names this element, for your AI chat",
            None => "Copy a link that opens this element in the web viewer",
        },
        disabled: origin.is_none().then_some(NO_LINK),
        glyph: Icon::Link,
        size: 16.0,
        gap: 5.0,
        room: 56.0,
        soft: true,
        busy: false,
    };
    let pressed = button.clicked(ui, at(16.0, 145.0, 104.0, 32.0));
    if let Some(origin) = origin.filter(|_| pressed) {
        let place = tab.document().and_then(|document| document.locate(id));
        let (page, frame) = place.map_or(("", ""), |(page, frame)| (&page.id, &frame.id));
        let link = link::node_link(origin, &tab.project, page, frame, id);
        copy(ui, copied, link, actions);
    }

    let running = shell.state.exporting.as_ref();
    for (x, format, name) in [
        (128.0, ExportFormat::Png, "Export PNG"),
        (200.0, ExportFormat::Svg, "Export SVG"),
    ] {
        let button = Pill {
            text: format.name(),
            name,
            tip: name,
            disabled: running.map(|_| "An export is running…"),
            glyph: Icon::Download,
            size: 14.0,
            gap: 2.0,
            room: 28.0,
            soft: false,
            busy: running.is_some_and(|export| export.format == format),
        };
        if button.clicked(ui, at(x, 145.0, 64.0, 32.0)) {
            actions.push(Action::Pick(Pick::Export(Export {
                project: tab.project.clone(),
                node: id.to_owned(),
                revision: tab.document().map_or(0, |document| document.revision),
                format,
                file_name: link::file_name(&sheet.name, id, format),
            })));
        }
    }
}

/// The icon the layers card gives the same node.
fn glyph(kind: &str) -> Icon {
    match kind {
        "frame" | "group" | "page" => Icon::Tag,
        "text" => Icon::Title,
        "instance" => Icon::GridView,
        _ => Icon::CropSquare,
    }
}

/// The ID, cut in the middle: the start names the instance, the end the node inside it.
fn node_id(ui: &Ui, card: Pos2, id: &str, actions: &mut Vec<Action>) {
    let row = Rect::from_min_max(card + vec2(LEFT, 116.0), card + vec2(RIGHT, 135.0));
    let painter = ui.painter();
    label(painter, row, Align::Min, "ID", &regular(14.0, theme::MUTED));
    let style = bold(14.0, theme::INK);
    let copied = ui.scope_id().with(("id", id));
    let shown = if just_copied(ui, copied) {
        "Copied".to_owned()
    } else {
        cut_middle(id, |text| width(painter, text, &style) <= 198.0)
    };
    let left = row.right() - width(painter, &shown, &style);
    let area = Rect::from_min_max(pos2(left - 6.0, row.top() - 3.0), row.max + vec2(6.0, 3.0));
    let response = hit(ui, area, "id", Role::Button, &format!("Copy ID {id}"));
    if response.hovered() {
        painter.rect_filled(area, 6.0, theme::TAB);
    }
    label(painter, row, Align::Max, &shown, &style);
    if response
        .on_hover_text(format!("{id}\nClick to copy"))
        .clicked()
    {
        copy(ui, copied, id.to_owned(), actions);
    }
}

/// `text`, or the most of its start and end around an ellipsis that `fits`.
fn cut_middle(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let keep = |count: usize| -> String {
        let (start, end) = (count.div_ceil(2), count / 2);
        let tail = &chars[chars.len() - end..];
        chars[..start].iter().chain(&['…']).chain(tail).collect()
    };
    let (mut low, mut high) = (0, chars.len());
    while high - low > 1 {
        let middle = (low + high) / 2;
        if fits(&keep(middle)) {
            low = middle;
        } else {
            high = middle;
        }
    }
    keep(low)
}

/// One of the three buttons: an icon and a word on a tinted surface.
struct Pill<'a> {
    text: &'a str,
    /// What a screen reader says.
    name: &'a str,
    tip: &'a str,
    /// Why the button cannot be used now.
    disabled: Option<&'a str>,
    glyph: Icon,
    size: f32,
    gap: f32,
    /// Room for the text, which is centered in it: the icon stays where it is.
    room: f32,
    soft: bool,
    /// Turns the icon into a spinner.
    busy: bool,
}

impl Pill<'_> {
    fn clicked(self, ui: &mut Ui, rect: Rect) -> bool {
        let enabled = self.disabled.is_none();
        let paint = |ui: &mut Ui| {
            let response = hit(ui, rect, self.name, Role::Button, self.name);
            let (fill, ink, tint) = if self.soft {
                (theme::ACCENT_SOFT, theme::ACCENT, theme::ACCENT)
            } else {
                (theme::QUIET, theme::INK, theme::MUTED)
            };
            let fill = if response.hovered() && enabled {
                fill.lerp_to_gamma(theme::INK, 0.06)
            } else {
                fill
            };
            let painter = ui.painter();
            painter.rect_filled(rect, 7.0, fill);
            let style = bold(13.0, ink);
            let left = rect.center().x - (self.size + self.gap + self.room) / 2.0;
            let center = pos2(left + self.size / 2.0, rect.center().y);
            if self.busy {
                let spot = Rect::from_center_size(center, vec2(12.0, 12.0));
                egui::Spinner::new().color(theme::ACCENT).paint_at(ui, spot);
            } else {
                icon(painter, center, self.glyph, self.size, tint);
            }
            let text = pos2(left + self.size + self.gap, rect.top());
            let text = Rect::from_min_size(text, vec2(self.room, rect.height()));
            label(painter, text, Align::Center, self.text, &style);
            response
        };
        // The one at work keeps its colors, so that it differs from one that cannot be used.
        let response = ui.add_enabled_ui(enabled || self.busy, paint).inner;
        let tip = self.disabled.unwrap_or(self.tip);
        let response = response.on_hover_text(tip).on_disabled_hover_text(tip);
        enabled && response.clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::cut_middle;

    #[test]
    fn a_long_id_keeps_its_start_and_its_end() {
        let cut = |text: &str, most: usize| cut_middle(text, |text| text.chars().count() <= most);
        assert_eq!(cut("card/title", 10), "card/title");
        assert_eq!(cut("card-12/button/label", 10), "card-…abel");
        assert_eq!(cut("ééééééé", 4), "éé…é");
    }
}
