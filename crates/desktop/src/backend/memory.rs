//! Tells the window what the projects in RAM take: at once after something that can change it,
//! else about once a second while the list is on screen and rarely while only the total is.
//! Nothing is sent that would look the same, and nothing is read while the window is hidden.
use super::{Message, Notify};
use crate::{
    memory::{Usage, Watched},
    source::Source,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{watch as state, Notify as Signal},
    task::JoinHandle,
    time::sleep,
};

const OFTEN: Duration = Duration::from_secs(1);
/// Agents load projects by reading them, and idle ones leave, without a word to the app.
const RARELY: Duration = Duration::from_secs(15);

pub(super) struct Meter {
    watched: state::Sender<Watched>,
    changed: Arc<Signal>,
    /// What the window has.
    sent: Arc<Mutex<Option<Usage>>>,
    task: Option<JoinHandle<()>>,
}

impl Meter {
    pub(super) fn new() -> Self {
        Self {
            watched: state::Sender::new(Watched::Nothing),
            changed: Arc::default(),
            sent: Arc::default(),
            task: None,
        }
    }

    /// What is on screen now.
    pub(super) fn watch(&self, watched: Watched) {
        self.watched.send_replace(watched);
    }

    /// Wakes the meter: something may have changed.
    pub(super) fn signal(&self) -> Arc<Signal> {
        self.changed.clone()
    }

    /// Continues on `source`, unless its projects are in another process.
    pub(super) fn follow(&mut self, source: Arc<dyn Source>, notify: Notify) {
        self.end();
        if source.memory().is_none() {
            return;
        }
        let (watched, changed) = (self.watched.subscribe(), self.changed.clone());
        let sent = self.sent.clone();
        self.task = Some(tokio::spawn(run(source, watched, changed, sent, notify)));
    }

    /// Lets go of the source, whose projects the window forgets.
    pub(super) fn stop(&mut self) {
        self.end();
        // Not emptied: the task may be in the middle of a look, and fill it again.
        self.sent = Arc::default();
    }

    fn end(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.end();
    }
}

async fn run(
    source: Arc<dyn Source>,
    mut watched: state::Receiver<Watched>,
    changed: Arc<Signal>,
    sent: Arc<Mutex<Option<Usage>>>,
    notify: Notify,
) {
    loop {
        let now = *watched.borrow_and_update();
        let pause = match now {
            Watched::Nothing => None,
            Watched::Total => Some(RARELY),
            Watched::Projects => Some(OFTEN),
        };
        if pause.is_some() {
            tell(&*source, now, &sent, &notify);
        }
        tokio::select! {
            look = watched.changed() => if look.is_err() { return },
            () = changed.notified(), if pause.is_some() => {}
            () = sleep(pause.unwrap_or_default()), if pause.is_some() => {}
        }
    }
}

fn tell(source: &dyn Source, watched: Watched, sent: &Mutex<Option<Usage>>, notify: &Notify) {
    let Some(memory) = source.memory() else {
        return;
    };
    let usage = Usage::new(memory);
    let mut sent = sent.lock().expect("meter lock");
    if watched.differs(sent.as_ref(), &usage) {
        *sent = Some(usage.clone());
        notify(Message::Memory(usage));
    }
}

/// `notify`, waking the meter after every message that comes with a change of what is in RAM: a
/// project was read for a tab, a cover or an export, or an agent committed.
pub(super) fn heard(notify: Notify, signal: Arc<Signal>) -> Notify {
    Arc::new(move |message| {
        let changes = matches!(
            message,
            Message::Snapshot { .. }
                | Message::Projects(_)
                | Message::Exported { .. }
                | Message::Cover { last: true, .. }
        );
        notify(message);
        if changes {
            signal.notify_one();
        }
    })
}

#[cfg(test)]
mod tests;
