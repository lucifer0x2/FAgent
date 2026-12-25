use crate::{
    error::{ApiError, Result},
    jobs::SceneRequest,
    reads::changes::conflict,
    state::AppState,
};
use serde_json::{json, Value};
use tokio::time::Instant;
mod batches;
pub mod changed;
mod import;

/// A mutation for an MCP client: the full result feeds the commit event and the prerender,
/// then a long list of changed IDs is summarized (`changed`).
pub async fn mutate_for_client(state: &AppState, name: &str, args: Value) -> Result<Value> {
    let mut done = run(state, name, args).await?;
    if let Some(summary) = done.summary {
        summary.apply(&mut done.result);
    }
    Ok(done.result)
}

pub async fn mutate(state: &AppState, name: &str, args: Value) -> Result<Value> {
    Ok(run(state, name, args).await?.result)
}

/// A mutation that storage has answered.
pub struct Done {
    /// The full result.
    pub result: Value,
    /// How to shorten a batch's result for a client.
    pub summary: Option<changed::Summary>,
    /// When storage answered, before the event and the prerenders that follow a commit.
    pub at: Instant,
}

pub async fn run(state: &AppState, name: &str, args: Value) -> Result<Done> {
    // A commit that only touches notes changes no rendered pixel: skip its prerender.
    let mut notes_only = fagent_storage::is_note_batch(&args["operations"]);
    let mut summary = None;
    let result = match name {
        "apply_batch" | "apply_batch_file" => {
            let batch = batches::run(state, name, args).await?;
            notes_only = batch.notes_only;
            summary = Some(batch.summary);
            batch.result
        }
        "import_asset" => import::run(state, args).await?,
        "import_assets" => import::many::run(state, args).await?,
        _ => return Err(ApiError::invalid("Unknown mutation")),
    };
    let at = Instant::now();
    let committed = &result;
    if committed["replayed"] != true && committed["dryRun"] != true {
        let event = json!({"event":"commit","projectId":committed["projectId"],"revision":committed["committedRevision"],"changedIds":committed["changedIds"]});
        let _ = state.events.send(event);
        if let Some(project) = committed["projectId"].as_str().filter(|_| !notes_only) {
            let project = project.to_owned();
            if let Ok(shared) = state
                .db(move |store| Ok(store.reader_snapshot(&project)?.shared))
                .await
            {
                let snapshot = &shared.snapshot;
                // Frames holding changed nodes; token/style-only changes keep the first four.
                let changed: Vec<&str> = committed["changedIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                for frame in crate::reads::targets::prerender_shared(&shared, &changed, 4)
                    .unwrap_or_default()
                {
                    let width = frame.props["width"].as_f64().unwrap_or(800.0);
                    let height = frame.props["height"].as_f64().unwrap_or(600.0);
                    let request = SceneRequest {
                        frame_id: frame.id.clone(),
                        revision: snapshot.revision,
                        width,
                        height,
                        theme: "default".into(),
                        state: "default".into(),
                        scale: 1.0,
                    };
                    let _ = state.jobs.prerender_shared(&shared, request).await;
                }
            }
        }
    }
    Ok(Done {
        result,
        summary,
        at,
    })
}
