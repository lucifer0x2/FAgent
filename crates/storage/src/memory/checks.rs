//! What a load leaves for later, on a thread of its own, so that whoever waits for the project
//! has it at once: the facts its first batch needs, and the full validation where the host
//! wants it. That one takes several times the memory of the project, so only one runs at a
//! time, and it ends early when its project moves on or leaves memory. A project that node memory
//! refuses to load never gets that far: where the host wants the validation, the refusal is told
//! in its place.
use super::identity::Tag;
use super::{Inner, Memory};
use crate::{SnapshotCacheIdentity, StorageError};
use fagent_node_memory::{HotProject, LoadId};
use serde_json::json;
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

/// Told on a thread of its own or that of the validation.
pub type FindingListener = Arc<dyn Fn(&Finding) + Send + Sync>;

#[derive(Default)]
pub(super) struct Checks {
    /// Held by the validation that runs.
    turn: Mutex<()>,
    /// By project, with the load it is about; without one, node memory refused the project.
    found: Mutex<HashMap<String, (Option<LoadId>, Finding)>>,
    listener: Mutex<Option<FindingListener>>,
}

impl Checks {
    /// The project leaves memory.
    pub(super) fn forget(&self, project: &str) {
        lock(&self.found).remove(project);
    }

    fn tell(&self, finding: &Finding) {
        let listener = lock(&self.listener).clone();
        if let Some(tell) = listener {
            tell(finding);
        }
    }

    /// The log gets IDs and codes only: the message can hold content of the project, and so can
    /// a node ID that nothing has checked.
    fn tell_refused(&self, refused: &Finding) {
        let (project, code) = (&refused.project_id, &refused.error.code);
        let event = json!({"event":"node_memory_refused","project":project,"code":code});
        eprintln!("{event}");
        self.tell(refused);
    }
}

impl Memory {
    /// Whether every load from now on is validated in full. Turning it on also validates the
    /// projects in memory, which have been loaded without, and tells of those that were refused.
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
        let refused: Vec<_> = {
            let found = lock(&self.inner.checks.found);
            let refused = found.iter().filter(|(_, (load, _))| load.is_none());
            refused.map(|(project, _)| project.clone()).collect()
        };
        let refused = refused.iter().filter_map(|project| self.finding(project));
        let refused: Vec<_> = refused.collect();
        if loads.is_empty() && refused.is_empty() {
            return;
        }
        let later = Later::of(self);
        spawn(move || {
            for finding in &refused {
                later.checks.tell_refused(finding);
            }
            for (project, load) in loads {
                later.validate(&project, load);
            }
        });
    }

    /// Who hears of findings from now on, instead of the one before.
    pub fn on_finding(&self, listener: FindingListener) {
        *lock(&self.inner.checks.listener) = Some(listener);
    }

    /// What the validation of the project in memory found, while it is at that revision, or why
    /// memory does not take the project.
    pub fn finding(&self, project: &str) -> Option<Finding> {
        let engine = &self.inner.engine;
        let (load, finding) = lock(&self.inner.checks.found).get(project).cloned()?;
        let revision = finding.revision;
        let is_refused = |tag: &Tag| tag.failed && tag.revision == revision;
        let current = match load {
            Some(load) => {
                engine.resident(project) == Some(load)
                    && engine.published_revision(project) == Some(revision)
            }
            None => {
                engine.validates_on_load()
                    && self.inner.tags.lock().get(project).is_some_and(is_refused)
            }
        };
        current.then_some(finding)
    }

    /// Node memory refused a project, which was just tagged so: later reads and batches do not
    /// try it again. No validation gets to see the worst damage there is, so this is its finding.
    pub(super) fn refused(&self, identity: &SnapshotCacheIdentity, error: StorageError) {
        let finding = Finding {
            project_id: identity.project_id.clone(),
            revision: identity.revision,
            error,
        };
        let checks = self.inner.checks.clone();
        // Also where nobody wants to hear of it yet.
        let kept = (None, finding.clone());
        lock(&checks.found).insert(finding.project_id.clone(), kept);
        if self.inner.engine.validates_on_load() {
            // A batch holds the lock of its database here.
            spawn(move || checks.tell_refused(&finding));
        }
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
        found.insert(id.to_owned(), (Some(load), finding.clone()));
        drop(found);
        self.checks.tell(&finding);
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}
