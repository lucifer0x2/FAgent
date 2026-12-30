//! `inspect_layout`: measured bounds and text lines of one scene, paged. A call names either
//! a render job, answered here from its record, or a frame at a revision and viewport
//! (`frame`), which makes or reuses the job, waits for it and answers in rows.
mod frame;
mod rows;
use crate::{
    error::{ApiError, Result},
    reads::pagination,
    state::AppState,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

const MAX_NODES: usize = 200;
const FIELDS: [&str; 2] = ["bounds", "lines"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    project_id: String,
    // One mode: an existing job.
    job_id: Option<String>,
    scene_key: Option<String>,
    // The other: a scene to make or reuse. The schema admits exactly one of the two.
    revision: Option<u64>,
    frame_id: Option<String>,
    viewport: Option<Viewport>,
    theme: Option<String>,
    state: Option<String>,
    wait_ms: Option<u64>,
    // Both: which part of the scene to show.
    node_ids: Option<Vec<String>>,
    fields: Option<Vec<String>>,
    limit: Option<usize>,
    /// Omitted means no byte cap, the v1 behaviour; the schema bounds an explicit value.
    budget: Option<usize>,
    cursor: Option<String>,
    /// First measured overflow item of this page (0-based), default 0.
    diagnostics_offset: Option<usize>,
    /// Overflow items per page, 1–500, default 12 (what a render record shows).
    diagnostics_limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Viewport {
    width: f64,
    height: f64,
}

impl Request {
    fn wanted(&self) -> Option<HashSet<&str>> {
        let ids = self.node_ids.as_ref()?;
        Some(ids.iter().map(String::as_str).collect())
    }

    /// Nodes per page, once the node list and the limit are within bounds.
    fn page_limit(&self) -> Result<usize> {
        if self
            .node_ids
            .as_ref()
            .is_some_and(|ids| ids.len() > MAX_NODES)
        {
            return Err(ApiError::invalid("At most 200 node IDs"));
        }
        let limit = self.limit.unwrap_or(MAX_NODES);
        if limit == 0 || limit > MAX_NODES {
            return Err(ApiError::invalid("inspect_layout limit must be 1–200"));
        }
        Ok(limit)
    }
}

pub(crate) async fn inspect(state: &AppState, args: Value) -> Result<Value> {
    let req: Request = serde_json::from_value(args)?;
    if req.frame_id.is_some() {
        return frame::inspect(state, req).await;
    }
    let job_id = req.job_id.as_deref().unwrap_or_default();
    let job = state.jobs.get(job_id).await?;
    if job["projectId"] != req.project_id.as_str() || job["sceneKey"] != json!(req.scene_key) {
        return Err(ApiError::invalid("Job/scene scope mismatch"));
    }
    let limit = req.page_limit()?;
    let fields = fields(req.fields.as_deref())?;
    // The job and its scene are immutable, so the cursor binds the job, not a revision:
    // later commits do not invalidate it; eviction of the job ends the read. fields, limit and
    // budget shape each page, not the node list, so they may change between pages (FB-38).
    let identity = json!([
        "inspect_layout",
        req.project_id,
        req.job_id,
        req.scene_key,
        req.node_ids
    ]);
    let (scope, offset) = pagination::scope_of(&identity, req.cursor.as_deref())?;
    let wanted = req.wanted();
    let entries: Vec<_> = nodes(&job, wanted.as_ref())
        .map(|n| project(n, &fields))
        .collect();
    let (diagnostics, diagnostics_page) =
        diagnostics(&job, &req, wanted.as_ref(), req.budget, |_| {})?;
    let mut response = json!({"schemaVersion":1,"projectId":job["projectId"],"revision":job["revision"],"sceneKey":job["sceneKey"],"status":job["status"],"nodes":[],"diagnostics":diagnostics});
    if let Some(meta) = diagnostics_page {
        response["diagnosticsPage"] = meta;
    }
    let budget = req.budget.unwrap_or(usize::MAX);
    page(response, entries, offset, limit, budget, &scope)
}

/// Scene nodes in scene order, only the `wanted` ones when given.
fn nodes<'a>(job: &'a Value, wanted: Option<&'a HashSet<&str>>) -> impl Iterator<Item = &'a Value> {
    let nodes = job["scene"]["nodes"].as_array().into_iter().flatten();
    nodes.filter(move |n| {
        wanted.is_none_or(|ids| n["id"].as_str().is_some_and(|id| ids.contains(id)))
    })
}

/// The scene's diagnostics about the `wanted` nodes with the requested page of overflow items,
/// and that page's metadata when it does not hold them all. `shape` rewrites the page before
/// it is fitted into its share of `budget`.
fn diagnostics(
    job: &Value,
    req: &Request,
    wanted: Option<&HashSet<&str>>,
    budget: Option<usize>,
    shape: impl FnOnce(&mut Vec<Value>),
) -> Result<(Vec<Value>, Option<Value>)> {
    let limit = req
        .diagnostics_limit
        .unwrap_or(crate::text_diagnostics::REPORTED);
    if limit == 0 || limit > crate::text_diagnostics::MAX_PAGE {
        return Err(
            ApiError::invalid("inspect_layout diagnosticsLimit must be 1–500")
                .with_detail("field", json!("diagnosticsLimit")),
        );
    }
    // The scene stores every overflow item; the record shows only the first few.
    let stored = if job["scene"]["diagnostics"].is_array() {
        &job["scene"]["diagnostics"]
    } else {
        &job["diagnostics"]
    };
    let mut diagnostics: Vec<_> = stored
        .as_array()
        .into_iter()
        .flatten()
        .filter(|issue| {
            wanted.is_none_or(|ids| issue["nodeId"].as_str().is_none_or(|id| ids.contains(id)))
        })
        .cloned()
        .collect();
    let offset = req.diagnostics_offset.unwrap_or(0);
    let mut page = crate::text_diagnostics::page_overflow(&mut diagnostics, offset, limit);
    shape(&mut diagnostics);
    // Measured overflow advisories never make an explicitly budgeted page fail on their own.
    if let Some(budget) = budget {
        let shown = crate::text_diagnostics::overflow_items(&diagnostics);
        let allowance = budget / crate::text_diagnostics::BUDGET_SHARE;
        crate::text_diagnostics::fit_in_place(&mut diagnostics, allowance);
        let kept = crate::text_diagnostics::overflow_items(&diagnostics);
        page = crate::text_diagnostics::resume(page, offset, limit, shown, kept);
    }
    Ok((diagnostics, page))
}

/// One page of `nodes`. A complete read keeps the v1 shape: `nextCursor` appears only with
/// `truncated:true`.
fn page(
    response: Value,
    nodes: Vec<Value>,
    offset: usize,
    limit: usize,
    budget: usize,
    scope: &str,
) -> Result<Value> {
    let entries = nodes.into_iter().map(|n| ("nodes".into(), n)).collect();
    let mut page = pagination::page(response, entries, offset, limit, budget, scope)?;
    if page["nextCursor"].is_null() {
        page.as_object_mut().unwrap().remove("nextCursor");
    }
    Ok(page)
}

/// Requested node fields in canonical order; omitted means both.
fn fields(requested: Option<&[String]>) -> Result<Vec<&'static str>> {
    let Some(requested) = requested else {
        return Ok(FIELDS.to_vec());
    };
    if requested.is_empty() || requested.iter().any(|f| !FIELDS.contains(&f.as_str())) {
        return Err(ApiError::invalid("fields must list bounds and/or lines"));
    }
    Ok(FIELDS
        .into_iter()
        .filter(|f| requested.iter().any(|r| r == f))
        .collect())
}

fn project(node: &Value, fields: &[&str]) -> Value {
    let mut out = json!({"id": node["id"], "effectiveTheme":node["effectiveTheme"]});
    // A `visible:false` node: zero bounds at the parent's origin, no lines.
    if node["hidden"] == true {
        out["hidden"] = json!(true);
    }
    for field in fields {
        out[*field] = node[*field].clone();
    }
    if let Some(path) = path_of_lines(node).filter(|_| fields.contains(&"lines")) {
        out["textPath"] = path;
    }
    out
}

/// Where the line of a text along a path is drawn. Its own `x` and `y` are those of a straight one.
pub(crate) fn path_of_lines(node: &Value) -> Option<Value> {
    let path = node.get("textPath")?;
    Some(json!({"offset":path["offset"],"bounds":path["bounds"]}))
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;
