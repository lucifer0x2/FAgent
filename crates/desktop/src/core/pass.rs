//! One pass over the shell, and what is left when it or the drawing after it panics: the tab in
//! front takes the blame, once. What was in the making is dropped; the window makes egui and the
//! GPU half anew.
use super::Core;
use crate::{
    guard::{guarded, Panic},
    ui::Action,
};

/// What one pass gives.
pub struct Pass {
    pub output: egui::FullOutput,
    pub actions: Vec<Action>,
    /// Where the board is, when one is in front.
    pub canvas: Option<egui::Rect>,
}

/// The tab whose project was on screen ([`crate::tab::Tab::id`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Front(u64);

impl Core {
    /// Who answers for a panic from now on; `None` where no project is in front.
    pub fn front(&self) -> Option<Front> {
        let tab = self.tabs.get(self.active?)?;
        let answers = self.ui.settings.is_none() && !tab.is_broken();
        answers.then(|| Front(tab.id()))
    }

    /// Marks the project in front as broken after `panic`, or gives that back: with nobody to
    /// blame, the next frame would only panic again.
    pub fn blame(&mut self, front: Option<Front>, panic: Panic) -> Result<(), Panic> {
        let is_front = |tab: &&mut crate::tab::Tab| front == Some(Front(tab.id()));
        match self.tabs.iter_mut().find(is_front) {
            Some(tab) => {
                tab.fail();
                Ok(())
            }
            None => Err(panic),
        }
    }

    /// Runs one egui pass over the shell. `None` after a panic that the tab in front takes;
    /// `context` is in the middle of a pass then, and cannot be used again.
    pub fn pass(
        &mut self,
        context: &egui::Context,
        input: egui::RawInput,
    ) -> Result<Option<Pass>, Panic> {
        let front = self.front();
        let mut actions = Vec::new();
        let mut canvas = None;
        let run = guarded("the window's contents", || {
            context.run_ui(input, |ui| canvas = self.build(ui, &mut actions))
        });
        match run {
            Ok(output) => Ok(Some(Pass {
                output,
                actions,
                canvas,
            })),
            Err(panic) => self.blame(front, panic).map(|()| None),
        }
    }
}
