//! The end-of-batch delta rules of every staged batch, over the state itself, with the
//! [`Facts`] they carry from one revision to the next.
use super::ProjectState;
use crate::ops::Delta;
use fagent_scene_input::validate::delta::{facts, validate_batch, Batch, Facts};
use fagent_scene_input::{bench_phase::time, NodeKind, Result};
use std::sync::Arc;

impl ProjectState {
    /// The facts of this revision, computed over every instance on first use, once for
    /// all clones of it: who comes while another thread computes them waits for that.
    pub(crate) fn facts(&self) -> &Facts {
        self.facts.get_or_init(|| {
            time("memory.facts", || {
                let instances = self.store.iter().map(|(_, slot)| &slot.node);
                let instances = instances.filter(|n| n.kind == NodeKind::Instance);
                facts(&self.store, instances.map(|n| n.id.as_str()))
            })
        })
    }

    /// The end-of-batch rules of the batch that turned `self` into `next` (with
    /// `delta`), on the delta and its closure only; stores the facts of `next`.
    pub(super) fn validate_batch(&self, next: &mut ProjectState, delta: &Delta) -> Result<()> {
        let batch = Batch {
            nodes: &delta.nodes.upserted,
            deleted: &delta.nodes.deleted,
            notes: &delta.notes.upserted,
            tokens: &delta.tokens,
            styles: &delta.styles,
            max_nodes: self.limits.max_nodes,
        };
        let facts = validate_batch(&self.store, &next.store, &batch, self.facts())?;
        // A cell of its own: the one it was cloned with is the base's.
        next.facts = Arc::new(facts.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fagent_scene_input::{Operation, Snapshot};
    use serde_json::json;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A page with `frames` frames.
    fn state(frames: usize) -> ProjectState {
        let page = json!({"id":"p","kind":"page","parentId":null,"sortKey":0,"props":{}});
        let frame = |n: usize| {
            let props = json!({"width":9,"height":9});
            json!({"id":format!("f{n}"),"kind":"frame","parentId":"p","sortKey":n,"props":props})
        };
        let nodes: Vec<_> = [page].into_iter().chain((0..frames).map(frame)).collect();
        let snapshot: Snapshot = serde_json::from_value(json!({
            "schemaVersion":4,"projectId":"proj","slug":"s","name":"n","revision":1,
            "nodes":nodes,"tokens":[],"styles":[],"assets":[],"fonts":[],"notes":[],
            "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"},
        }))
        .unwrap();
        ProjectState::from_snapshot(snapshot).unwrap()
    }

    #[test]
    fn a_batch_waits_for_the_facts_on_their_way_and_starts_from_them() {
        let state_at_load = state(1);
        let mut writer = state_at_load.clone();
        // Recognizable: no second computation could come to this total.
        let marked = state(500).facts().clone();
        let (began, begun) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let create: Operation = serde_json::from_value(json!({"op":"create_node","id":"new",
            "kind":"rectangle","parentId":"f0","props":{"width":1,"height":1}}))
        .unwrap();
        std::thread::scope(|scope| {
            let state = &state_at_load;
            scope.spawn(move || {
                state.facts.get_or_init(|| {
                    began.send(()).unwrap();
                    wait.recv().unwrap();
                    marked
                });
            });
            begun.recv().unwrap();
            let batch = scope.spawn(|| writer.apply(&[create]).unwrap());
            std::thread::sleep(Duration::from_millis(100));
            assert!(!batch.is_finished(), "it computed them itself");
            go.send(()).unwrap();
            batch.join().unwrap();
        });
        assert_eq!(state_at_load.facts().total(), 501);
        assert_eq!(
            writer.facts().total(),
            502,
            "one node more than the marked ones"
        );
    }
}
