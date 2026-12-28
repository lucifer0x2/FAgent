//! `export_nodes`: image files of nodes. Each node is one export job (its root frame computed
//! once, one PNG per setting); the call waits for the jobs up to `waitMs` and reports each node
//! on its own, so one bad node never fails the others.
mod download;
mod http;
mod preview;
mod source;
mod target;
use crate::{error::Result, jobs::MAX_WAIT_MS, state::AppState};
pub(crate) use download::file;
use fagent_storage::check_export_settings;
pub(crate) use http::create;
pub(crate) use preview::call;
use serde::Deserialize;
use serde_json::{json, Value};
pub(crate) use source::Source;
use std::time::Duration;
use tokio::time::Instant;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    project_id: String,
    node_ids: Vec<String>,
    settings: Option<Value>,
    theme: Option<String>,
    revision: Option<u64>,
    wait_ms: Option<u64>,
}

pub(crate) async fn export_nodes(state: &AppState, args: Value) -> Result<Value> {
    let req: Request = serde_json::from_value(args)?;
    if let Some(settings) = &req.settings {
        check_export_settings(settings, "settings")?;
    }
    // The latest revision's read capability: a node-memory view when memory is
    // current (resolved through `trusted_scoped`), else the database snapshot.
    let shared = state
        .db(move |store| Ok(store.reader_snapshot(&req.project_id)?.shared))
        .await?;
    let snapshot = &shared.snapshot;
    if let Some(requested) = req.revision.filter(|r| *r != snapshot.revision) {
        return Err(crate::reads::revision_unavailable(
            requested,
            snapshot.revision,
        ));
    }
    let theme = req.theme.as_deref().unwrap_or("default");
    let source = source::Source::new(&shared, theme)?;
    let mut jobs = Vec::with_capacity(req.node_ids.len());
    for node_id in &req.node_ids {
        let job = match source.resolve(node_id, theme, req.settings.as_ref()) {
            Ok((request, spec)) => state.jobs.export_shared(&shared, request, spec).await,
            Err(error) => Err(error),
        };
        jobs.push(job);
    }
    let wait = Duration::from_millis(req.wait_ms.unwrap_or(MAX_WAIT_MS).min(MAX_WAIT_MS));
    let deadline = Instant::now() + wait;
    let mut exports = Vec::with_capacity(jobs.len());
    for (node_id, job) in req.node_ids.iter().zip(jobs) {
        let job = match job {
            Ok(job) if job["status"] == "pending" => {
                let id = job["jobId"].as_str().unwrap_or_default();
                let left = deadline.saturating_duration_since(Instant::now());
                state.jobs.wait(id, left, state.shutting_down()).await
            }
            other => other,
        };
        exports.push(item(node_id, job));
    }
    Ok(json!({"projectId":snapshot.project_id,"revision":snapshot.revision,"exports":exports}))
}

/// One node's entry: its job and files, or the error that stopped it.
fn item(node_id: &str, job: Result<Value>) -> Value {
    match job {
        Ok(job) => {
            let mut item = json!({"nodeId":node_id,"jobId":job["jobId"],"status":job["status"]});
            for key in ["files", "expiresAt", "error"] {
                if let Some(value) = job.get(key) {
                    item[key] = value.clone();
                }
            }
            item
        }
        Err(error) => {
            json!({"nodeId":node_id,"jobId":null,"status":"failed","error":error.value()["error"]})
        }
    }
}
