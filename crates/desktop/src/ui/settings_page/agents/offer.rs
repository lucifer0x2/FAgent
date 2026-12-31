//! What the "Agents" card says of a config folder, and what its buttons offer. No drawing.
use crate::{
    agents::{Address, Agent, Agents, Entry, Press, Reach, Row, Step},
    ui::{theme, widgets::Look},
};
use egui::Color32;

/// What all rows are drawn from.
pub struct View<'a> {
    pub agents: &'a Agents,
    pub reach: &'a Reach,
    /// This app is the server, not an external one.
    pub is_local: bool,
    /// The address on the page is not the one that runs.
    pub is_moving: bool,
}

/// Where agents find FAgent. The other value: nothing can be installed until that changes.
pub fn address_line(look: &View<'_>) -> (String, bool) {
    let line = match look.reach {
        _ if look.is_moving => {
            let line = "You changed the address above. Apply the changes, then install it.";
            return (line.into(), true);
        }
        Reach::Ready(address) if look.is_local => {
            format!(
                "Agents can connect to {} while FAgent runs.",
                address.as_str()
            )
        }
        Reach::Ready(address) => format!("Agents connect to {}.", address.as_str()),
        Reach::McpOff(_) => "The MCP server is off: no agent can connect until it is on.".into(),
        Reach::Unreached(_) => "FAgent is not connected to the external server. It has to be, to \
                                know whether agents can use that server."
            .into(),
        Reach::Viewer => {
            "The external server is a public viewer, which has no MCP server for agents.".into()
        }
        Reach::Nowhere => "Enter the external server’s URL first.".into(),
    };
    (line, !look.reach.can_be_installed())
}

/// Where the login shell did not say which folders its sessions use.
pub const DOUBT: &str = "Your login shell did not answer, so your sessions may use \
    another config folder than those below. “Check again” asks it once more; “Other folder…” \
    names one yourself.";

/// What the buttons of a folder do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Nothing,
    /// The command is missing: what to paste somewhere.
    Copy,
    Install,
    /// The entry is another one, or is turned off.
    Update,
    Remove,
    /// An update waits for a yes.
    Question,
}

pub fn offer(row: &Row, has_program: bool, reach: &Reach, step: Option<&Step>) -> Offer {
    let Ok(entry) = &row.entry else {
        return Offer::Nothing;
    };
    let is_here = entry.as_ref().is_some_and(|entry| {
        let address = reach.address();
        !entry.is_off && address.is_some_and(|address| entry.is_at(address))
    });
    match (entry, step) {
        _ if !has_program && is_here => Offer::Nothing,
        _ if !has_program => Offer::Copy,
        (Some(_), Some(Step::Asks(_))) => Offer::Question,
        (None, _) => Offer::Install,
        (Some(_), _) if is_here => Offer::Remove,
        (Some(_), _) => Offer::Update,
    }
}

pub struct Spec {
    pub label: &'static str,
    /// The button at the right is always `main`: the keyboard keeps its place there.
    pub id: &'static str,
    pub look: Look,
    pub is_enabled: bool,
    pub does: Does,
}

pub enum Does {
    Press(Press),
    Copy(String),
}

/// From the right to the left.
pub fn buttons(offer: Offer, look: &View<'_>, row: &Row) -> Vec<Spec> {
    let place = || row.place.clone();
    let press = |label, id, look, press| Spec {
        label,
        id,
        look,
        is_enabled: true,
        does: Does::Press(press),
    };
    let is_off = matches!(look.reach, Reach::McpOff(_));
    let can_install = look.reach.can_be_installed() && !look.is_moving;
    let install = |label, id| Spec {
        is_enabled: can_install,
        ..press(label, id, Look::Soft, Press::Install(place()))
    };
    let is_here = |entry: &Entry| look.reach.address().is_some_and(|here| entry.is_at(here));
    match offer {
        Offer::Nothing => Vec::new(),
        Offer::Copy => {
            let label = match row.place.agent {
                Agent::Claude => "Copy command",
                Agent::Codex => "Copy config text",
            };
            let has_entry = matches!(row.entry, Ok(Some(_)));
            let copy = |address| row.place.by_hand(address, has_entry);
            let copy = look.reach.address().filter(|_| can_install).map(copy);
            vec![Spec {
                label,
                id: "main",
                look: Look::Soft,
                is_enabled: copy.is_some(),
                does: Does::Copy(copy.unwrap_or_default()),
            }]
        }
        Offer::Install if is_off => vec![install("Turn on MCP and install", "main")],
        Offer::Install => vec![install("Install", "main")],
        Offer::Remove => vec![press("Remove", "main", Look::Quiet, Press::Remove(place()))],
        Offer::Update => {
            let label = match &row.entry {
                _ if is_off => "Turn on MCP and update",
                Ok(Some(entry)) if entry.is_off && is_here(entry) => "Turn on",
                _ => "Update",
            };
            vec![
                press("Remove", "main", Look::Quiet, Press::Remove(place())),
                install(label, "update"),
            ]
        }
        Offer::Question => vec![
            press("Keep it", "main", Look::Quiet, Press::Decline(place())),
            Spec {
                is_enabled: can_install,
                ..press("Update anyway", "yes", Look::Primary, Press::Agree(place()))
            },
        ],
    }
}

/// The state in a word or two, and the color of its dot.
pub fn state(row: &Row, has_program: bool, address: Option<&Address>) -> (&'static str, Color32) {
    match &row.entry {
        Err(_) => ("Config not readable", theme::DANGER),
        Ok(None) if !has_program => ("No command found", theme::WARN),
        Ok(None) => ("Not installed", theme::FAINT),
        Ok(Some(entry)) if entry.is_off => ("Turned off", theme::WARN),
        Ok(Some(entry)) if address.is_some_and(|address| entry.is_at(address)) => {
            ("Installed", theme::OK)
        }
        Ok(Some(_)) => ("Another address", theme::WARN),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Busy,
    Bad,
    Doubt,
}

/// What there is to say below a folder.
pub fn said(
    row: &Row,
    offer: Offer,
    has_program: bool,
    step: Option<&Step>,
    file: &str,
) -> Option<(String, Tone)> {
    let agent = row.place.agent;
    if let Some(Step::Failed(reason)) = step {
        return Some((format!("{reason}."), Tone::Bad));
    }
    if let Err(reason) = &row.entry {
        let said = format!("{reason}. FAgent leaves the file alone until it can be read.");
        return Some((said, Tone::Bad));
    }
    match step {
        Some(Step::Working(what)) => return Some(((*what).into(), Tone::Busy)),
        Some(Step::Asks(others)) => {
            let others = others.join(", ");
            let said = format!("An update also removes the entry’s other settings: {others}.");
            return Some((said, Tone::Plain));
        }
        Some(Step::Done(said)) => return Some((said.clone(), Tone::Plain)),
        Some(Step::Failed(_)) | None => {}
    }
    if has_program {
        return None;
    }
    let missing = format!("The command {} was not found.", agent.program());
    let next = match (agent, &row.entry) {
        _ if offer == Offer::Nothing => "Choose the program to change this entry here.".into(),
        (Agent::Claude, _) => "Run the copied command in a terminal, or choose the program.".into(),
        (Agent::Codex, Ok(Some(_))) => format!(
            "Put the copied text in the place of this entry in {file}, or choose the program."
        ),
        (Agent::Codex, _) => format!("Paste the copied text into {file}, or choose the program."),
    };
    Some((format!("{missing} {next}"), Tone::Plain))
}
