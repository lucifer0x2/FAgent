use super::{index::TreeIndex, ReadRequest};
use crate::{
    error::{ApiError, Result},
    inspect::path_of_lines,
    jobs::SceneRequest,
    settle::settle_until,
    state::AppState,
};
use fagent_storage::{
    read_scope::{ReadScope, ScopedSnapshot},
    NodeKind, SharedSnapshot, Snapshot,
};
use futures_util::future::try_join_all;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};
use tokio::time::Instant;

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Viewport {
    width: f64,
    height: f64,
}

pub(super) struct Computed {
    pub metadata: Value,
    pub bounds: BTreeMap<String, Vec<Value>>,
    pub reflow: Option<bool>,
    pub lines: BTreeMap<String, Vec<Value>>,
    pub diagnostics: Vec<Value>,
}

/// Expanded IDs of the frame subtree: the trusted closure, else the full expansion.
fn scope_ids(
    snapshot: &Snapshot,
    scoped: Option<&ScopedSnapshot<'_>>,
    frame: &str,
) -> Result<HashSet<String>> {
    let expanded = match scoped {
        Some(scoped) => scoped.expand_nodes(ReadScope::Target(frame))?.0,
        None => fagent_storage::instances::expand(&snapshot.nodes)?,
    };
    Ok(TreeIndex::new(&expanded)
        .preorder(Some(frame))
        .into_iter()
        .map(|(n, _)| n.id.clone())
        .collect())
}

/// When a read that starts now stops waiting for its viewports; `None` without `waitMs`.
pub(super) fn deadline(req: &ReadRequest) -> Option<Instant> {
    let wait = req.wait_ms.filter(|ms| *ms > 0)?;
    Some(Instant::now() + Duration::from_millis(wait))
}

/// Enqueue/read the existing bounded jobs, and wait for them until `deadline`.
pub(super) async fn compute(
    state: &AppState,
    shared: &SharedSnapshot,
    req: &ReadRequest,
    deadline: Option<Instant>,
) -> Result<Option<Computed>> {
    let snapshot = &shared.snapshot;
    let Some(viewports) = &req.viewports else {
        return match req.wait_ms {
            Some(_) => Err(ApiError::invalid("waitMs requires viewports")),
            None => Ok(None),
        };
    };
    if req.viewport.is_some() || req.node_id.is_some() {
        return Err(ApiError::invalid(
            "viewports requires frameId and cannot be combined with viewport or nodeId",
        ));
    }
    let frame = req
        .frame_id
        .as_deref()
        .ok_or_else(|| ApiError::invalid("frameId is required"))?;
    let scoped = shared.trusted_scoped()?;
    let valid = if let Some(scoped) = &scoped {
        scoped
            .node(frame)
            .is_some_and(|node| node.kind == NodeKind::Frame)
    } else {
        snapshot
            .nodes
            .iter()
            .any(|node| node.id == frame && node.kind == NodeKind::Frame)
    };
    if !valid {
        return Err(ApiError::invalid("frameId must identify a frame"));
    }
    validate(viewports)?;
    let ids = scope_ids(snapshot, scoped.as_ref(), frame)?;
    let mut bounds: BTreeMap<_, _> = ids.iter().map(|id| (id.clone(), Vec::new())).collect();
    let mut metadata = Vec::new();
    let mut diagnostics = Vec::new();
    let mut lines: BTreeMap<String, Vec<Value>> =
        ids.iter().map(|id| (id.clone(), Vec::new())).collect();
    let mut pending = false;
    let mut failed = false;
    for (viewport, job) in viewports
        .iter()
        .zip(jobs(state, shared, req, frame, deadline).await?)
    {
        let mut item = json!({"viewport":viewport,"jobId":job["jobId"],"sceneKey":job["sceneKey"],"status":job["status"]});
        let text: Vec<_> = job["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| crate::text_diagnostics::is_overflow(d))
            .cloned()
            .collect();
        diagnostics.push(text);
        if let Some(error) = job.get("error") {
            item["status"] = json!("failed");
            item["error"] = error.clone();
        }
        let scene = scene_bounds(&job, &ids);
        if item["status"] == "ready" && scene.is_none() {
            item["status"] = json!("failed");
            item["error"] = json!({"code":"INCOMPLETE_SCENE","message":"Scene does not contain complete finite bounds for the frame scope","retryable":true});
        }
        pending |= item["status"] == "pending";
        failed |= item["status"] == "failed";
        for (id, values) in &mut bounds {
            values.push(if item["status"] == "ready" {
                scene.as_ref().unwrap()[id].clone()
            } else {
                Value::Null
            });
        }
        let scene_lines: BTreeMap<_, _> = job["scene"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| {
                let mut lines = n["lines"].clone();
                if let (Some(path), Some(line)) = (path_of_lines(n), lines.get_mut(0)) {
                    line["textPath"] = path;
                }
                Some((n["id"].as_str()?, lines))
            })
            .collect();
        for (id, values) in &mut lines {
            values.push(if item["status"] == "ready" {
                scene_lines.get(id.as_str()).cloned().unwrap_or(Value::Null)
            } else {
                Value::Null
            });
        }
        metadata.push(item);
    }
    // Compare the entire descendant scope, never just the current page or filtered props.
    let reflow = if failed || pending || viewports.len() < 2 {
        None
    } else {
        Some(
            bounds
                .iter()
                .filter(|(id, _)| id.as_str() != frame)
                .any(|(_, values)| values[1..].iter().any(|v| v != &values[0])),
        )
    };
    // Fixed metadata on every page: compacted against the budget alone, never the page, so
    // all pages of one read carry identical advisories and nodes always keep room to page.
    let budget = req.budget.unwrap_or(65536);
    let diagnostics =
        crate::text_diagnostics::fit(diagnostics, budget / crate::text_diagnostics::BUDGET_SHARE);
    Ok(Some(Computed {
        metadata: json!({"status":if failed {"failed"} else if pending {"pending"} else {"ready"},
            "coordinateSpace":"frame-local","viewports":metadata,
            "comparisonScope":"all-descendants-excluding-root","comparedNodes":ids.len()-1}),
        bounds,
        reflow,
        lines,
        diagnostics,
    }))
}

/// The job of each viewport, all enqueued before any is waited for. One `deadline` covers them
/// together; a job still pending then is returned as it is.
async fn jobs(
    state: &AppState,
    shared: &SharedSnapshot,
    req: &ReadRequest,
    frame: &str,
    deadline: Option<Instant>,
) -> Result<Vec<Value>> {
    let viewports = req.viewports.as_deref().unwrap_or_default();
    let mut jobs = Vec::with_capacity(viewports.len());
    for viewport in viewports {
        jobs.push(enqueue(state, shared, req, frame, viewport).await?);
    }
    let Some(deadline) = deadline else {
        return Ok(jobs);
    };
    let settled = viewports
        .iter()
        .zip(jobs)
        .map(|(viewport, mut job)| async move {
            let enqueue = || enqueue(state, shared, req, frame, viewport);
            loop {
                job = settle_until(state, deadline, job, enqueue).await?;
                let full = job["error"]["code"] == "QUEUE_FULL";
                if !full || !state.jobs.room(deadline, state.shutting_down()).await {
                    return Ok(job);
                }
                job = enqueue().await?;
            }
        });
    try_join_all(settled).await
}

async fn enqueue(
    state: &AppState,
    shared: &SharedSnapshot,
    req: &ReadRequest,
    frame: &str,
    viewport: &Viewport,
) -> Result<Value> {
    let request = SceneRequest {
        frame_id: frame.into(),
        revision: shared.snapshot.revision,
        width: viewport.width,
        height: viewport.height,
        theme: req.theme.clone().unwrap_or_else(|| "default".into()),
        state: "default".into(),
        scale: 1.0,
    };
    match state.jobs.context_shared(shared, request).await {
        Err(e) if e.0.code == "QUEUE_FULL" => {
            Ok(json!({"status":"failed","error":e.value()["error"]}))
        }
        job => job,
    }
}

fn validate(viewports: &[Viewport]) -> Result<()> {
    let pixels: f64 = viewports.iter().map(|v| v.width * v.height).sum();
    if viewports.is_empty()
        || viewports.len() > 4
        || !pixels.is_finite()
        || pixels > 16_000_000.0
        || viewports.iter().any(|v| {
            !v.width.is_finite()
                || !v.height.is_finite()
                || v.width <= 0.0
                || v.height <= 0.0
                || v.width > 100_000.0
                || v.height > 100_000.0
        })
    {
        return Err(ApiError::invalid("viewports requires 1–4 positive viewports, dimensions at most 100000 and total area at most 16 million pixels"));
    }
    Ok(())
}

/// The frame and every descendant, in one indexed walk (was a fixed-point rescan of all nodes).
fn scene_bounds(job: &Value, ids: &HashSet<String>) -> Option<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    for node in job["scene"]["nodes"].as_array()? {
        let id = node["id"].as_str()?;
        let bounds = &node["bounds"];
        if !ids.contains(id)
            || out.contains_key(id)
            || ["x", "y", "width", "height"]
                .iter()
                .any(|key| bounds[key].as_f64().is_none_or(|v| !v.is_finite()))
        {
            return None;
        }
        let mut bounds = bounds.clone();
        // A `visible:false` node keeps zero bounds at the parent's origin, marked hidden.
        if node["hidden"] == true {
            bounds["hidden"] = json!(true);
        }
        out.insert(id.into(), bounds);
    }
    (out.len() == ids.len()).then_some(out)
}

#[cfg(test)]
#[path = "viewports_tests.rs"]
mod tests;
