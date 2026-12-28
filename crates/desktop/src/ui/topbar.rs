//! The tab bar on top: the library, the open projects, how current the one in front is, and
//! the settings. On macOS it is the window's title bar too, so its free space drags the window
//! (`press`). `strip` holds the open projects.
use super::{
    icons::Icon,
    layout, theme,
    widgets::{bar, bold, brand, hit, icon, icon_button, label, regular, width},
    Action, Section, Shell,
};
use crate::{backend::Live, tab::Tab};
use egui::{pos2, vec2, Align, Color32, Rect, Role, Sense, Stroke, Ui};
use press::{pressed, title_bar};

mod press;
mod strip;

/// Left of the FAgent mark: the window's three buttons on macOS.
const LEAD: f32 = 96.0;
const LEAD_WITHOUT_BUTTONS: f32 = 20.0;
const PILL: f32 = 40.0;

pub(super) fn show(ui: &mut Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    egui::Panel::top("tabs")
        .frame(egui::Frame::NONE.fill(theme::CARD))
        .show_separator_line(false)
        .exact_size(layout::TOP_BAR)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            title_bar(ui, rect, actions);
            let bottom = pos2(rect.left(), rect.bottom() - 1.0);
            super::widgets::line(ui.painter(), bottom, rect.width());
            let right = state(ui, rect, shell, actions);
            let buttons = cfg!(target_os = "macos") && !shell.state.fullscreen;
            let left = rect.left() + if buttons { LEAD } else { LEAD_WITHOUT_BUTTONS };
            let left = home(ui, rect, left, shell, actions);
            // The whole height above the bar's line.
            let strip = Rect::from_min_max(pos2(left, rect.top()), pos2(right, bottom.y));
            strip::show(ui, strip, shell, actions);
        });
}

/// The FAgent mark and "Projects". Returns where the tabs start.
fn home(ui: &mut Ui, rect: Rect, left: f32, shell: &Shell<'_>, actions: &mut Vec<Action>) -> f32 {
    let top = rect.top();
    let painter = ui.painter();
    brand(
        painter,
        Rect::from_min_size(pos2(left, top + 15.0), vec2(28.0, 28.0)),
    );
    let name = Rect::from_min_size(pos2(left + 36.0, top + 18.0), vec2(72.0, 22.0));
    let style = bold(17.0, theme::INK).spacing(-0.4);
    label(painter, name, Align::Min, "FAgent", &style);
    bar(painter, pos2(left + 113.0, top + 17.0), 24.0);

    let pill = Rect::from_min_size(pos2(left + 124.0, top + 9.0), vec2(100.0, PILL));
    let front = shell.active.is_none() && shell.state.settings.is_none();
    let response = hit(ui, pill, "projects", Role::Button, "Projects");
    let color = if front { theme::ACCENT } else { theme::MUTED };
    let painter = ui.painter();
    if front {
        painter.rect_filled(pill, 10.0, theme::ACCENT_SOFT);
    } else if response.hovered() {
        painter.rect_filled(pill, 10.0, theme::TAB);
    }
    icon(
        painter,
        pill.min + vec2(18.0, 20.0),
        Icon::GridView,
        16.0,
        color,
    );
    let text = Rect::from_min_max(pill.min + vec2(35.0, 0.0), pill.max);
    label(
        painter,
        text,
        Align::Min,
        "Projects",
        &bold(theme::TEXT, color),
    );
    if pressed(ui, &response) {
        actions.push(Action::Select(None));
    }
    pill.right() + 12.0
}

/// "Read only", how current the tab in front is, and the settings button. Returns the left end.
fn state(ui: &mut Ui, rect: Rect, shell: &Shell<'_>, actions: &mut Vec<Action>) -> f32 {
    let top = rect.top();
    let open = shell.state.settings.is_some();
    let gear = Rect::from_min_size(pos2(rect.right() - 65.0, top + 10.0), vec2(38.0, 38.0));
    if open {
        ui.painter().rect_filled(gear, 10.0, theme::ACCENT_SOFT);
        let response = hit(ui, gear, "settings", Role::Button, "Settings");
        let center = gear.center();
        icon(ui.painter(), center, Icon::Settings, 22.0, theme::ACCENT);
        if pressed(ui, &response) {
            // The gear closes what it opened.
            actions.push(Action::Select(shell.active));
        }
    } else {
        let response = icon_button(ui, gear, Icon::Settings, 22.0, "Settings");
        if pressed(ui, &response) {
            actions.push(Action::Settings(Section::Connection));
        }
    }
    let mut right = rect.right() - 86.0;
    bar(ui.painter(), pos2(right, top + 19.0), 20.0);

    if let Some(index) = shell.active.filter(|index| *index < shell.tabs.len()) {
        // Other servers may write to the same database, and nothing tells of it.
        let shared = shell.status.database.is_some()
            && shell.settings.engine == crate::settings::Engine::Postgresql;
        right = live(ui, right, top, &shell.tabs[index], (index, shared), actions);
        bar(ui.painter(), pos2(right, top + 19.0), 20.0);
    }
    let text = Rect::from_min_size(pos2(right - 86.0, top + 19.0), vec2(74.0, 20.0));
    let painter = ui.painter();
    label(
        painter,
        text,
        Align::Min,
        "Read only",
        &regular(theme::TEXT, theme::MUTED),
    );
    let eye = pos2(text.left() - 16.0, top + 29.0);
    icon(painter, eye, Icon::Visibility, 18.0, theme::MUTED);
    eye.x - 24.0
}

/// The live state and revision of a tab, ending at `right`; a click reads the project again,
/// where that can bring something new. Returns the divider's place.
fn live(
    ui: &mut Ui,
    right: f32,
    top: f32,
    tab: &Tab,
    (index, shared): (usize, bool),
    actions: &mut Vec<Action>,
) -> f32 {
    let (text, dot, halo, why) = match &tab.live {
        Live::On => (
            "Live",
            theme::OK,
            theme::OK_SOFT,
            shared.then(|| {
                "Changes that other servers make in this database do not arrive by themselves. \
                 Click to read the latest revision."
                    .to_owned()
            }),
        ),
        Live::Reconnecting => (
            "Reconnecting…",
            theme::WARN,
            theme::WARN_SOFT,
            Some("The connection was lost and is being retried.".to_owned()),
        ),
        Live::Off => (
            "Reload",
            theme::FAINT,
            theme::TAB,
            Some("This server sends no live updates. Click to read the latest revision.".into()),
        ),
        Live::Failed(error) | Live::Lost(error) => (
            "Reload",
            theme::DANGER,
            theme::DANGER_SOFT,
            Some(format!("{} Click to try again.", error.message)),
        ),
    };
    let strong = bold(theme::TEXT, theme::INK);
    let weak = regular(theme::TEXT, theme::MUTED);
    let revision = tab
        .document()
        .map(|document| format!("r{}", document.revision));
    let painter = ui.painter().clone();
    // The design's places for `Live r128`; longer texts push to the left.
    let revision_side = revision
        .as_deref()
        .map_or(0.0, |text| width(&painter, text, &weak).max(29.0));
    let revision_left = right - 32.0 - revision_side;
    let text_left = revision_left - 14.0 - width(&painter, text, &strong).max(26.0);
    let center = pos2(text_left - 14.0, top + 29.0);
    let line =
        |left: f32, right: f32| Rect::from_min_max(pos2(left, top + 19.0), pos2(right, top + 39.0));
    painter.circle(center, 6.0, halo, Stroke::new(4.0, halo));
    painter.circle_filled(center, 4.0, dot);
    label(
        &painter,
        line(text_left, revision_left),
        Align::Min,
        text,
        &strong,
    );
    if let Some(revision) = &revision {
        label(
            &painter,
            line(revision_left, right),
            Align::Min,
            revision,
            &weak,
        );
    }
    if let Some(why) = why {
        let area = Rect::from_min_max(
            pos2(center.x - 12.0, top + 13.0),
            pos2(revision_left - 6.0, top + 45.0),
        );
        let response = if matches!(tab.live, Live::Reconnecting) {
            ui.interact(area, ui.scope_id().with("live"), Sense::hover())
        } else {
            let response = hit(ui, area, "reload", Role::Button, "Reload");
            if response.hovered() {
                painter.rect_filled(area, 8.0, Color32::from_black_alpha(8));
            }
            if pressed(ui, &response) {
                actions.push(Action::Reload(index));
            }
            response
        };
        response.on_hover_text(why);
    }
    center.x - 27.0
}

#[cfg(test)]
mod tests;
