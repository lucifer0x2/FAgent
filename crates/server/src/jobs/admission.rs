//! Admit prepared work under one lock, with atomic capacity checks for page batches.
use super::{
    prepared::Prepared,
    queue::{Priority, Work, DIRECT_CAP},
    Entry, Jobs, Table,
};
use crate::error::{ApiError, Result};
use fagent_storage::SharedSnapshot;
use serde_json::{json, Value};

/// Which existing record of the same work answers a request instead of a new job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reuse {
    /// Any record, a failed one included: a context read reports it, never retries it.
    Any,
    /// Pending, or ready with its PNG: `render_frame`, exports and prerenders retry the rest.
    Clean,
    /// Ready with a computed scene, at any output scale and even when painting it failed:
    /// `inspect_layout` reads bounds, which no scale or paint error changes. Else pending.
    Scene,
}

impl Reuse {
    fn accepts(self, entry: &Entry, key: &str, scene: &str) -> bool {
        let failed = entry.value["status"] == "failed";
        match self {
            Self::Any => entry.key == key,
            Self::Clean => entry.key == key && !failed && entry.value.get("error").is_none(),
            Self::Scene => entry.scene == scene && !failed && entry.value["kind"] != "export",
        }
    }

    /// Which accepted records come first; the newest of those with the same rank does.
    fn rank(self, entry: &Entry) -> u8 {
        match self {
            Self::Scene if entry.value["status"] == "ready" => {
                1 + u8::from(entry.value.get("error").is_none())
            }
            _ => 0,
        }
    }
}

impl Jobs {
    /// Every frame validates against the same snapshot before any job is admitted.
    pub(crate) async fn enqueue_shared_batch(
        &self,
        snapshot: &SharedSnapshot,
        requests: Vec<super::SceneRequest>,
    ) -> Result<Vec<Value>> {
        let prepared = requests
            .into_iter()
            .map(|request| Prepared::shared(snapshot, request, &self.config, None))
            .collect::<Result<Vec<_>>>()?;
        self.admit_batch(prepared).await
    }

    async fn admit_batch(&self, prepared: Vec<Prepared>) -> Result<Vec<Value>> {
        let mut table = self.table.lock().await;
        self.check_running()?;
        table.expire_exports();
        let new = prepared
            .iter()
            .filter(|p| table.cached(p, Reuse::Clean).is_none())
            .count();
        let promoted = prepared
            .iter()
            .filter_map(|p| table.cached(p, Reuse::Clean))
            .filter(|entry| {
                table
                    .queue
                    .is_background(entry.value["jobId"].as_str().unwrap_or_default())
            })
            .count();
        let joining = new + promoted;
        if joining > 0 && table.queue.direct_len() + joining > DIRECT_CAP {
            return Err(table.pace.queue_full(
                "Render queue cannot fit this batch; retry later",
                table.queue.direct_len() + 1,
            ));
        }
        let keep: Vec<_> = prepared
            .iter()
            .filter_map(|p| table.cached(p, Reuse::Clean))
            .filter_map(|entry| entry.value["jobId"].as_str().map(str::to_owned))
            .collect();
        table.reserve(new, &keep)?;
        let values = prepared
            .into_iter()
            .map(|p| table.admit(p, Reuse::Clean, Priority::Direct))
            .collect::<Result<Vec<_>>>()?;
        drop(table);
        let _ = self.doorbell.try_send(());
        Ok(values)
    }
}

#[cfg(test)]
#[path = "admission_tests.rs"]
mod tests;

impl Table {
    fn cached(&self, work: &Prepared, reuse: Reuse) -> Option<&Entry> {
        self.reusable(reuse, &work.key, &work.scene)
            .map(|index| &self.entries[index])
    }

    fn reusable(&self, reuse: Reuse, key: &str, scene: &str) -> Option<usize> {
        let entries = self.entries.iter().enumerate();
        let accepted = entries.filter(|(_, e)| reuse.accepts(e, key, scene));
        let best = accepted.max_by_key(|(index, e)| (reuse.rank(e), *index));
        best.map(|(index, _)| index)
    }

    fn queue_full(&self) -> ApiError {
        let ahead = self.queue.direct_len() + 1;
        self.pace
            .queue_full("Render queue is full; retry later", ahead)
    }

    pub(super) fn admit(
        &mut self,
        prepared: Prepared,
        reuse: Reuse,
        priority: Priority,
    ) -> Result<Value> {
        let Prepared {
            key,
            scene,
            input,
            overflow,
            project,
            revision,
            request,
            export,
        } = prepared;
        let direct = priority == Priority::Direct;
        if let Some(index) = self.reusable(reuse, &key, &scene) {
            let entry = &mut self.entries[index];
            let id = entry.value["jobId"].as_str().unwrap_or_default();
            // A prerender someone now waits for takes one of the requested renders' places.
            if direct && self.queue.is_background(id) && !self.queue.promote(id) {
                return Err(self.queue_full());
            }
            entry.requested |= direct;
            let value = entry.value.clone();
            // Whoever asks may come back for it by its ID, after others: it goes after those before it.
            if direct {
                let entry = self.entries.remove(index);
                self.entries.extend(entry);
            }
            return Ok(value);
        }
        let id = format!("job_{}", uuid::Uuid::new_v4().simple());
        let mut value = json!({"jobId":id,"status":"pending","projectId":project,"revision":revision,"frameId":request.frame_id,"sceneKey":key});
        if let Some(spec) = &export {
            value["kind"] = json!("export");
            value["nodeId"] = json!(spec.node_id);
        }
        let work = Work {
            text_overflow_intent: overflow.clone(),
            id,
            key: key.clone(),
            input,
            scale: request.scale,
            frame: (project, request.frame_id),
            export,
        };
        match priority {
            Priority::Direct => {
                self.make_room()?;
                if !self.queue.push_direct(work) {
                    return Err(self.queue_full());
                }
            }
            Priority::Background => {
                let dropped = self.queue.push_background(work);
                self.forget(&dropped);
                // Both tiers and the running job hold fewer than the table, so there is room.
                self.make_room()?;
            }
        }
        self.entries.push_back(Entry {
            key,
            scene,
            value: value.clone(),
            png: None,
            requested: direct,
            files: Vec::new(),
            overflow,
            typed: Value::Null,
            warnings: None,
            pictures: Default::default(),
        });
        Ok(value)
    }
}
