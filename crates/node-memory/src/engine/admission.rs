//! What a load leaves for later, on a thread of the adapter: the facts the delta rules
//! start from, and the full validation of the stored revision, where it is wanted. Stored
//! data that fails it is served like any other; the failure is counted, logged and
//! returned. Batches are judged on their delta only: a stored defect matters only when a
//! batch's closure reaches it.
use super::{HotProject, Stats};
use fagent_scene_input::validate::Candidate;
use fagent_scene_input::{bench_phase::time, Result, StorageError};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

/// The full validation of one published revision.
#[derive(Debug, Clone)]
pub struct Checked {
    pub revision: u64,
    /// The first rule it breaks. Its message can hold content of the project.
    pub result: Result<()>,
}

impl HotProject {
    /// Computes what the first batch needs of the whole project (the sizes of its
    /// components). A batch that comes earlier waits for this, or does it itself.
    pub fn prepare(&self) {
        self.handle.state().facts();
    }

    /// Validates the published revision in full: seconds and several times the project's
    /// memory for a large one. It holds no lock, so batches and reads go on. `None` when it
    /// was given up because the project moved on or `wanted` turned false.
    pub fn validate(&self, wanted: &dyn Fn() -> bool) -> Option<Checked> {
        self.validate_by(wanted, |candidate, wanted| candidate.validate_while(wanted))
    }

    fn validate_by(
        &self,
        wanted: &dyn Fn() -> bool,
        validate: impl FnOnce(&Candidate, &dyn Fn() -> bool) -> Option<Result<()>>,
    ) -> Option<Checked> {
        let start = self.handle.now();
        let view = self.view();
        let revision = view.metadata().revision;
        let candidate = Candidate::from_snapshot(&view.to_snapshot());
        // A held view would keep an idle project from being dropped.
        drop(view);
        let wanted = || self.handle.published_revision() == revision && wanted();
        let result = time("memory.validate", || validate(&candidate, &wanted))?;
        if !wanted() {
            return None;
        }
        let micros = self.handle.now().saturating_sub(start).as_micros() as u64;
        self.stats
            .admission_micros
            .fetch_add(micros, Ordering::Relaxed);
        Stats::bump(&self.stats.admissions);
        if let Err(error) = &result {
            Stats::bump(&self.stats.admission_failures);
            eprintln!("{}", event(self.id(), error));
        }
        Some(Checked { revision, result })
    }
}

/// The log line of a failed validation: ids and codes only, never the error message
/// or property content.
pub(crate) fn event(project: &str, error: &StorageError) -> Value {
    json!({
        "event": "node_memory_admission",
        "project": project,
        "code": error.code,
        "field": error.field.as_deref().map(field_head),
        "node": error.node.as_ref().and_then(|n| n.node_id.as_deref()),
    })
}

/// The fixed leading segment of an error field (`props`, `states`, `links`, ...).
/// Later segments can be names the user wrote (`props.{unknown key}`,
/// `props.overrides.{target}`, `states[{name}]`, `layout.{key}`), which are content
/// and stay out of logs.
fn field_head(field: &str) -> &str {
    field.split(['.', '[']).next().unwrap_or_default()
}

#[cfg(test)]
#[path = "admission_tests.rs"]
mod tests;
