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
        let is_made = |tab: &&Tab| !tab.was_shown && tab.has_arrived();
        self.drawing = front.filter(is_made).map(Tab::id);
        self.note_opening();
    }

    /// The last frame is on the screen, with a `board` or without: behind the settings page the
    /// tab in front is only computed. A project that is complete there, or says why it is not,
    /// has been opened.
    pub fn shown(&mut self, board: bool) {
        let front = self.active.filter(|_| board);
        let front = front.and_then(|index| self.tabs.get_mut(index));
        if let Some(tab) = front.filter(|tab| !tab.was_shown && tab.is_settled()) {
            tab.was_shown = true;
            self.drawing = None;
            self.note_opening();
        }
    }

    /// The last run ended while it was opening the projects in `left`: they are held back, with
    /// the tabs they had in its `session`.
    pub(super) fn hold_back(&mut self, left: Projects, session: &mut Session) {
        let is_theirs = session.connection == left.connection;
        let tabs = left.projects.into_iter().map(|left| {
            let is_it = |tab: &SavedTab| is_theirs && tab.project == left.project;
            match session.tabs.iter().position(is_it) {
                Some(at) => session.tabs.remove(at),
                None => SavedTab {
                    project: left.project,
                    name: left.name,
                    page: String::new(),
                    camera: None,
                    selection: None,
                },
            }
        });
        self.opening.hold(&left.connection, tabs.collect());
    }

    /// Offers what is held back on this connection, once. The library shows no cover of it that
    /// would have to load it, whether or not it is still offered.
    pub(super) fn offer_held(&mut self) {
        let connection = Session::connection(&self.settings);
        for held in self.opening.held(&connection) {
            self.ui.covers.hold_back(&held.project);
            let Some(tab) = held.tab.clone() else {
                continue;
            };
            let text = format!(
                "“{}” was not opened again: the last time, FAgent ended before it was on screen.",
                tab.name
            );
            let offer = Some(Offer::Open { tab });
            if self.ui.notices.iter().any(|notice| notice.offer == offer) {
                continue;
            }
            self.ui.notices.push(Notice {
                text,
                project: Some(held.project.clone()),
                offer,
            });
        }
    }

    /// Opens a tab as it was.
    pub(super) fn reopen(&mut self, saved: SavedTab) {
        self.ui.settings = None;
        self.unhold(&saved.project);
        let index = self.position(&saved.project).unwrap_or_else(|| {
            let project = saved.project.clone();
            self.tabs.push(Tab::restored(saved));
            self.note_opening();
            self.backend.send(Command::Open(project));
            self.tabs.len() - 1
        });
        self.active = Some(index);
    }

    /// The user opens the project: nobody has to offer it, and its cover may be made again.
    pub(super) fn unhold(&mut self, project: &str) {
        let connection = Session::connection(&self.settings);
        self.opening.release(&connection, project);
        self.ui.covers.opened(project);
        self.ui.notices.retain(|notice| {
            let is_offer = matches!(notice.offer, Some(Offer::Open { .. }));
            !(is_offer && notice.project.as_deref() == Some(project))
        });
    }

    /// The user wants no more offers to open the project.
    pub(super) fn decline(&mut self, project: &str) {
        let connection = Session::connection(&self.settings);
        self.opening.decline(&connection, project);
        self.note_opening();
    }
}
