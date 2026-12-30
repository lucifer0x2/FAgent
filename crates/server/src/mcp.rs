use crate::{
    cache_hints::Cached,
    domain,
    embed::{SERVER_NAME, SERVER_VERSION},
    error::{ApiError, Result},
    failures,
    jobs::SceneRequest,
    projects, reads, schemas, selection,
    settle::settle_at,
    state::AppState,
};
use rmcp::{model::*, service::RequestContext, ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Value};

#[derive(Clone)]
pub struct Mcp(pub AppState);
impl Mcp {
    /// The catalog, and what this host adds to it.
    fn tools(&self) -> Vec<Tool> {
        let mut tools = schemas::tools();
        tools.extend(self.0.selection.as_ref().map(|_| selection::tool()));
        tools
    }
}
impl ServerHandler for Mcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new(SERVER_NAME, SERVER_VERSION))
        .with_instructions(crate::instructions::CONNECT)
    }
    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListResourcesResult, ErrorData> {
        Ok(crate::resources::list())
    }
    async fn list_resource_templates(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListResourceTemplatesResult, ErrorData> {
        Ok(crate::resources::templates())
    }
    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ReadResourceResponse, ErrorData> {
        crate::resources::read(&request.uri)
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools()).cached())
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.tools().into_iter().find(|t| t.name == name)
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let args = Value::Object(request.arguments.unwrap_or_default());
        let result = answer(&self.0, &request.name, args).await;
        Ok(result
            .unwrap_or_else(|error| CallToolResult::structured_error(error.value()))
            .into())
    }
}
/// Every tool answers one JSON value; the ones with a `preview` option may add an image to it.
async fn answer(state: &AppState, name: &str, args: Value) -> Result<CallToolResult> {
    if let Some(selection) = selection::call(state, name, &args) {
        return selection.map(CallToolResult::structured);
    }
    if let Err(error) = schemas::validate(name, &args) {
        return Err(match name {
            "apply_batch" | "apply_batch_file" => failures::of_arguments(name, &args, error),
            _ => error,
        });
    }
    match name {
        "export_nodes" => crate::export::call(state, args).await,
        "apply_batch" | "apply_batch_file" => crate::preview::batch::call(state, name, args).await,
        _ => dispatch(state, name, args)
            .await
            .map(CallToolResult::structured),
    }
}
async fn dispatch(state: &AppState, name: &str, args: Value) -> Result<Value> {
    match name {
        "read_guide" => crate::resources::guide(args["uri"].as_str().unwrap_or_default()),
        "list_projects" => {
            let mut listed = projects::list(state, serde_json::from_value(args)?, false).await?;
            if let Some(found) = listed["projects"].as_array_mut() {
                projects::with_inbox_dirs(state, found).await?;
            }
            Ok(listed)
        }
        "create_project" => projects::create_mcp(state, serde_json::from_value(args)?).await,
        "update_project" => Ok(json!(
            projects::update(state, serde_json::from_value(args)?).await?
        )),
        "import_asset" | "import_assets" => domain::mutate(state, name, args).await,
        "get_edit_context" => {
            let project = args["projectId"].as_str().unwrap().to_owned();
            let pages = serde_json::from_value(args["pageIds"].clone())?;
            state
                .db(move |store| store.reader_snapshot(&project)?.shared.edit_context(pages))
                .await
        }
        "get_outline" | "get_subtree" | "get_design_context" | "find_nodes" | "list_tokens"
        | "list_styles" | "list_assets" | "list_fonts" => reads::read(state, name, args).await,
        "get_changes" => reads::changes::read(state, args).await,
        "render_frame" => crate::render_response::render(state, args).await,
        "inspect_layout" => crate::inspect::inspect(state, args).await,
        name if crate::viewer_auth::admin::is_tool(name) => {
            crate::viewer_auth::admin::call(state, name, args).await
        }
        _ => Err(ApiError::new("UNKNOWN_TOOL", "Tool is not available")),
    }
}
/// A render of the latest revision (the HTTP scene route serves only that one).
pub(crate) async fn scene(
    state: &AppState,
    project: String,
    request: SceneRequest,
) -> Result<Value> {
    let snapshot = state
        .db(move |store| Ok(store.reader_snapshot(&project)?.shared))
        .await?;
    state.jobs.enqueue_shared(snapshot, request).await
}
pub(crate) async fn render(state: &AppState, mut args: Value) -> Result<Value> {
    let project = args["projectId"]
        .as_str()
        .ok_or_else(|| ApiError::invalid("projectId is required"))?
        .to_owned();
    if let Some(job) = args["jobId"].as_str() {
        let result = state.jobs.get(job).await?;
        if result["projectId"] != project {
            return Err(ApiError::invalid("Job belongs to another project"));
        }
        // Absent or 0 keeps the immediate poll; the schema bounds it to 0–MAX_WAIT_MS.
        return match args["waitMs"].as_u64().filter(|ms| *ms > 0) {
            Some(ms) => {
                let wait = std::time::Duration::from_millis(ms);
                state.jobs.wait(job, wait, state.shutting_down()).await
            }
            None => Ok(result),
        };
    }
    let object = args.as_object_mut().unwrap();
    object.remove("projectId");
    let wait = object.remove("waitMs").and_then(|ms| ms.as_u64());
    let viewport = object
        .remove("viewport")
        .ok_or_else(|| ApiError::invalid("viewport is required"))?;
    object.insert("width".into(), viewport["width"].clone());
    object.insert("height".into(), viewport["height"].clone());
    let request: SceneRequest = serde_json::from_value(args)?;
    let at = (project.as_str(), request.revision);
    let ask = |shared| state.jobs.enqueue_shared(shared, request.clone());
    settle_at(state, at, wait.unwrap_or(0), ask).await
}
