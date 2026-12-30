//! What is selected in the app that hosts this server. The tool `get_selection` exists only for a
//! host that says so (`AppState::with_selection`): `fagent-server` has no window, and its
//! `tools/list` stays as it is, to the byte.
use crate::{error::Result, schemas, state::AppState};
use rmcp::model::{Tool, ToolAnnotations};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) const TOOL: &str = "get_selection";

/// The project in front in the host's window, and the node selected in it. Every field is there in
/// the answer: `null` where there is nothing to say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub page_id: Option<String>,
    /// The root frame that holds the node.
    pub frame_id: Option<String>,
    /// May be a node inside an instance (`card/title`).
    pub node_id: Option<String>,
    pub name: Option<String>,
    /// The revision on screen, which can be behind the latest one.
    pub revision: Option<u64>,
}

/// Asked once for every call of the tool, on a thread of the server.
pub type SelectionProvider = Arc<dyn Fn() -> Selection + Send + Sync>;

pub(crate) fn tool() -> Tool {
    let description = "What the user has selected in the FAgent app, in the tab in front. Read it \
        when they say \"this\" or \"what I selected\". nodeId is null when nothing is selected, \
        projectId when no project is in front. A nodeId with / is a node inside an instance. \
        revision is the one on their screen.";
    let schema = schemas::object(json!({}), &[]);
    let schema = schema.as_object().unwrap().clone();
    let mut tool = Tool::new(TOOL, description, schema);
    tool.annotations = Some(ToolAnnotations::new().read_only(true).idempotent(true));
    tool
}

/// `None` when the host has no selection to tell, and so no such tool.
pub(crate) fn call(state: &AppState, name: &str, args: &Value) -> Option<Result<Value>> {
    let provider = state.selection.as_ref().filter(|_| name == TOOL)?;
    let schema = schemas::object(json!({}), &[]);
    Some(schemas::check(&schema, args).map(|()| json!(provider())))
}
