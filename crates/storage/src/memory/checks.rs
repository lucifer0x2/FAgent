//! What a load leaves for later, on a thread of its own, so that whoever waits for the project
//! has it at once: the facts its first batch needs, and the full validation where the host
//! wants it. That one takes several times the memory of the project, so only one runs at a
//! time, and it ends early when its project moves on or leaves memory.
use super::{Inner, Memory};
use crate::StorageError;
use fagent_node_memory::{HotProject, LoadId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;

/// Stored data that breaks a rule. The project is served all the same.
#[derive(Debug, Clone)]
pub struct Finding {
    pub project_id: String,
    pub revision: u64,
    /// The first broken rule, with its node where it has one. The message can hold content of
    /// the project: show it to the user, never log it.
    pub error: StorageError,
}

/// Told on the thread of the validation.
pub type FindingListener = Arc<dyn Fn(&Finding) + Send + Sync>;

#[derive(Default)]
pub(super) struct Checks {
    /// Held by the validation that runs.
    turn: Mutex<()>,
    /// By project, with the load it is about.
    found: Mutex<HashMap<String, (LoadId, Finding)>>,
    listener: Mutex<Option<FindingListener>>,
}

impl Checks {
    /// The project leaves memory.
    pub(super) fn forget(&self, project: &str) {
        lock(&self.found).remove(project);
    }
}

impl Memory {
    /// Whether every load from now on is validated in full. Turning it on also validates the
    /// projects in memory: they have been loaded without.
    pub fn set_validate_on_load(&self, on: bool) {
        let engine = &self.inner.engine;
        let was = engine.validates_on_load();
        engine.set_validate_on_load(on);
        if !on || was {
            return;
        }
        let projects = engine.projects().into_iter();
        let loads: Vec<_> = projects
            .filter_map(|project| {
                let load = engine.resident(&project.project_id)?;
                Some((project.project_id, load))
            })
            .collect();
        if loads.is_empty() {
            return;
        }
        let later = Later::of(self);
        spawn(move || {
            for (project, load) in loads {
                later.validate(&project, load);
            }
        });
    }

    /// Who hears of findings from now on, instead of the one before.
    pub fn on_finding(&self, listener: FindingListener) {
        *lock(&self.inner.checks.listener) = Some(listener);
    }

    /// What the validation of the project in memory found, while it is at that revision.
    pub fn finding(&self, project: &str) -> Option<Finding> {
        let engine = &self.inner.engine;
        let (load, finding) = lock(&self.inner.checks.found).get(project).cloned()?;
        let current = engine.resident(project) == Some(load)
            && engine.published_revision(project) == Some(finding.revision);
        current.then_some(finding)
    }

    /// Starts what is left to do for a project that was just loaded.
    pub(super) fn loaded(&self, project: &HotProject) {
        let validate = self.inner.engine.validates_on_load();
        let (project, later) = (project.clone(), Later::of(self));
        spawn(move || {
            project.prepare();
            let (id, load) = (project.id().to_owned(), project.load_id());
            // Nothing of an unloaded project stays while this waits for its turn.
            drop(project);
            if validate {
                later.validate(&id, load);
            }
        });
    }
}

/// Without it the first batch computes the facts itself, and nothing is validated.
fn spawn(work: impl FnOnce() + Send + 'static) {
    let thread = thread::Builder::new().name("fagent-load".into());
    if let Err(error) = thread.spawn(work) {
        eprintln!("fagent-load: {error}");
    }
}

/// Node memory as that thread sees it: the storage may close meanwhile.
struct Later {
    memory: Weak<Inner>,
    checks: Arc<Checks>,
}

impl Later {
    fn of(memory: &Memory) -> Self {
        Self {
            memory: Arc::downgrade(&memory.inner),
            checks: memory.inner.checks.clone(),
        }
    }

    fn validate(&self, id: &str, load: LoadId) {
        let _turn = lock(&self.checks.turn);
        let wanted = || {
            let memory = self.memory.upgrade();
            memory.is_some_and(|memory| {
                memory.engine.validates_on_load() && memory.engine.resident(id) == Some(load)
            })
        };
        if !wanted() {
            return;
        }
        let project = self.memory.upgrade().and_then(|m| m.engine.project(id));
        let Some(project) = project.filter(|project| project.load_id() == load) else {
            return;
        };
        let Some(checked) = project.validate(&wanted) else {
            return;
        };
        let mut found = lock(&self.checks.found);
        let Err(error) = checked.result else {
            found.remove(id);
            return;
        };
        let finding = Finding {
            project_id: id.to_owned(),
            revision: checked.revision,
            error,
        };
        found.insert(id.to_owned(), (load, finding.clone()));
        drop(found);
        let listener = lock(&self.checks.listener).clone();
        if let Some(tell) = listener {
            tell(&finding);
        }
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}
