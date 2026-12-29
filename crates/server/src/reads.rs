mod animated;
pub(crate) mod changes;
mod compact;
mod diagnostics;
mod find;
mod index;
mod instances;
mod memory;
#[cfg(test)]
mod memory_diff;
#[cfg(test)]
mod memory_verify;
mod navigation;
mod notes;
pub(crate) mod pagination;
mod path_data;
#[cfg(test)]
mod scoped_tree_bounds_tests;
#[cfg(test)]
pub(crate) mod scoped_tree_fixture;
#[cfg(test)]
mod scoped_tree_tests;
mod states;
#[cfg(test)]
mod stored_corruption_tests;
pub(crate) mod targets;
mod too_large;
#[cfg(test)]
mod traversal_tests;
mod tree;
mod tree_authored;
mod tree_legacy;
mod tree_navigation;
mod tree_nodes;
mod tree_ocd;
mod tree_resources;
#[cfg(test)]
mod tree_work;
mod viewports;
use crate::{error::Result, state::AppState};
use fagent_storage::SharedSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Semaphore, SemaphorePermit};

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ReadRequest {
    project_id: String,
    node_id: Option<String>,
    frame_id: Option<String>,
    depth: Option<usize>,
    limit: Option<usize>,
    budget: Option<usize>,
    ids: Option<Vec<String>>,
    properties: Option<Vec<String>>,
    viewport: Option<Value>,
    viewports: Option<Vec<viewports::Viewport>>,
    theme: Option<String>,
    cursor: Option<String>,
    revision: Option<u64>,
    // find_nodes only. Skipped when absent so older tools keep their cursor scope hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kinds: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_id: Option<String>,
    // Shapes each match, never the list of matches, so a cursor does not bind it.
    #[serde(default, skip_serializing)]
    paths: Option<find::Paths>,
    // get_design_context only; false is normalized to absent so the default scope hash holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compact: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    node_format: Option<NodeFormat>,
    // get_design_context only; "open" (the default) is normalized to absent, like compact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<notes::Filter>,
    // get_design_context and find_nodes; "reference" (the default) is normalized to absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instances: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    states_mode: Option<String>,
    // get_design_context with viewports only. Never part of a cursor: it changes when a page
    // answers, not what it holds.
    #[serde(default, skip_serializing)]
    wait_ms: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
enum NodeFormat {
    Rows,
    Ocd,
}

pub async fn read(state: &AppState, name: &str, args: Value) -> Result<Value> {
    let req = request(name, args)?;
    memory::read(state, name, req).await
}

/// [`read`] on the database snapshot only, never on a node-memory view.
#[cfg(test)]
pub(crate) async fn read_database(state: &AppState, name: &str, args: Value) -> Result<Value> {
    let req = request(name, args)?;
    memory::read_database(state, name, req).await
}

/// `REVISION_UNAVAILABLE` from a tool that serves the latest revision only (`export_nodes`,
/// the HTTP scene routes): the error names it (`currentRevision`).
pub(crate) fn revision_unavailable(requested: u64, current: u64) -> crate::ApiError {
    let mut error = crate::ApiError::new(
        "REVISION_UNAVAILABLE",
        &format!("Revision {requested} is unavailable: only the latest revision ({current}) can be read or rendered by this tool; omit revision or pass {current}"),
    );
    error.0.current_revision = Some(current);
    error.0.field = Some("revision".into());
    error
}

/// `REVISION_UNAVAILABLE` for a read or render outside the rewind window of storage:
/// the error names the usable range (`oldestRevision`..=`currentRevision`).
pub(crate) fn revision_outside_window(
    requested: u64,
    current: u64,
    oldest: u64,
) -> crate::ApiError {
    let range = match oldest == current {
        true => format!("only the latest revision ({current})"),
        false => format!("revisions {oldest}–{current}"),
    };
    let mut error = crate::ApiError::new(
        "REVISION_UNAVAILABLE",
        &format!("Revision {requested} is unavailable: {range} can be read or rendered (at most {} commits back, never before a migration or bundle restore); omit revision for the latest", fagent_storage::MAX_REWIND_COMMITS),
    );
    error.0.current_revision = Some(current);
    error.0.field = Some("revision".into());
    error.with_detail("oldestRevision", json!(oldest))
}

/// What a read or render of an explicit revision runs on.
// One value per call, moved once to the caller: boxing it would only add an allocation.
#[allow(clippy::large_enum_variant)]
pub(crate) enum At<T> {
    /// The caller's usual latest-revision capability.
    Latest(T),
    /// The full snapshot storage rebuilt (Task 39).
    Past(fagent_storage::Snapshot),
}

/// `latest` when `revision` is the latest one, else the past snapshot storage rebuilds
/// (or `REVISION_UNAVAILABLE` naming the usable range). The latest revision is probed
/// from project metadata, so node memory is never loaded just to compare revisions, and
/// `latest` (a lazy future) runs only then; a commit landing in between falls back to
/// the rebuild.
pub(crate) async fn snapshot_at<T>(
    state: &AppState,
    project: &str,
    revision: u64,
    latest: impl std::future::Future<Output = Result<T>>,
    revision_of: impl Fn(&T) -> u64,
) -> Result<At<T>> {
    match latest_at(state, project, revision, latest, revision_of).await? {
        Some(latest) => Ok(At::Latest(latest)),
        None => past(state, project, revision).await.map(At::Past),
    }
}

/// `latest` when `revision` is the latest one.
async fn latest_at<T>(
    state: &AppState,
    project: &str,
    revision: u64,
    latest: impl std::future::Future<Output = Result<T>>,
    revision_of: impl Fn(&T) -> u64,
) -> Result<Option<T>> {
    let id = project.to_owned();
    let current = state
        .db(move |store| store.project_meta(&id))
        .await?
        .revision;
    if current != revision {
        return Ok(None);
    }
    let latest = latest.await?;
    Ok((revision_of(&latest) == revision).then_some(latest))
}

/// Calls that hold a rebuilt revision for a render at a time. Each is a copy of the whole
/// project, so concurrent ones must not add up. Whoever has a turn waits for nothing else in it.
pub(crate) static REBUILDS: Semaphore = Semaphore::const_new(2);

/// A revision and, when it was rebuilt, the turn that lasts as long as it is held.
pub(crate) struct Held {
    pub shared: SharedSnapshot,
    pub turn: Option<SemaphorePermit<'static>>,
}

/// [`shared_at`], but a past revision is rebuilt only in a turn.
pub(crate) async fn held_at(state: &AppState, project: &str, revision: u64) -> Result<Held> {
    let id = project.to_owned();
    let latest = state.db(move |store| Ok(store.reader_snapshot(&id)?.shared));
    let latest = latest_at(state, project, revision, latest, |s| s.snapshot.revision);
    if let Some(shared) = latest.await? {
        return Ok(Held { shared, turn: None });
    }
    let turn = REBUILDS.acquire().await;
    let turn = Some(turn.expect("the turns are never closed"));
    let shared = SharedSnapshot::past(past(state, project, revision).await?);
    Ok(Held { shared, turn })
}

/// The read capability of exactly `revision` for a render: the reader view when it is the
/// latest one, else the snapshot storage rebuilds within its window (Task 39). Both give
/// the same job identity, so a past render reuses the job made when it was current.
pub(crate) async fn shared_at(
    state: &AppState,
    project: &str,
    revision: u64,
) -> Result<SharedSnapshot> {
    let id = project.to_owned();
    let latest = state.db(move |store| Ok(store.reader_snapshot(&id)?.shared));
    let at = snapshot_at(state, project, revision, latest, |s| s.snapshot.revision);
    Ok(match at.await? {
        At::Latest(shared) => shared,
        At::Past(snapshot) => SharedSnapshot::past(snapshot),
    })
}

/// The full snapshot at `revision`, rebuilt by storage, or the error naming the usable
/// range.
async fn past(state: &AppState, project: &str, revision: u64) -> Result<fagent_storage::Snapshot> {
    let id = project.to_owned();
    match state
        .db(move |store| store.revision_snapshot(&id, revision))
        .await?
    {
        fagent_storage::RevisionSnapshot::Ready(snapshot) => Ok(snapshot),
        fagent_storage::RevisionSnapshot::Unavailable { current, oldest } => {
            Err(revision_outside_window(revision, current, oldest))
        }
    }
}

fn request(name: &str, args: Value) -> Result<ReadRequest> {
    let mut req: ReadRequest = serde_json::from_value(args)?;
    let ocd = matches!(req.node_format, Some(NodeFormat::Ocd));
    if req.node_format.is_some() && name != "get_design_context" && !(ocd && name == "get_outline")
    {
        return Err(crate::ApiError::invalid(
            "nodeFormat requires get_design_context, or get_outline for ocd",
        ));
    }
    // OCD never repeats what the source already shows, so it has no other form than compact.
    req.compact = req.compact.filter(|on| *on).or(ocd.then_some(true));
    req.notes = req.notes.filter(|f| *f != notes::Filter::Open);
    req.instances = req.instances.filter(|mode| mode != "reference");
    req.states_mode = req.states_mode.filter(|mode| mode != "none");
    Ok(req)
}

fn list(
    state: &AppState,
    s: &fagent_storage::Snapshot,
    name: &str,
    req: ReadRequest,
) -> Result<Value> {
    let (scope, offset) = pagination::scope(s, name, &req)?;
    let items = match name {
        "list_fonts" => Value::Array(
            s.fonts
                .iter()
                .map(|f| crate::fonts::metadata(s, &f.id, &state.config.base_url))
                .collect::<Result<Vec<_>>>()?,
        ),
        "list_tokens" => serde_json::to_value(&s.tokens)?,
        "list_styles" => serde_json::to_value(&s.styles)?,
        "list_assets" => serde_json::to_value(&s.assets)?,
        _ => unreachable!("validated list tool"),
    };
    let entries: Vec<_> = items
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| {
            req.ids
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| v["id"] == *id))
        })
        .cloned()
        .map(sanitize_asset)
        .map(|v| ("items".into(), v))
        .collect();
    let response =
        json!({"schemaVersion":1,"projectId":s.project_id,"revision":s.revision,"items":[]});
    pagination::page(
        response,
        entries,
        offset,
        req.limit.unwrap_or(100),
        65536,
        &scope,
    )
}
fn sanitize_asset(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.remove("relativeKey");
    }
    value
}
