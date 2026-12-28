//! What a host sees and decides about the projects in RAM: which there are and how large, that
//! one leaves, and the sweep that its timer runs. Nothing here touches the database.
use super::Memory;
use crate::StorageBackend;
use std::sync::{Arc, Weak};

/// One project node memory holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResidentProject {
    pub project_id: String,
    /// Estimated heap bytes of its nodes and indexes, within 5 % for 1k to 44k nodes. Tokens,
    /// styles, assets and notes are not counted: about 3.5 MB for 1,000 tokens, 200 styles and
    /// 500 notes. The footprint of the process falls later than this: the system takes freed
    /// pages back when it needs them.
    pub bytes: u64,
}

/// The projects node memory holds, by ID.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResidentMemory {
    pub projects: Vec<ResidentProject>,
    /// The sum over `projects`.
    pub total_bytes: u64,
}

impl Memory {
    /// Waits for no batch and refreshes no access time: a caller may ask every second.
    pub fn resident_memory(&self) -> ResidentMemory {
        let projects: Vec<_> = (self.inner.engine.projects().into_iter())
            .map(|project| ResidentProject {
                project_id: project.project_id,
                bytes: project.estimated_bytes as u64,
            })
            .collect();
        ResidentMemory {
            total_bytes: projects.iter().map(|project| project.bytes).sum(),
            projects,
        }
    }

    /// Applies the idle time and the budget now.
    pub fn expire(&self) {
        self.inner.engine.expire();
    }
}

/// Lets a host's timer apply the idle time and the budget while nobody reads or writes,
/// without keeping the storage open: see [`crate::Storage::memory_sweep`].
#[derive(Clone)]
pub struct MemorySweep(Weak<dyn StorageBackend>);

impl MemorySweep {
    pub(crate) fn new(backend: &Arc<dyn StorageBackend>) -> Self {
        Self(Arc::downgrade(backend))
    }

    /// One sweep; false when the storage is closed and the timer can end. Call it on a
    /// blocking worker: it frees what it drops, and closes the storage when everybody else
    /// let go of it meanwhile.
    pub fn run(&self) -> bool {
        let backend = self.0.upgrade();
        if let Some(backend) = &backend {
            backend.expire_memory();
        }
        backend.is_some()
    }
}
