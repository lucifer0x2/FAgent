//! The "Agents" card of the settings page: its presses act at once, on what runs, and never wait
//! for Apply. What is typed on the page and not applied stays as it is.
use super::{settings::Applying, Core};
use crate::{
    agents::{Agent, Agents, Answer, Place, Press, Reach, Task},
    backend::Command,
    settings::{Draft, Mode, Settings},
};
use std::path::{Path, PathBuf};

impl Core {
    /// Lets the settings page install FAgent in agents. Without it the card says why it cannot
    /// be used, so a test or an isolated run never touches the user's config files.
    pub fn with_agents(self, agents: Agents) -> Self {
        Self { agents, ..self }
    }

    pub fn agents(&self) -> &Agents {
        &self.agents
    }

    pub(super) fn open_agents(&mut self) {
        let task = self.agents.open(&self.settings.agents);
        self.send(task);
    }

    fn send(&self, task: Option<Task>) {
        if let Some(task) = task {
            self.backend.send(Command::Agents(task));
        }
    }

    pub(super) fn press(&mut self, press: Press) {
        match press {
            Press::Check => {
                let task = self.agents.look(&self.settings.agents, true);
                self.send(task);
            }
            Press::Install(place) => self.install(place, Vec::new()),
            Press::Agree(place) => {
                let agreed = self.agents.agreed(&place);
                self.install(place, agreed);
            }
            Press::Decline(place) => self.agents.rest(&place),
            Press::Remove(place) => {
                let task = self.agents.remove(&self.settings.agents, place);
                self.send(task);
            }
            Press::Forget(place) => {
                let Some(machine) = self.agents.machine() else {
                    return;
                };
                // The agent's own folder has a place without one.
                let is_other = |folder: &PathBuf| {
                    let added = machine.place(place.agent, Some(folder));
                    added.file(machine.home()) != place.file(machine.home())
                };
                let folders = &mut self.settings.agents.of_mut(place.agent).folders;
                folders.retain(is_other);
                self.choices_changed();
            }
        }
    }

    fn install(&mut self, place: Place, agreed: Vec<String>) {
        match Reach::of(&self.settings, &self.status) {
            Reach::Ready(address) => {
                let choices = &self.settings.agents;
                let task = self.agents.install(choices, place, address, agreed);
                self.send(task);
            }
            // As the tray's switch: the saved settings with MCP on, whatever is typed on the page.
            Reach::McpOff(_) if !self.is_applying() => {
                self.agents.work(&place, "Turning on MCP…");
                if let Some(form) = &mut self.ui.settings {
                    // An Apply behind this one is not to turn it off again.
                    form.switched(true);
                }
                let mut settings = self.settings.clone();
                settings.mcp.enabled = true;
                let applying = Applying {
                    page: false,
                    login: None,
                    install: Some(place),
                };
                self.send_apply(Box::new(Draft::new(settings)), applying);
            }
            Reach::McpOff(_) => {
                let reason = "The settings are being changed. Try again in a moment";
                self.agents.fail(&place, reason.into());
            }
            Reach::Unreached(_) => {
                let reason = "FAgent is not connected to the external server";
                self.agents.fail(&place, reason.into());
            }
            Reach::Viewer | Reach::Nowhere => {
                let reason = "There is no MCP server at this address";
                self.agents.fail(&place, reason.into());
            }
        }
    }

    /// MCP was turned on for an install, or why it was not.
    pub(super) fn turned_on(&mut self, place: Place, result: Result<(), String>) {
        let is_on = matches!(
            Reach::of(&self.settings, &self.status),
            Reach::Ready(_) if self.settings.mode == Mode::Local
        );
        self.agents.rest(&place);
        match result {
            Ok(()) if is_on => self.install(place, Vec::new()),
            Ok(()) => self.not_turned_on(&place, "It is still off"),
            Err(reason) => self.not_turned_on(&place, &reason),
        }
    }

    fn not_turned_on(&mut self, place: &Place, reason: &str) {
        if let Some(form) = &mut self.ui.settings {
            form.switched(self.settings.mcp.enabled);
        }
        let reason = format!("MCP could not be turned on, so nothing was installed: {reason}");
        if self.ui.settings.is_none() {
            self.ui.notices.push(reason.clone().into());
        }
        self.agents.fail(place, reason);
    }

    pub(super) fn agents_answered(&mut self, answer: Answer) {
        let choices = &self.settings.agents;
        let is_old = answer.choices != *choices;
        let said = self.agents.receive(answer, choices);
        if is_old {
            let task = self.agents.look(choices, false);
            self.send(task);
        }
        if let Some(said) = said.filter(|_| self.ui.settings.is_none()) {
            self.ui.notices.push(said.into());
        }
    }

    /// The user named a config folder in the system's dialog.
    pub(super) fn add_folder(&mut self, agent: Agent, folder: &Path) {
        if let Some(folder) = self.agents.new_folder(agent, folder) {
            self.settings.agents.of_mut(agent).folders.push(folder);
            self.choices_changed();
        }
    }

    pub(super) fn choose_program(&mut self, agent: Agent, program: &Path) {
        self.settings.agents.of_mut(agent).program = Some(program.to_owned());
        self.choices_changed();
    }

    /// Saved at once, like the rest of what this card does.
    fn choices_changed(&mut self) {
        self.own_unsaved = true;
        self.save_own();
        let task = self.agents.look(&self.settings.agents, false);
        self.send(task);
    }
}

/// `settings` with what the window changes and saves by itself, whatever an Apply says of it.
pub(super) fn with_own(settings: Settings, own: &Settings) -> Settings {
    Settings {
        detail: own.detail,
        agents: own.agents.clone(),
        ..settings
    }
}
