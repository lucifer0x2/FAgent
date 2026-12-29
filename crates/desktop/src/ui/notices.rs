//! Messages over the page, newest last, shown until dismissed.
use super::{
    icons::Icon,
    press::Change,
    theme,
    widgets::{self, icon_button, regular},
    UiState,
};
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, CornerRadius, Pos2, Rect, StrokeKind, Ui,
};

const WIDTH: f32 = 520.0;
/// The newest ones; a line tells how many older ones wait below them.
const SHOWN: usize = 4;
const LINE: f32 = 28.0;

pub(super) fn show(ui: &mut Ui, page: Rect, state: &mut UiState) {
    let side = WIDTH.min(page.width() - 32.0);
    let mut top = page.top() + 16.0;
    let mut dismissed = None;
    let older = state.notices.len().saturating_sub(SHOWN);
    for (index, notice) in state.notices.iter().skip(older).enumerate() {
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
            let close = icon_button(ui, close, Icon::Close, 16.0, "Dismiss");
            // Another message comes to where this one was, and nobody has read it yet.
            if state.dismissed.clicked(ui, &close) {
                dismissed = Some(older + index);
            }
        });
        top = card.bottom() + 10.0;
    }
    if older > 0 {
        waiting(ui, pos2(page.center().x, top), older);
    }
    if let Some(index) = dismissed {
        state.notices.remove(index);
        state.dismissed = Change::now(ui);
    }
}

/// "2 older messages", centered below the last one.
fn waiting(ui: &Ui, top: Pos2, count: usize) {
    let noun = if count == 1 { "message" } else { "messages" };
    let text = format!("{count} older {noun}");
    let style = regular(theme::SMALL, theme::MUTED);
    let side = (widgets::width(ui.painter(), &text, &style) + 24.0).ceil();
    let left = (top.x - side / 2.0).round();
    let line = Rect::from_min_size(pos2(left, top.y), vec2(side, LINE));
    ui.interact(line, ui.scope_id().with("older"), egui::Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
    let outline = theme::card_outline();
    ui.painter()
        .rect(line, LINE / 2.0, theme::CARD, outline, StrokeKind::Outside);
    widgets::label(ui.painter(), line, Align::Center, &text, &style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput};

    struct Window {
        context: Context,
        state: UiState,
        named: Vec<(String, Rect)>,
        time: f64,
    }

    impl Window {
        /// With so many messages, "message 1" the oldest.
        fn open(count: usize) -> Self {
            let context = Context::default();
            crate::ui::install(&context);
            context.enable_accesskit();
            let mut window = Self {
                context,
                state: UiState::default(),
                named: Vec::new(),
                time: 0.0,
            };
            let notices = (1..=count).map(|number| format!("message {number}"));
            window.state.notices = notices.collect();
            window.pass(Vec::new());
            window.pass(Vec::new());
            window
        }

        fn pass(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let page = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
            let input = RawInput {
                screen_rect: Some(page),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let mut output = self
                .context
                .run_ui(input, |ui| show(ui, page, &mut self.state));
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            let named = tree.nodes.iter().filter_map(|(_, node)| {
                let at = node.bounds()?;
                let [x0, y0, x1, y1] = [at.x0, at.y0, at.x1, at.y1].map(|side| side as f32);
                let rect = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
                Some((node.label().or(node.value())?.to_owned(), rect))
            });
            self.named = named.collect();
        }

        /// What the messages say, from top to bottom.
        fn shown(&self) -> Vec<&str> {
            let mut shown: Vec<_> = self.named.iter().collect();
            shown.retain(|(name, _)| name.contains("message"));
            shown.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
            shown.into_iter().map(|(name, _)| name.as_str()).collect()
        }

        /// Clicks on the × of a message, as fast as those of a double click.
        fn dismiss(&mut self, message: &str, clicks: usize) {
            self.time += 1.0;
            let card = self.named.iter().find(|(name, _)| name == message);
            let card = card.expect("the message is shown").1;
            let pos = pos2(card.right() - 24.0, card.center().y);
            self.pass(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false].repeat(clicks) {
                self.pass(vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
                self.pass(Vec::new());
            }
        }
    }

    #[test]
    fn the_newest_messages_are_shown_and_a_line_counts_the_others() {
        let four = ["message 1", "message 2", "message 3", "message 4"];
        assert_eq!(Window::open(4).shown(), four);
        let window = Window::open(5);
        let five = ["message 2", "message 3", "message 4", "message 5"];
        assert_eq!(window.shown()[..4], five);
        assert_eq!(window.shown()[4..], ["1 older message"]);

        let mut window = Window::open(7);
        assert_eq!(window.shown().last(), Some(&"3 older messages"));
        window.dismiss("message 7", 1);
        let next = ["message 3", "message 4", "message 5", "message 6"];
        assert_eq!(window.shown()[..4], next);
        assert_eq!(window.shown()[4..], ["2 older messages"]);
    }

    #[test]
    fn a_double_click_dismisses_one_message() {
        for (count, message) in [(3, "message 1"), (6, "message 6"), (6, "message 4")] {
            let mut window = Window::open(count);
            window.dismiss(message, 2);
            assert_eq!(window.state.notices.len(), count - 1, "{message}");
            assert!(!window.state.notices.iter().any(|notice| notice == message));
            let next = window.shown()[0].to_owned();
            window.dismiss(&next, 1);
            assert_eq!(
                window.state.notices.len(),
                count - 2,
                "a click later counts"
            );
        }
    }

    #[test]
    fn a_held_key_dismisses_one_message() {
        let mut window = Window::open(3);
        let key = |key, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // To the first message, and on to its button.
        for _ in 0..2 {
            window.pass(vec![key(Key::Tab, true)]);
            window.pass(vec![key(Key::Tab, false)]);
        }
        for _ in 0..4 {
            window.pass(vec![key(Key::Enter, true)]);
        }
        assert_eq!(window.state.notices, ["message 2", "message 3"]);
    }
}
