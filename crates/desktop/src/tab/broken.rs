//! A project that made the app panic. The tab lets go of everything that was made of it, says
//! so where its board was, and tries again when the user asks for it or a new revision comes, up
//! to a number of times.
use super::{Board, Document, Model, Tab};
use crate::{
    guard::{guarded, reach, Fault},
    layers::Layers,
};
use std::{sync::Arc, time::Instant};

/// So many panics within a minute, and only the user tries again: every one takes the GPU half
/// and its pictures along, and an agent may commit all the time.
const PANICS: usize = 3;

const TEXT: &str = "FAgent ran into an error with it. Your other tabs are not affected.";

#[derive(Default)]
pub(super) struct Broken {
    /// What to try again.
    document: Option<Arc<Document>>,
    /// A new revision is no reason to.
    is_given_up: bool,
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
        let model = std::mem::replace(&mut self.model, Model::for_board());
        // It was left in the middle of something.
        let _ = guarded("an engine that is let go of", || drop(model));
        self.layers = Layers::default();
        self.board = Board::default();
        self.steering.stop();
        self.selection = None;
        self.sought = None;
        self.error = Some(TEXT.into());
        let is_given_up = self.panics.add(Instant::now()) >= PANICS;
        self.broken = Some(Broken {
            document,
            is_given_up,
        });
        self.content += 1;
    }

    /// Keeps a new revision for the user's next try when the tab does not try by itself any more;
    /// else gives it back.
    pub(super) fn put_by(&mut self, document: Arc<Document>) -> Option<Arc<Document>> {
        match &mut self.broken {
            Some(broken) if broken.is_given_up => {
                broken.document = Some(document);
                None
            }
            _ => Some(document),
        }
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
