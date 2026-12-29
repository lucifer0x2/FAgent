//! Which tabs are on their way to the screen, for `opening.json`, and what the next launch does
//! with those that never got there.
use super::Core;
use crate::{
    backend::Command,
    opening::Projects,
    session::{SavedTab, Session},
    tab::Tab,
    ui::{Notice, Offer},
};

impl Core {
    /// Writes down which projects are being opened now: those that the backend still reads, and
    /// the one whose page is made for its first time on screen. It comes before their work.
    pub(super) fn note_opening(&mut self) {
        let settings = &self.settings;
        let drawing = self.drawing;
        let opening = move |tab: &&Tab| tab.is_awaited() || drawing == Some(tab.id());
        let tabs = self.tabs.iter().filter(opening);
        let tabs = tabs.map(|tab| (tab.project.as_str(), tab.name()));
        self.opening.set(|| Session::connection(settings), tabs);
    }

    /// The frame in the making works on the tab in front.
    pub(super) fn begin_drawing(&mut self) {
        let front = self.active.and_then(|index| self.tabs.get(index));
        self.drawing = front.filter(|tab| !tab.was_shown).map(Tab::id);
        self.note_opening();
    }

    /// The last frame is on the screen. A project that is complete there, or says why it is not,
    /// has been opened.
    pub fn shown(&mut self) {
        let front = self.active.and_then(|index| self.tabs.get_mut(index));
        if let Some(tab) = front.filter(|tab| !tab.was_shown && tab.is_settled()) {
            tab.was_shown = true;
            self.drawing = None;
            self.note_opening();
        }
    }

    /// Says which projects the last run could not open, and offers each. `tabs` are those of its
    /// session: they come back without these.
    pub(super) fn hold_back(&mut self, left: Projects, tabs: &mut Vec<SavedTab>) {
        if left.connection != Session::connection(&self.settings) {
            return;
        }
        for left in left.projects {
            let saved = tabs.iter().position(|tab| tab.project == left.project);
            let tab = match saved {
                Some(at) => tabs.remove(at),
                None => SavedTab {
                    project: left.project.clone(),
                    name: left.name.clone(),
                    page: String::new(),
                    camera: None,
                    selection: None,
                },
            };
            self.ui.notices.push(Notice {
                text: format!(
                    "“{}” was not opened again: FAgent ended last time before it was on screen.",
                    left.name
                ),
                project: Some(left.project),
                offer: Some(Offer::Open { tab }),
            });
        }
    }

    /// Opens a tab as it was.
    pub(super) fn reopen(&mut self, saved: SavedTab) {
        self.ui.settings = None;
        self.forget_offer(&saved.project);
        let index = self.position(&saved.project).unwrap_or_else(|| {
            let project = saved.project.clone();
            self.tabs.push(Tab::restored(saved));
            self.note_opening();
            self.backend.send(Command::Open(project));
            self.tabs.len() - 1
        });
        self.active = Some(index);
    }

    /// The project is open now: nobody has to offer it.
    pub(super) fn forget_offer(&mut self, project: &str) {
        self.ui.notices.retain(|notice| {
            let offers = matches!(notice.offer, Some(Offer::Open { .. }));
            !(offers && notice.project.as_deref() == Some(project))
        });
    }
}
