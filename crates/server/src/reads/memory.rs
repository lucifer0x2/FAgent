//! The snapshot a tree or find read runs on.
//!
//! Scoped reads of the latest revision (`get_design_context` by frameId,
//! `get_subtree` by nodeId, `get_outline`/`find_nodes` by nodeId or frameId) ask
//! storage for a scoped snapshot, which holds a published whole-project node-memory
//! view when memory is current. The same readers run on it. A reader error in memory is
//! retried on the database snapshot, so memory never fails a read that path serves.
//! Project-wide outline/find, resource lists and viewport preparation use the same
//! revision-bound capability. The retry reads the same revision and keeps the deadline of
//! `waitMs`, so it finds the jobs the first attempt made and waits no second time. Explicit
//! `revision` reads keep the full database path at the latest revision; an earlier one is
//! rebuilt by storage (`revision_snapshot`) within its window and read with fresh indexes,
//! never cached.
use super::{find, pagination, tree, viewports, ReadRequest};
use crate::{error::Result, state::AppState};
use fagent_storage::SharedSnapshot;
use serde_json::Value;
use tokio::time::Instant;

pub(super) async fn read(state: &AppState, name: &str, req: ReadRequest) -> Result<Value> {
    let deadline = viewports::deadline(&req);
    let Some(target) = target(name, &req) else {
        let shared = match req.revision {
            Some(revision) => at_revision(state, &req.project_id, revision).await?,
            None => database(state, &req.project_id).await?,
        };
        return run(state, name, req, &shared, deadline).await;
    };
    let source = state
        .db({
            let id = req.project_id.clone();
            move |store| store.scoped_snapshot(&id, &target)
        })
        .await?;
    if !source.from_memory {
        return run(state, name, req, &source.shared, deadline).await;
    }
    let memory = run(state, name, req.clone(), &source.shared, deadline).await;
    if memory.is_ok() {
        return memory;
    }
    state.store.memory_read_failed();
    let revision = source.shared.snapshot.revision;
    let shared = match at_revision(state, &req.project_id, revision).await {
        // Commits meanwhile have taken it out of reach: a new read, as on a repeated call.
        Err(e) if e.0.code == "REVISION_UNAVAILABLE" => database(state, &req.project_id).await?,
        same => same?,
    };
    run(state, name, req, &shared, deadline).await
}

/// The same read on the database snapshot only, as the memory differential
/// compares it.
#[cfg(test)]
pub(super) async fn read_database(state: &AppState, name: &str, req: ReadRequest) -> Result<Value> {
    let shared = match req.revision {
        Some(revision) => at_revision(state, &req.project_id, revision).await?,
        None => database(state, &req.project_id).await?,
    };
    let deadline = viewports::deadline(&req);
    run(state, name, req, &shared, deadline).await
}

/// The scope ID of a read memory may serve, or `None` for the database path.
fn target(name: &str, req: &ReadRequest) -> Option<String> {
    if req.revision.is_some() {
        return None;
    }
    let id = match (name, &req.node_id, &req.frame_id) {
        ("get_design_context", None, Some(id)) | ("get_subtree", Some(id), None) => id,
        ("get_outline" | "find_nodes", Some(id), None)
        | ("get_outline" | "find_nodes", None, Some(id)) => id,
        ("get_outline" | "find_nodes", None, None) => return Some(String::new()),
        ("list_tokens" | "list_styles" | "list_assets" | "list_fonts", _, _) => {
            return Some(String::new())
        }
        _ => return None,
    };
    Some(id.clone())
}

/// The latest revision from the database only, never from node memory.
async fn database(state: &AppState, project: &str) -> Result<SharedSnapshot> {
    let id = project.to_owned();
    state.db(move |store| store.shared_database(&id)).await
}

/// One tree or find read on `shared`, the same on memory views and database snapshots. It
/// waits for viewports until `deadline`.
async fn run(
    state: &AppState,
    name: &str,
    req: ReadRequest,
    shared: &SharedSnapshot,
    deadline: Option<Instant>,
) -> Result<Value> {
    if name.starts_with("list_") {
        return super::list(state, &shared.snapshot, name, req);
    }
    if name == "find_nodes" {
        return find::read_shared(shared, req);
    }
    let (scope, offset) = pagination::scope(&shared.snapshot, name, &req)?;
    let computed = if name == "get_design_context" {
        viewports::compute(state, shared, &req, deadline).await?
    } else {
        None
    };
    tree::read_shared(shared, name, req, scope, offset, computed)
}

/// The latest database snapshot when `revision` is the latest, else the past snapshot
/// storage rebuilds (or its `REVISION_UNAVAILABLE`).
async fn at_revision(state: &AppState, project: &str, revision: u64) -> Result<SharedSnapshot> {
    let latest = database(state, project);
    let at = super::snapshot_at(state, project, revision, latest, |s| s.snapshot.revision);
    Ok(match at.await? {
        super::At::Latest(shared) => shared,
        super::At::Past(snapshot) => SharedSnapshot::past(snapshot),
    })
}
