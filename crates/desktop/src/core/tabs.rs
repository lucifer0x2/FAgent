//! The open projects: how a tab comes, goes and is found, and what goes with it.
use super::Core;
use crate::{
    backend::{Command, Live},
    recent,
    render::Painter,
    session::{SavedTab, Session},
    source::{Finding, ProjectRef},
    tab::Tab,
    ui::{Notice, Offer},
};

impl Core {
    /// A connection is up. The first one opens the saved tabs, if they are its own; each offers
    /// what is held back on it.
    pub(super) fn restore(&mut self) {
        if let Some(session) = self.session.take() {
            self.open_saved(session);
        }
        self.offer_held();
    }

    fn open_saved(&mut self, mut session: Session) {
        if let Some(left) = self.left.take() {
            self.hold_back(left, &mut session);
        }
        let connection = Session::connection(&self.settings);
        if !self.settings.restore_session || session.connection != connection {
            session.tabs.clear();
        }
        // A session from before a run that was killed still has them.
        let is_held = |tab: &SavedTab| self.opening.is_held(&connection, &tab.project);
        session.tabs.retain(|tab| !is_held(tab));
        if session.tabs.is_empty() {
            return;
        }
        let open = self.tabs.len();
        for saved in session.tabs {
            if self.position(&saved.project).is_none() {
                self.tabs.push(Tab::restored(saved));
            }
        }
        self.active = session.active.and_then(|id| self.position(&id));
        self.note_opening();
        for tab in &self.tabs[open..] {
            self.backend.send(Command::Open(tab.project.clone()));
        }
    }

    pub(super) fn live(&mut self, project: &str, live: Live) {
        let Some(index) = self.position(project) else {
            return;
        };
        let tab = &mut self.tabs[index];
        if let Live::Lost(error) = &live {
            if error.code == "PROJECT_NOT_FOUND" && tab.document().is_none() {
                // A restored tab whose project was deleted since.
                let notice = format!("“{}” no longer exists; its tab was closed.", tab.name());
                self.ui.notices.push(notice.into());
                self.close(index, None);
                return;
            }
        }
        tab.set_live(live);
    }

    /// The validation found damaged data in an open project.
    pub(super) fn found(&mut self, project: String, finding: Finding) {
        let Some(tab) = self.tab(&project) else {
            return;
        };
        let place = finding.field.map(|field| format!(", {field}"));
        let text = format!(
            "“{}” has damaged data: {} ({}{})",
            tab.name(),
            finding.error.message,
            finding.error.code,
            place.unwrap_or_default(),
        );
        // It takes the place of what an earlier validation found.
        let about = |notice: &Notice| notice.project.as_ref() == Some(&project);
        self.ui.notices.retain(|notice| !about(notice));
        self.ui.notices.push(Notice {
            text,
            offer: finding.node.map(|node| Offer::Show { node }),
            project: Some(project),
        });
    }

    /// Brings a tab to the front, at a node of any of its pages. The project was just found
    /// damaged, and no pass is there to catch a panic.
    pub(super) fn show(&mut self, project: &str, node: &str) {
        let Some(index) = self.position(project) else {
            return;
        };
        self.ui.settings = None;
        self.active = Some(index);
        self.tabs[index].go_to(node);
    }

    pub(super) fn position(&self, project: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.project == project)
    }

    pub(super) fn tab(&mut self, project: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.project == project)
    }

    pub fn open(&mut self, project: ProjectRef) {
        let connection = Session::connection(&self.settings);
        self.recent
            .opened(&connection, &project.project_id, recent::now());
        if let Err(error) = self.recent.save(&self.config_dir) {
            eprintln!("recent projects: {error}");
        }
        self.unhold(&project.project_id);
        let index = self.position(&project.project_id).unwrap_or_else(|| {
            let id = project.project_id.clone();
            self.tabs.push(Tab::new(project.project_id, project.name));
            self.note_opening();
            self.backend.send(Command::Open(id));
            self.tabs.len() - 1
        });
        self.active = Some(index);
    }

    /// Closes a tab; the one to its left comes to the front, else the next one.
    pub fn close(&mut self, index: usize, painter: Option<&mut Painter>) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        self.leave(&tab);
        self.backend.send(Command::Close(tab.project.clone()));
        self.release(&tab.project, painter);
        self.active = front_after(self.active, index, self.tabs.len());
        self.note_opening();
    }

    /// What was said about a project goes with its tab.
    fn leave(&mut self, tab: &Tab) {
        let about = |notice: &Notice| notice.project.as_ref() == Some(&tab.project);
        self.ui.notices.retain(|notice| !about(notice));
    }

    /// Closes the settings page or the tab in front. False when that is the library.
    pub fn close_front(&mut self, painter: Option<&mut Painter>) -> bool {
        if self.ui.memory.is_asking() {
            // It waits for its answer.
            return true;
        }
        if self.ui.settings.take().is_some() {
            return true;
        }
        let Some(index) = self.active else {
            return false;
        };
        self.close(index, painter);
        true
    }

    /// Another connection runs. The backend has ended what followed the tabs on the old one, but
    /// what was opened since the Apply was sent it follows on the new one.
    pub(super) fn close_all(&mut self, mut painter: Option<&mut Painter>) {
        for tab in std::mem::take(&mut self.tabs) {
            self.leave(&tab);
            self.backend.send(Command::Close(tab.project.clone()));
            self.release(&tab.project, painter.as_deref_mut());
        }
        self.active = None;
        // What is held back is offered again where it belongs: it is on disk.
        let is_offer = |notice: &Notice| matches!(notice.offer, Some(Offer::Open { .. }));
        self.ui.notices.retain(|notice| !is_offer(notice));
    }

    /// The GPU is a new one: images and covers are fetched again, scenes are kept.
    pub fn gpu_replaced(&mut self) {
        self.images.clear();
        for tab in &mut self.tabs {
            tab.forget_images();
        }
        self.stop_cover();
        self.ui.covers.forget_pictures();
    }

    fn release(&mut self, project: &str, painter: Option<&mut Painter>) {
        let images = self.images.remove(project).unwrap_or_default();
        if let Some(painter) = painter {
            for image in images {
                painter.release_image(image);
            }
        }
    }

    /// Takes a project out of RAM. Its tabs close as if by hand, since each holds the project;
    /// the backend then ends what follows it before it lets go.
    pub(super) fn unload(&mut self, project: &str, mut painter: Option<&mut Painter>) {
        let listed = match &self.projects {
            Some(Ok(projects)) => projects.iter().find(|listed| listed.project_id == project),
            _ => None,
        };
        let tabs = self.tabs.iter().filter(|tab| tab.project == project);
        let shown = tabs.filter_map(|tab| Some(tab.document()?.revision));
        let latest = shown.chain(listed.map(|listed| listed.revision)).max();
        while let Some(index) = self.position(project) {
            self.close(index, painter.as_deref_mut());
        }
        // The library may come to the front now. An unknown revision is any.
        if self.ui.covers.unloaded(project, latest.unwrap_or(u64::MAX)) {
            self.backend.send(Command::StopCover);
        }
        self.backend.send(Command::Unload(project.to_owned()));
    }
}

/// The tab in front after the one at `closed` is gone and `left` remain: the same project, or
/// the one that takes the closed one's place, so its close button comes under the pointer.
pub(crate) fn front_after(front: Option<usize>, closed: usize, left: usize) -> Option<usize> {
    let front = front?;
    let front = if front > closed { front - 1 } else { front };
    Some(front.min(left.checked_sub(1)?))
}
