//! What is selected, for agents that ask (`get_selection`): the UI thread writes it down, and a
//! thread of the in-process server reads it. Neither waits for the other.
use fagent_server::embed::{Selection, SelectionProvider};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone, Default)]
pub struct Selected(Arc<Mutex<Selection>>);

impl Selected {
    pub fn tell(&self, selection: Selection) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = selection;
    }

    pub fn told(&self) -> Selection {
        let told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        told.clone()
    }

    pub fn provider(&self) -> SelectionProvider {
        let selected = self.clone();
        Arc::new(move || selected.told())
    }
}
