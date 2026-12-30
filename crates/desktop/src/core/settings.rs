//! Settings on their way through the backend, and what its answer does to the page and the
//! saved file.
use super::{agents::with_own, Core};
use crate::{
    agents::Place,
    backend::Command,
    lod::Preset,
    service::ApplyError,
    settings::{Draft, Settings},
    ui::{Problem, Section, SettingsForm},
};

/// A `Start` or `Apply` without an answer. The backend carries them out one after the other and
/// answers each, so the first one is what the next answer is for.
pub(super) enum Asked {
    /// The saved settings: at launch, or "Try again".
    Start,
    Apply(Applying),
}

/// What an Apply still does once its settings run and are saved.
pub(super) struct Applying {
    /// The settings page sent it, and closes with it.
    pub page: bool,
    /// Launch at login, when it changes.
    pub login: Option<bool>,
    /// It was sent to turn MCP on for an install there.
    pub install: Option<Place>,
}

impl Core {
    /// Runs the saved settings.
    pub(super) fn start(&mut self) {
        self.asked.push_back(Asked::Start);
        let draft = Draft::new(self.settings.clone());
        self.backend.send(Command::Start(Box::new(draft)));
    }

    pub(super) fn send_apply(&mut self, draft: Box<Draft>, applying: Applying) {
        self.asked.push_back(Asked::Apply(applying));
        self.backend.send(Command::Apply(draft));
    }

    pub(super) fn applied(&mut self, saved: Option<Box<Settings>>) {
        let asked = self.asked.pop_front();
        self.running = true;
        self.given_up = false;
        self.problem = None;
        if let Some(settings) = saved {
            // The window may have changed its own part meanwhile.
            self.settings = with_own(*settings, &self.settings);
        }
        if let Some(Asked::Apply(applying)) = asked {
            self.finish(applying);
        }
        self.save_own();
        self.restore();
    }

    fn finish(&mut self, applying: Applying) {
        let Applying {
            page,
            login,
            install,
        } = applying;
        match (login.map(|on| self.login.set(on)), &mut self.ui.settings) {
            // The settings run; only the login item is left to try again.
            (Some(Err(error)), Some(form)) => form.failed(error, Vec::new()),
            (Some(Err(error)), None) => self.ui.notices.push(error.into()),
            // The tray's switch: what is typed on the page stays.
            (_, Some(form)) if !page => form.switched(self.settings.mcp.enabled),
            _ => self.ui.settings = None,
        }
        if let Some(place) = install {
            self.turned_on(place, Ok(()));
        }
    }

    pub(super) fn failed(&mut self, problem: Problem) {
        let applying = match self.asked.pop_front() {
            Some(Asked::Apply(applying)) => Some(applying),
            _ => None,
        };
        let text = match &problem {
            Problem::Apply(error) => error.to_string(),
            Problem::Rejected(message) => message.clone(),
        };
        let is_apply = applying.is_some();
        let (page, install) = match applying {
            Some(sent) => (sent.page, sent.install),
            None => (false, None),
        };
        match (&mut self.ui.settings, install) {
            (_, Some(place)) => self.turned_on(place, Err(text)),
            (Some(form), None) if page => {
                let servers = match &problem {
                    Problem::Apply(ApplyError::Locked { servers, .. }) => servers.clone(),
                    _ => Vec::new(),
                };
                form.failed(text, servers);
            }
            // At launch the project list explains what blocks it, unless something runs.
            _ if !is_apply && !self.running => {}
            _ => self.ui.notices.push(text.into()),
        }
        // Settings that were never saved are not why nothing runs, if that is known.
        let known = self.problem.is_some() || self.given_up;
        if !is_apply || self.running || !known {
            self.problem = Some(problem);
        }
        self.save_own();
        // Another Apply may still bring something to run.
        if self.asked.is_empty() && std::mem::take(&mut self.given_up) && !self.running {
            self.start();
        }
    }

    /// A `Start` ended for what was asked after it.
    pub(super) fn given_up(&mut self) {
        self.asked.pop_front();
        self.given_up = true;
    }

    pub fn show_settings(&mut self, section: Section) {
        // From the tray, the page would come up behind a question.
        self.ui.memory.close();
        match &mut self.ui.settings {
            Some(form) => form.focus(section),
            None => {
                let mut form = SettingsForm::new(&self.settings, self.login.state(), section);
                let of_a_page = |asked: &Asked| matches!(asked, Asked::Apply(sent) if sent.page);
                if self.asked.iter().any(of_a_page) {
                    form.wait();
                }
                self.ui.settings = Some(form);
                self.open_agents();
            }
        }
    }

    pub(super) fn apply(&mut self, settings: Settings) {
        // `settings` are from before an Apply that is still on its way, and would undo it.
        if self.is_applying() {
            return;
        }
        let applying = Applying {
            page: false,
            login: None,
            install: None,
        };
        self.send_apply(Box::new(Draft::new(settings)), applying);
    }

    pub(super) fn is_applying(&self) -> bool {
        let is_apply = |asked: &Asked| matches!(asked, Asked::Apply(_));
        self.asked.iter().any(is_apply)
    }

    /// A setting of the viewer alone: nothing that runs has to change for it.
    pub(super) fn set_detail(&mut self, detail: Preset) {
        self.settings.detail = detail;
        self.own_unsaved = true;
        self.save_own();
    }

    /// Saves what the window changed by itself, but not while an Apply may write the same file: the rest of
    /// `settings` is from before it.
    pub(super) fn save_own(&mut self) {
        if !self.own_unsaved || self.is_applying() {
            return;
        }
        self.own_unsaved = false;
        if let Err(error) = self.settings.save(&self.config_dir) {
            let notice = format!("Settings could not be saved: {error}");
            self.ui.notices.push(notice.into());
        }
    }

    /// The same when the app quits, and the backend has ended. Nobody received the answer to an
    /// Apply that was still on its way: only the file tells which settings are the saved ones.
    pub(super) fn save_last_own(&mut self) {
        if !std::mem::take(&mut self.own_unsaved) {
            return;
        }
        let saved = Settings::load(&self.config_dir)
            .and_then(|saved| with_own(saved, &self.settings).save(&self.config_dir));
        if let Err(error) = saved {
            eprintln!("settings: {error}");
        }
    }

    /// The tray's "Turn MCP on/off".
    pub fn toggle_mcp(&mut self) {
        let mut settings = self.settings.clone();
        settings.mcp.enabled = self.status.listener.is_none();
        self.apply(settings);
    }
}
