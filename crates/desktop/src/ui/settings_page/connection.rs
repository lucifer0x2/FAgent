//! The "Connection mode" card: this app's own MCP server, or another FAgent server.
use super::{
    footer,
    form::{Section, SettingsForm, Tested},
    parts::{
        answer_row, control, field, field_label, row_icon, take_right, test_button, text, wrapped,
        Answer, Card, CONTROL, FIELD, GAP, INDENT, PAD, SMALL_BUTTON, WIDE_BUTTON,
    },
};
use crate::{
    backend::Command,
    settings::Mode,
    source::{is_exposed, parse_origin},
    ui::{
        icons::Icon,
        theme,
        widgets::{self, bold, regular, Field},
        Action, Shell,
    },
};
use egui::{pos2, vec2, Align, Color32, Pos2, Rect, Role, Ui};

/// Text and icon of a button that cannot be used.
const UNUSABLE: Color32 = Color32::from_rgb(0x81, 0x88, 0x95);
/// How long "Copied" stands on the button, in seconds.
const COPIED: f64 = 1.5;

pub fn show(
    ui: &mut Ui,
    at: Pos2,
    width: f32,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) -> Rect {
    let mut card = Card::new(ui, at, width);
    let modes = [Mode::Local, Mode::External];
    let selected = usize::from(form.settings.mode == Mode::External);
    if let Some(index) = card.choice(
        ui,
        Icon::Computer,
        "Connection mode",
        ["Local", "External server"],
        selected,
    ) {
        form.settings.mode = modes[index];
    }
    match form.settings.mode {
        Mode::Local => mcp(ui, &mut card, form, shell, actions),
        Mode::External => external(ui, &mut card, form, shell, actions),
    }
    card.end(ui)
}

fn mcp(
    ui: &mut Ui,
    card: &mut Card,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let row = card.inner(PAD, 80.0);
    if form.scroll == Some(Section::Mcp) {
        form.scroll = None;
        ui.scroll_to_rect(row, Some(Align::Min));
    }
    row_icon(ui, row, Icon::Bolt);
    let switch = pos2(row.right() - 38.0, row.center().y - 11.0);
    widgets::switch(ui, switch, &mut form.settings.mcp.enabled, "MCP server");
    let mut line = Rect::from_min_max(
        pos2(row.left() + INDENT - PAD, row.top() + 18.0),
        pos2(switch.x - GAP, row.top() + 40.0),
    );
    let title = bold(theme::LARGE, theme::INK);
    widgets::label(ui.painter(), line, Align::Min, "MCP server", &title);
    line = Rect::from_min_size(
        line.left_bottom() + vec2(0.0, 3.0),
        vec2(line.width(), 19.0),
    );
    let machine = if cfg!(target_os = "macos") {
        "this Mac"
    } else {
        "this computer"
    };
    let info = format!("Agents on {machine} can connect without running a separate server.");
    let style = regular(theme::TEXT, theme::MUTED);
    widgets::label(ui.painter(), line, Align::Min, &info, &style);

    let mut row = card.inner(INDENT, FIELD);
    let copy = control(take_right(&mut row, WIDE_BUTTON, 10.0));
    let test = control(take_right(&mut row, SMALL_BUTTON, GAP));
    let port = take_right(&mut row, 110.0, GAP);
    fixed_field(ui, row, "Host (fixed)", "127.0.0.1");
    if field(ui, port, "Port", &mut form.port, Field::default()).changed() {
        form.port_test = Tested::No;
    }
    if test_button(ui, test, "Test port", &form.port_test) {
        form.port_test = match form.port() {
            Ok(port) => {
                let (id, running) = Tested::start();
                actions.push(Action::Send(Command::TestPort { id, port }));
                running
            }
            Err(text) => Tested::Done { ok: false, text },
        };
    }
    copy_button(ui, copy, form, shell, actions);
    let holder = form.port().ok().filter(|_| form.port_test.held_by_fagent());
    if let Some(port) = answer_row(ui, card, &form.port_test, holder.as_slice()) {
        footer::connect(ui, form, port, shell, actions);
    }
    card.space(20.0);
}

/// A value nobody can edit.
fn fixed_field(ui: &Ui, row: Rect, name: &str, value: &str) {
    field_label(ui, row, name);
    let rect = control(row);
    ui.painter().rect_filled(rect, 8.0, theme::QUIET);
    let style = regular(theme::TEXT, theme::MUTED);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    widgets::label(ui.painter(), inner, Align::Min, value, &style);
}

/// Copies the address of the running MCP server, so it is off until the port on the page is
/// the one that runs.
fn copy_button(
    ui: &mut Ui,
    rect: Rect,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let running = form.port().is_ok_and(|port| {
        let origin = format!("http://127.0.0.1:{port}");
        shell.status.listener.as_ref() == Some(&origin)
    });
    let blocked = if !form.settings.mcp.enabled {
        Some("Turn the MCP server on first")
    } else if !running {
        Some("Apply the changes first; the MCP server does not run on this port yet")
    } else {
        None
    };
    let now = ui.input(|input| input.time);
    let copied = form.copied.is_some_and(|at| now - at < COPIED);
    let label = if copied { "Copied" } else { "Copy MCP URL" };
    ui.scope(|ui| {
        // The design draws the disabled button in its own colors.
        ui.visuals_mut().disabled_alpha = 1.0;
        ui.add_enabled_ui(blocked.is_none(), |ui| {
            let response = widgets::hit(ui, rect, "copy-mcp-url", Role::Button, "Copy MCP URL");
            let (fill, ink) = match blocked {
                Some(_) => (theme::QUIET, UNUSABLE),
                None if response.hovered() => {
                    let hovered = theme::ACCENT_SOFT.lerp_to_gamma(theme::INK, 0.06);
                    (hovered, theme::ACCENT)
                }
                None => (theme::ACCENT_SOFT, theme::ACCENT),
            };
            let painter = ui.painter();
            painter.rect_filled(rect, 9.0, fill);
            let icon = pos2(rect.left() + 21.0, rect.center().y);
            widgets::icon(painter, icon, Icon::ContentCopy, 16.0, ink);
            let text = Rect::from_min_max(rect.min + vec2(35.0, 0.0), rect.max - vec2(13.0, 0.0));
            widgets::label(painter, text, Align::Center, label, &bold(theme::TEXT, ink));
            if response.clicked() {
                form.copied = Some(now);
                actions.push(Action::CopyMcpUrl);
            }
            if copied {
                let rest = std::time::Duration::from_secs_f64(COPIED);
                ui.ctx().request_repaint_after(rest);
            }
            if let Some(reason) = blocked {
                response.on_disabled_hover_text(reason);
            }
        });
    });
}

fn external(
    ui: &mut Ui,
    card: &mut Card,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    card.space(23.0);
    let row = card.inner(PAD, FIELD);
    let hint = Field {
        hint: "http://127.0.0.1:3847",
        ..Field::default()
    };
    let url = field(ui, row, "Base URL", &mut form.settings.external_url, hint);
    // It may have a password in it, too.
    form.secrets.hold(&url);
    let mut changed = url.changed();
    if parse_origin(&form.settings.external_url).is_ok_and(|url| is_exposed(&url)) {
        let warning = "This URL is not encrypted: others on the network can read your designs.";
        card.space(8.0);
        let row = card.inner(PAD, 0.0);
        let style = regular(theme::TEXT, theme::DANGER);
        let galley = wrapped(ui, warning, &style, row.width(), 2);
        let row = card.inner(PAD, galley.size().y);
        text(ui, row, galley);
    }
    card.space(16.0);
    changed |= password(ui, card, form);
    if changed {
        form.external_test = Tested::No;
    }
    card.space(16.0);
    probe(ui, card, form, shell, actions);
    card.space(16.0);
    let rule = card.inner(PAD, 1.0);
    widgets::line(ui.painter(), rule.min, rule.width());
    card.space(16.0);

    let row = card.inner(PAD, 64.0);
    row_icon(ui, row, Icon::Link);
    let text = Rect::from_min_size(
        pos2(row.left() + INDENT - PAD, row.top() + 9.0),
        vec2(row.width() - INDENT + PAD, 22.0),
    );
    let style = bold(theme::TEXT, theme::INK);
    let loopback = "The local API only accepts loopback connections.";
    widgets::label(ui.painter(), text, Align::Min, loopback, &style);
    let text = Rect::from_min_size(text.min + vec2(0.0, 26.0), vec2(text.width(), 20.0));
    let style = regular(theme::TEXT, theme::MUTED);
    let forward = "For another computer, use its public viewer or forward its port to 127.0.0.1.";
    widgets::label(ui.painter(), text, Align::Min, forward, &style);
    card.space(40.0);
}

/// The password field with its eye. Returns true when it was edited. The saved password is not
/// read for this page: an empty field keeps it.
fn password(ui: &mut Ui, card: &mut Card, form: &mut SettingsForm) -> bool {
    let row = card.inner(PAD, FIELD);
    let options = Field {
        hint: "Only for a protected public viewer; kept in the keychain",
        password: !form.password_shown,
        right: 26.0,
    };
    let text = &mut form.viewer_password;
    let password = field(ui, row, "Password (optional)", text, options);
    form.secrets.hold(&password);
    let field = control(row);
    let eye = Rect::from_center_size(
        pos2(field.right() - 22.0, field.center().y),
        vec2(28.0, 28.0),
    );
    let name = if form.password_shown {
        "Hide password"
    } else {
        "Show password"
    };
    let response = widgets::hit(ui, eye, "password-eye", Role::Button, name);
    let color = match (form.password_shown, response.hovered()) {
        (true, _) => theme::ACCENT,
        (false, true) => theme::INK,
        (false, false) => theme::MUTED,
    };
    widgets::icon(ui.painter(), eye.center(), Icon::Visibility, 18.0, color);
    if response.on_hover_text(name).clicked() {
        form.password_shown = !form.password_shown;
    }
    password.changed()
}

/// "Test connection" with its answer beside it.
fn probe(
    ui: &mut Ui,
    card: &mut Card,
    form: &mut SettingsForm,
    shell: &Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let button = WIDE_BUTTON + GAP;
    let room = card.inner(PAD, 0.0).width() - button;
    let answer = Answer::new(ui, &form.external_test, room);
    let height = answer.as_ref().map_or(0.0, Answer::height).max(44.0);
    let row = card.inner(PAD, height);
    let rect = Rect::from_min_size(
        pos2(row.left(), row.center().y - CONTROL / 2.0),
        vec2(WIDE_BUTTON, CONTROL),
    );
    if let Some(answer) = answer {
        answer.show(ui, row.with_min_x(row.left() + button));
    }
    if test_button(ui, rect, "Test connection", &form.external_test) {
        form.external_test = match form.connection(shell.settings) {
            Ok(draft) => {
                let (id, running) = Tested::start();
                let draft = Box::new(draft);
                actions.push(Action::Send(Command::TestExternal { id, draft }));
                running
            }
            Err(text) => Tested::Done { ok: false, text },
        };
    }
}
