//! Messages over the page, newest last, shown until dismissed.
use super::{
    icons::Icon,
    press::Change,
    theme,
    widgets::{self, bold, icon_button, regular, Button, Look},
    Action, UiState,
};
use crate::session::SavedTab;
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, CornerRadius, Pos2, Rect, StrokeKind, Ui,
};

const WIDTH: f32 = 520.0;
/// The newest ones; a line tells how many older ones wait below them.
const SHOWN: usize = 4;
const LINE: f32 = 28.0;
const OFFER: f32 = 30.0;

/// One message.
#[derive(Debug, Clone)]
pub struct Notice {
    pub text: String,
    /// The project it is about, whose tab takes it along when it closes.
    pub project: Option<String>,
    pub offer: Option<Offer>,
}

/// What a message lets the user do about it.
#[derive(Debug, Clone, PartialEq)]
pub enum Offer {
    /// Goes to a node of the project.
    Show { node: String },
    /// Opens the project, which leaves the message without a reason.
    Open { tab: SavedTab },
}

impl Offer {
    fn label(&self) -> &'static str {
        match self {
            Self::Show { .. } => "Show node",
            Self::Open { .. } => "Open",
        }
    }
}

impl Notice {
    fn action(&self) -> Option<Action> {
        Some(match self.offer.clone()? {
            Offer::Show { node } => Action::Show {
                project: self.project.clone()?,
                node,
            },
            Offer::Open { tab } => Action::Reopen(tab),
        })
    }
}

impl<T: Into<String>> From<T> for Notice {
    fn from(text: T) -> Self {
        Self {
            text: text.into(),
            project: None,
            offer: None,
        }
    }
}

/// By its words.
impl<T: AsRef<str>> PartialEq<T> for Notice {
    fn eq(&self, text: &T) -> bool {
        self.text == text.as_ref()
    }
}

pub(super) fn show(ui: &mut Ui, page: Rect, state: &mut UiState, actions: &mut Vec<Action>) {
    let side = WIDTH.min(page.width() - 32.0);
    let mut top = page.top() + 16.0;
    let (mut dismissed, mut is_taken) = (None, false);
    let older = state.notices.len().saturating_sub(SHOWN);
    for (index, notice) in state.notices.iter().skip(older).enumerate() {
        let mut job = LayoutJob::single_section(
            notice.text.clone(),
            regular(theme::TEXT, theme::INK).format(),
        );
        let offer = notice.offer.as_ref().map(|offer| {
            let label = offer.label();
            let style = bold(theme::TEXT, theme::ACCENT);
            let width = (widgets::width(ui.painter(), label, &style) + 24.0).ceil();
            (label, width)
        });
        let room = offer.map_or(0.0, |(_, width)| width + 12.0);
        job.wrap = TextWrapping {
            max_width: side - 72.0 - room,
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
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &notice.text));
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
            if let Some((label, width)) = offer {
                let at = pos2(close.left() - 10.0 - width, card.center().y - OFFER / 2.0);
                let button = Rect::from_min_size(at, vec2(width, OFFER));
                let button = Button::new(label, Look::Soft).show(ui, button);
                if state.dismissed.clicked(ui, &button) {
                    actions.extend(notice.action());
                    is_taken = matches!(notice.offer, Some(Offer::Open { .. }));
                }
            }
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
        let notice = state.notices.remove(index);
        if let Some(Offer::Open { tab }) = notice.offer {
            actions.push(Action::Decline(tab.project));
        }
    }
    // The message of an offer that is taken goes as well, once the project is opened.
    if dismissed.is_some() || is_taken {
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
        actions: Vec<Action>,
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
                actions: Vec::new(),
                time: 0.0,
            };
            let notices = (1..=count).map(|number| format!("message {number}").into());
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
            let mut output = self.context.run_ui(input, |ui| {
                show(ui, page, &mut self.state, &mut self.actions);
            });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            // As the core opens a project.
            for action in &self.actions {
                if let Action::Reopen(tab) = action {
                    let project = Some(&tab.project);
                    let notices = &mut self.state.notices;
                    notices.retain(|notice| notice.project.as_ref() != project);
                }
            }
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

        fn at(&self, name: &str) -> Rect {
            let mut named = self.named.iter();
            named.find(|(is, _)| is == name).expect("it is shown").1
        }

        /// Clicks on the × of a message, as fast as those of a double click.
        fn dismiss(&mut self, message: &str, clicks: usize) {
            let card = self.at(message);
            self.click(pos2(card.right() - 24.0, card.center().y), clicks);
        }

        fn click(&mut self, pos: Pos2, clicks: usize) {
            self.time += 1.0;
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
            assert!(!window.state.notices.iter().any(|notice| *notice == message));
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
    fn a_message_about_a_node_goes_to_it_and_stays() {
        let mut window = Window::open(1);
        let text = "Damaged data: ".to_owned() + &"a long reason ".repeat(20);
        window.state.notices.push(Notice {
            text: text.clone(),
            project: Some("p".into()),
            offer: Some(Offer::Show { node: "n".into() }),
        });
        window.pass(Vec::new());
        let (card, button) = (window.at(&text), window.at("Show node"));
        assert!(card.contains_rect(button));
        window.click(button.center(), 1);
        let [Action::Show { project, node }] = &window.actions[..] else {
            panic!("the click asks for nothing");
        };
        assert_eq!((project.as_str(), node.as_str()), ("p", "n"));
        assert_eq!(window.state.notices.len(), 2);
        window.dismiss(&text, 1);
        assert_eq!(window.state.notices, ["message 1"]);
    }

    /// With an offer for each of these projects, the first one on top.
    fn offers(projects: &[&str]) -> Window {
        let mut window = Window::open(0);
        let offer = |project: &&str| Notice {
            text: format!("message {project}"),
            project: Some((*project).to_owned()),
            offer: Some(Offer::Open {
                tab: SavedTab {
                    project: (*project).to_owned(),
                    name: (*project).to_owned(),
                    page: String::new(),
                    camera: None,
                    selection: None,
                },
            }),
        };
        window.state.notices = projects.iter().map(offer).collect();
        window.pass(Vec::new());
        window.pass(Vec::new());
        window
    }

    #[test]
    fn a_double_click_takes_one_offer() {
        let mut window = offers(&["a", "b", "c"]);
        let top = |window: &Window| {
            let card = window.at(window.shown()[0]);
            let buttons = window.named.iter().filter(|(name, _)| name == "Open");
            let mut buttons = buttons.map(|(_, button)| *button);
            let button = buttons.find(|button| card.contains_rect(*button));
            button.unwrap().center()
        };
        let opened = |window: &Window| -> Vec<String> {
            let actions = window.actions.iter();
            let opened = actions.filter_map(|action| match action {
                Action::Reopen(tab) => Some(tab.project.clone()),
                _ => None,
            });
            opened.collect()
        };
        let at = top(&window);
        window.click(at, 2);
        assert_eq!(opened(&window), ["a"]);
        assert_eq!(window.state.notices, ["message b", "message c"]);
        assert_eq!(top(&window), at, "the next one is under the pointer");
        window.click(at, 1);
        assert_eq!(opened(&window), ["a", "b"], "a click later counts");
    }

    #[test]
    fn an_offer_that_is_dismissed_is_declined() {
        let mut window = offers(&["a", "b"]);
        window.state.notices.push("another message".into());
        window.pass(Vec::new());
        window.dismiss("message b", 1);
        window.dismiss("another message", 1);
        let [Action::Decline(project)] = &window.actions[..] else {
            panic!("one offer is declined");
        };
        assert_eq!(project, "b");
        assert_eq!(window.state.notices, ["message a"]);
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
