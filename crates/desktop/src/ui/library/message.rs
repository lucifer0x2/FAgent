//! Cards in the middle of the page: what to do at the first launch, and why there is nothing
//! to show.
use super::{art, illustration};
use crate::{
    service::ApplyError,
    ui::{
        icons::Icon,
        theme,
        widgets::{self, Button, Look},
        Action, Problem, Section, Shell,
    },
};
use egui::{
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align, Color32, Galley, Painter, Pos2, Rect, Role, Sense, Shadow, Stroke, Ui, WidgetInfo,
};
use fagent_server::embed::PortStatus;
use std::sync::Arc;

/// Text of the steps and explanations.
const TEXT: Color32 = art::rgb(0x404957);
const WIDTH: f32 = 512.0;

/// No projects yet, in a database of this app.
pub fn welcome(ui: &mut Ui, page: Rect, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    let rect = centered(page, 466.0);
    widgets::card(ui.painter(), rect);
    let place = |place| art::at(rect.min, place);
    illustration::folder(ui.painter(), rect.min + vec2(126.0, 25.0));
    let title = place([20.0, 185.0, 472.0, 38.0]);
    let style = widgets::bold(29.0, theme::INK).spacing(-0.6);
    widgets::label(
        ui.painter(),
        title,
        Align::Center,
        "No projects yet",
        &style,
    );
    say(ui, title, "No projects yet");
    let url = shell.status.mcp_url();
    for (index, text) in [
        "Turn on the MCP server in Settings.",
        "Connect your agent using the MCP URL.",
        "Ask your agent to create a project.",
    ]
    .into_iter()
    .enumerate()
    {
        let row = place([95.0, 245.0 + 40.0 * index as f32, 360.0, 24.0]);
        step(ui, row, index + 1, text, index == 0 && url.is_some());
    }
    let button = place([170.0, 384.0, 172.0, 44.0]);
    let Some(url) = url else {
        if main_button(ui, button, Icon::Settings, "Open settings", None).clicked() {
            actions.push(Action::Settings(Section::Mcp));
        }
        return;
    };
    let copied = ui.scope_id().with("copied");
    let now = ui.input(|input| input.time);
    let until: Option<f64> = ui.data(|data| data.get_temp(copied));
    let text = match until.filter(|until| now < *until) {
        Some(until) => {
            let left = std::time::Duration::from_secs_f64(until - now);
            ui.ctx().request_repaint_after(left);
            "Copied"
        }
        None => "Copy MCP URL",
    };
    let response = main_button(ui, button, Icon::ContentCopy, text, Some("copy-mcp-url"));
    if response.on_hover_text(url).clicked() {
        ui.data_mut(|data| data.insert_temp(copied, now + 2.0));
        actions.push(Action::CopyMcpUrl);
    }
}

fn step(ui: &Ui, row: Rect, number: usize, text: &str, done: bool) {
    let painter = ui.painter();
    let center = row.min + vec2(12.0, 12.0);
    if done {
        painter.circle_filled(center, 12.0, theme::OK_SOFT);
        check(painter, center);
    } else {
        painter.circle_filled(center, 12.0, theme::ACCENT_SOFT);
        let disc = Rect::from_center_size(center, vec2(24.0, 24.0));
        let style = widgets::bold(theme::SMALL, theme::ACCENT);
        widgets::label(painter, disc, Align::Center, &number.to_string(), &style);
    }
    let color = if done { theme::FAINT } else { TEXT };
    let line = Rect::from_min_max(row.min + vec2(36.0, 0.0), row.max);
    let style = widgets::regular(theme::LARGE, color);
    widgets::label(painter, line, Align::Min, text, &style);
    let state = if done { "Done: " } else { "" };
    say(ui, line, &format!("{state}{text}"));
}

fn check(painter: &Painter, center: Pos2) {
    let points = [vec2(-4.5, 0.2), vec2(-1.4, 3.3), vec2(4.6, -3.2)];
    let points = points.map(|offset| center + offset).to_vec();
    painter.line(points, Stroke::new(2.0, theme::OK));
}

/// The blue button with an icon. `id` as in [`Button`].
fn main_button(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    text: &str,
    id: Option<&'static str>,
) -> egui::Response {
    let shadow = Shadow {
        offset: [0, 2],
        blur: 6,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0x1b, 0x62, 0xdb, 0x23),
    };
    ui.painter().add(shadow.as_shape(rect, 10));
    let button = Button {
        icon: Some((icon, 20.0)),
        gap: 9.0,
        size: theme::LARGE,
        radius: 10.0,
        id,
        ..Button::new(text, Look::Primary)
    };
    button.show(ui, rect)
}

/// Why there is nothing to show, and what can be done.
struct Notice<'a> {
    icon: Icon,
    /// Something failed.
    failed: bool,
    title: &'a str,
    /// A path or address under the title, cut in front when it is long.
    subject: Option<String>,
    text: &'a str,
    /// Rows of buttons; the first one is the main action.
    buttons: Vec<Vec<(String, Action)>>,
}

const PAD: f32 = 32.0;
const HALO: f32 = 64.0;
const BUTTON: f32 = 40.0;
const BUTTON_GAP: f32 = 10.0;

impl Notice<'_> {
    fn show(self, ui: &mut Ui, page: Rect, actions: &mut Vec<Action>) {
        let inner = WIDTH - 2.0 * PAD;
        let title = wrapped(
            ui.painter(),
            self.title,
            &widgets::bold(22.0, theme::INK).spacing(-0.4),
            inner,
            3,
        );
        let text = wrapped(
            ui.painter(),
            self.text,
            &widgets::regular(theme::LARGE, TEXT),
            400.0,
            6,
        );
        let subject = if self.subject.is_some() { 30.0 } else { 0.0 };
        let rows = self.buttons.len() as f32;
        let height = PAD
            + HALO
            + 18.0
            + title.size().y
            + subject
            + 10.0
            + text.size().y
            + 24.0
            + rows * BUTTON
            + (rows - 1.0).max(0.0) * BUTTON_GAP
            + PAD;
        let rect = centered(page, height.round());
        widgets::card(ui.painter(), rect);
        let (surface, glyph) = if self.failed {
            (theme::DANGER_SOFT, theme::DANGER)
        } else {
            (theme::ACCENT_SOFT, theme::ACCENT)
        };
        let middle = rect.center().x;
        let mut y = rect.top() + PAD;
        let halo = pos2(middle, y + HALO / 2.0);
        ui.painter().circle_filled(halo, HALO / 2.0, surface);
        widgets::icon(ui.painter(), halo, self.icon, 30.0, glyph);
        y += HALO + 18.0;
        y = paragraph(ui, pos2(middle, y), title, self.title);
        if let Some(subject) = &self.subject {
            let line = Rect::from_min_size(pos2(rect.left() + PAD, y + 8.0), vec2(inner, 22.0));
            let style = widgets::regular(theme::TEXT, theme::MUTED);
            let shown = tail(ui.painter(), subject, &style, inner);
            widgets::label(ui.painter(), line, Align::Center, &shown, &style);
            say(ui, line, subject);
            y += 30.0;
        }
        y = paragraph(ui, pos2(middle, y + 10.0), text, self.text) + 24.0;
        let mut look = Look::Primary;
        for row in self.buttons {
            let count = row.len() as f32;
            // Text on a button of a row has the same room.
            let width = ((inner - (count - 1.0) * BUTTON_GAP) / count).min(260.0);
            let whole = count * width + (count - 1.0) * BUTTON_GAP;
            let mut x = middle - whole / 2.0;
            for (text, action) in row {
                let button = Rect::from_min_size(pos2(x, y), vec2(width, BUTTON));
                let button_look = std::mem::replace(&mut look, Look::Outlined);
                let button_style = Button {
                    size: theme::LARGE,
                    radius: 10.0,
                    ..Button::new(&text, button_look)
                };
                if button_style.show(ui, button).clicked() {
                    actions.push(action);
                }
                x += width + BUTTON_GAP;
            }
            y += BUTTON + BUTTON_GAP;
        }
    }
}

/// Nothing runs: the data root is locked, the database or server does not answer.
pub fn blocked(ui: &mut Ui, page: Rect, problem: &Problem, actions: &mut Vec<Action>) {
    let message = match problem {
        Problem::Apply(error) => error.to_string(),
        Problem::Rejected(message) => message.clone(),
    };
    let again = || ("Try again".to_owned(), Action::Retry);
    let another = |text: &str, section| (text.to_owned(), Action::Settings(section));
    let database = || another("Choose another database", Section::Database);
    let connect = |port: &u16| {
        let text = format!("Connect to 127.0.0.1:{port}");
        vec![(text, Action::ConnectTo(*port))]
    };
    let notice = match problem {
        Problem::Apply(ApplyError::Locked { root, servers }) => {
            let mut buttons: Vec<_> = servers.iter().map(connect).collect();
            buttons.push(if servers.is_empty() {
                vec![again(), database()]
            } else {
                vec![database(), again()]
            });
            Notice {
                icon: Icon::Database,
                failed: true,
                title: &message,
                subject: Some(root.display().to_string()),
                text: if servers.is_empty() {
                    "Only one process can open a SQLite data root. Stop the server that has it, \
                     or choose another data root."
                } else {
                    "Only one process can open a SQLite data root. Connect to the server that \
                     has it, stop that server, or choose another data root."
                },
                buttons,
            }
        }
        Problem::Apply(ApplyError::External(_)) => Notice {
            icon: Icon::Link,
            failed: true,
            title: "The server could not be reached",
            subject: None,
            text: &message,
            buttons: vec![vec![again(), another("Open settings", Section::Connection)]],
        },
        Problem::Apply(ApplyError::Database(_)) => Notice {
            icon: Icon::Database,
            failed: true,
            title: "The database could not be opened",
            subject: None,
            text: &message,
            buttons: vec![vec![again(), database()]],
        },
        Problem::Apply(ApplyError::Port {
            port,
            status: PortStatus::InUse { fagent: Some(_) },
        }) => Notice {
            icon: Icon::Bolt,
            failed: true,
            title: &message,
            subject: None,
            text: "Another FAgent server already runs there. Connect to it, or choose another \
                   port for the MCP server of this app.",
            buttons: vec![
                connect(port),
                vec![another("Choose another port", Section::Mcp), again()],
            ],
        },
        Problem::Apply(ApplyError::Port { .. } | ApplyError::NotSaved(_))
        | Problem::Rejected(_) => Notice {
            icon: Icon::Settings,
            failed: true,
            title: "FAgent could not start",
            subject: None,
            text: &message,
            buttons: vec![vec![again(), another("Open settings", Section::Connection)]],
        },
    };
    notice.show(ui, page, actions);
}

/// The project list could not be read.
pub fn failed(ui: &mut Ui, page: Rect, error: &str, actions: &mut Vec<Action>) {
    let notice = Notice {
        icon: Icon::GridView,
        failed: true,
        title: "The projects could not be read",
        subject: None,
        text: error,
        buttons: vec![vec![
            ("Try again".into(), Action::Retry),
            (
                "Open settings".into(),
                Action::Settings(Section::Connection),
            ),
        ]],
    };
    notice.show(ui, page, actions);
}

/// Another server without projects: they cannot be created from here.
pub fn empty_server(ui: &mut Ui, page: Rect, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    let live = shell.status.live_updates;
    let notice = Notice {
        icon: Icon::GridView,
        failed: false,
        title: "No projects on this server",
        subject: Some(shell.settings.external_url.clone()).filter(|url| !url.is_empty()),
        text: if live {
            "It has no projects to show here. New ones appear as soon as an agent creates them."
        } else {
            "It has no projects to show here, and it sends no live updates: check again after \
             an agent has created one."
        },
        buttons: vec![vec![
            ("Check again".into(), Action::Retry),
            (
                "Open settings".into(),
                Action::Settings(Section::Connection),
            ),
        ]],
    };
    notice.show(ui, page, actions);
}

/// The search finds nothing. True when it should be cleared.
pub fn no_match(ui: &mut Ui, area: Rect, search: &str) -> bool {
    let painter = ui.painter().clone();
    let middle = area.center().x;
    let top = (area.top() + (area.height() - 210.0) * 0.4).max(area.top());
    let halo = pos2(middle, top + HALO / 2.0);
    painter.circle_filled(halo, HALO / 2.0, theme::ACCENT_SOFT);
    widgets::icon(&painter, halo, Icon::Search, 30.0, theme::ACCENT);
    let line = |y: f32, height: f32| {
        Rect::from_center_size(pos2(middle, top + y), vec2(area.width().min(560.0), height))
    };
    let title = format!("No project matches “{}”", search.trim());
    let style = widgets::bold(20.0, theme::INK).spacing(-0.4);
    widgets::label(&painter, line(98.0, 28.0), Align::Center, &title, &style);
    say(ui, line(98.0, 28.0), &title);
    let hint = "The search looks at names and slugs.";
    let style = widgets::regular(theme::LARGE, theme::MUTED);
    widgets::label(&painter, line(127.0, 22.0), Align::Center, hint, &style);
    let button = Rect::from_center_size(pos2(middle, top + 176.0), vec2(140.0, 38.0));
    Button {
        radius: 10.0,
        ..Button::new("Clear search", Look::Outlined)
    }
    .show(ui, button)
    .clicked()
}

fn centered(page: Rect, height: f32) -> Rect {
    let top = page.top() + ((page.height() - height) / 2.0).max(12.0);
    let left = page.center().x - WIDTH / 2.0;
    Rect::from_min_size(pos2(left.round(), top.round()), vec2(WIDTH, height))
}

/// Centered lines, at most `rows` of them.
fn wrapped(
    painter: &Painter,
    text: &str,
    style: &widgets::Type,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut format = style.format();
    format.line_height = Some(style.font().size * 1.45);
    let mut job = LayoutJob::single_section(text.into(), format);
    job.halign = Align::Center;
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: rows,
        ..TextWrapping::default()
    };
    painter.layout_job(job)
}

/// Paints centered text below `at`; returns where it ends.
fn paragraph(ui: &Ui, at: Pos2, galley: Arc<Galley>, text: &str) -> f32 {
    let size = galley.size();
    ui.painter().galley(at, galley, theme::INK);
    let rect = Rect::from_min_size(at - vec2(size.x / 2.0, 0.0), size);
    say(ui, rect, text);
    rect.bottom()
}

/// `text`, or its end after an ellipsis: the last folders tell more than the first.
fn tail(painter: &Painter, text: &str, style: &widgets::Type, room: f32) -> String {
    let mut shown = text.to_owned();
    let mut rest = text.chars();
    while widgets::width(painter, &shown, style) > room && rest.next().is_some() {
        shown = format!("…{}", rest.as_str());
    }
    shown
}

/// Painted text for screen readers.
fn say(ui: &Ui, rect: Rect, text: &str) {
    let id = ui.scope_id().with(("text", text));
    let response = ui.interact(rect, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{service::Status, settings::Settings, ui::UiState};
    use egui::{Context, Event, Key, Modifiers, RawInput};

    #[test]
    fn the_copy_button_keeps_the_focus_while_it_says_copied() {
        let context = Context::default();
        crate::ui::install(&context);
        let status = Status {
            listener: Some("http://127.0.0.1:4000".into()),
            ..Status::default()
        };
        let mut actions = Vec::new();
        let mut pass = |key: Key, pressed: bool| {
            let input = RawInput {
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..RawInput::default()
            };
            let mut output = context.run_ui(input, |ui| {
                let shell = Shell {
                    tabs: &mut [],
                    active: None,
                    projects: None,
                    opened: &Default::default(),
                    status: &status,
                    running: true,
                    problem: None,
                    settings: &Settings::default(),
                    agents: &crate::agents::Agents::unavailable(""),
                    memory: None,
                    state: &mut UiState::default(),
                };
                let page = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
                welcome(ui, page, &shell, &mut actions);
            });
            output.textures_delta.clear();
            context.memory(|memory| memory.focused())
        };
        pass(Key::Tab, true);
        let button = pass(Key::Tab, false);
        assert!(button.is_some());
        pass(Key::Space, true);
        for _ in 0..3 {
            assert_eq!(pass(Key::Space, false), button);
        }
        assert!(matches!(actions[..], [Action::CopyMcpUrl]));
    }
}
