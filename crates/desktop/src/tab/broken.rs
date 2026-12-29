//! A project that made the app panic. The tab lets go of everything that was made of it, says
//! so where its board was, and tries again when the user or a new revision asks for it.
use super::{Board, Document, Model, Tab};
use crate::{
    guard::{guarded, reach, Fault},
    layers::Layers,
};
use std::sync::Arc;

const TEXT: &str = "FAgent ran into an error with it. Your other tabs are not affected.";

#[derive(Default)]
pub(super) struct Broken {
    /// What to try again.
    document: Option<Arc<Document>>,
}

impl Tab {
    /// Runs `work` on the project. After a panic the tab is broken, and until it is mended there
    /// is nothing to work on.
    pub(super) fn guard<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> Option<T> {
        if self.broken.is_some() {
            return None;
        }
        let done = guarded("a tab", || {
            self.reach(Fault::Tab);
            work(self)
        });
        if done.is_err() {
            self.fail();
        }
        done.ok()
    }

    /// The place of a [`Fault`], which only a project that is shown can cause.
    pub(crate) fn reach(&self, fault: Fault) {
        if !self.is_broken() {
            reach(fault, &self.project);
        }
    }

    pub fn is_broken(&self) -> bool {
        self.broken.is_some()
    }

    /// The project made the app panic. Page and camera stay for the next try; the selection goes,
    /// as what is told of it may be the cause.
    pub fn fail(&mut self) {
        self.name = self.name().to_owned();
        let shown = self.document.take();
        let document = self.incoming.take().or(shown);
        let loader = std::mem::take(&mut self.loader);
        self.released.extend(loader.into_images());
        let model = std::mem::replace(&mut self.model, Model::new());
        // It was left in the middle of something.
        let _ = guarded("an engine that is let go of", || drop(model));
        self.layers = Layers::default();
        self.board = Board::default();
        self.steering.stop();
        self.selection = None;
        self.error = Some(TEXT.into());
        self.broken = Some(Broken { document });
        self.content += 1;
    }

    /// Begins again with what the tab had, unless something newer came.
    pub(super) fn mend(&mut self) {
        let Some(broken) = self.broken.take() else {
            return;
        };
        self.error = None;
        if self.incoming.is_none() {
            self.incoming = broken.document;
        }
    }
}
