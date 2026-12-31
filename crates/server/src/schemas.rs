use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::OnceLock};
mod batch;
mod export;
mod import;
mod inspect;
mod operations;
mod render;
mod validation;
/// The catalog is fixed for the life of the process, so tools and their input schemas are built
/// once instead of on every `validate`, `list_tools` and `get_tool`.
fn catalog() -> &'static (Vec<Tool>, HashMap<String, Value>) {
    static CATALOG: OnceLock<(Vec<Tool>, HashMap<String, Value>)> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let tools = build();
        let schemas = tools
            .iter()
            .map(|t| {
                // These publish a flat object; their arguments are checked in strict form.
                let schema = match t.name.as_ref() {
                    "render_frame" => render::validation(),
                    "inspect_layout" => inspect::validation(),
                    "export_nodes" => export::schema(),
                    "apply_batch" => batch::inline_validation(),
                    "apply_batch_file" => batch::file(),
                    "import_asset" => import::validation(),
                    _ => Value::Object((*t.input_schema).clone()),
                };
                (t.name.to_string(), schema)
            })
            .collect();
        (tools, schemas)
    })
}
pub fn validate(name: &str, args: &Value) -> crate::error::Result<()> {
    let schema = catalog()
        .1
        .get(name)
        .ok_or_else(|| crate::ApiError::new("UNKNOWN_TOOL", "Tool is not available"))?;
    validation::validate(schema, args)
}
/// [`validate`] for a tool that is not in the catalog.
pub fn check(schema: &Value, args: &Value) -> crate::error::Result<()> {
    validation::validate(schema, args)
}
/// Checks `import_assets` item `index` against the strict single-source form of
/// `import_asset`; a rejection names the full path (`items[1].mediaType`).
pub fn validate_import_item(item: &Value, index: usize) -> crate::error::Result<()> {
    static ITEM: OnceLock<Value> = OnceLock::new();
    let schema = ITEM.get_or_init(import::item_validation);
    validation::validate_element(schema, item, "items", index)
}
/// The errors of `apply_batch` operations, one per operation.
pub fn operation_errors(operations: &[Value]) -> Vec<crate::ApiError> {
    batch::operation_errors(operations)
}
/// The errors of a batch tool's other fields, one per field.
pub fn field_errors(tool: &str, args: &Value) -> Vec<crate::ApiError> {
    let schema = match tool {
        "apply_batch_file" => batch::file(),
        _ => batch::inline(),
    };
    batch::field_errors(&schema, args)
}
pub fn tools() -> Vec<Tool> {
    catalog().0.clone()
}
// No `minLength`: the `+` patterns already reject "" (fewer `tools/list` bytes).
fn id() -> Value {
    json!({"type":"string","maxLength":128,"pattern":"^[A-Za-z0-9_-]+$"})
}
fn node_id() -> Value {
    json!({"type":"string","maxLength":1160,"pattern":"^[A-Za-z0-9_/-]+$"})
}
fn count(max: u64) -> Value {
    json!({"type":"integer","minimum":1,"maximum":max})
}
fn text(max: u64) -> Value {
    json!({"type":"string","minLength":1,"maxLength":max})
}
pub fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
/// A schema as `tools/list` shows it when its IDs, cursors and theme name are only ever copied
/// from an earlier result: without the length and pattern that matter to a caller choosing an ID. The
/// strict form stays what `validate` enforces, and its error names the field and the rule. The
/// connect text says once which characters an ID has.
fn copied(mut schema: Value) -> Value {
    let any = json!({"type":"string"});
    for key in [
        "projectId",
        "frameId",
        "jobId",
        "sceneKey",
        "cursor",
        "theme",
    ] {
        if let Some(field) = schema.pointer_mut(&format!("/properties/{key}")) {
            *field = any.clone();
        }
    }
    for list in ["nodeIds", "pageIds"] {
        if let Some(items) = schema.pointer_mut(&format!("/properties/{list}/items")) {
            *items = any.clone();
        }
    }
    schema
}
fn build() -> Vec<Tool> {
    let mut tools = Vec::new();
    let mut add = |name: &'static str, description: String, schema: Value| {
        tools.push(Tool::new(
            name,
            description,
            schema.as_object().unwrap().clone(),
        ));
    };
    add(
        "read_guide",
        "A server resource's text, if you cannot call resources/read.".into(),
        object(json!({"uri":{"type":"string"}}), &["uri"]),
    );
    add(
        "list_projects",
        "List at most 100 projects, sorted by slug; cursor is the last slug. inboxDir, when present, is the absolute project inbox for file inputs; create it if absent.".into(),
        object(json!({"cursor":text(64),"limit":count(100)}), &[]),
    );
    add(
        "create_project",
        "Create an empty private project and its inbox (inboxDir as in list_projects).".into(),
        object(
            json!({"slug":{"type":"string","pattern":"^[a-z0-9]+(-[a-z0-9]+)*$","minLength":1,"maxLength":64},"name":text(256)}),
            &["slug", "name"],
        ),
    );
    add(
        "update_project",
        "Set a project's visibility on the public viewer. Accepts a project ID or slug.".into(),
        object(
            json!({"projectId":id(),"privacy_status":{"type":"string","enum":["private","public"]}}),
            &["projectId", "privacy_status"],
        ),
    );
    let tree = json!({"projectId":id(),"nodeId":node_id(),"frameId":id(),"depth":{"type":"integer","minimum":0,"maximum":8},"limit":count(200),"budget":{"type":"integer","minimum":1024,"maximum":65536},"properties":{"type":"array","maxItems":50,"items":text(64)},"viewport":viewport(),"theme":text(64),"cursor":text(1024),"revision":{"type":"integer","minimum":0}});
    const TEXT_ESCAPED: &str = "Icon glyphs add textEscaped.";
    // Each read says what it is for, so a caller can tell the three scopes apart without trying them.
    const CAPS: &str = " depth (0–8) keeps nodes at most that many levels below the scope root (level 0); a node whose children were cut carries omittedChildren. Omit it for the whole scope. One consistent revision, at most 200 nodes and 64 KiB per page; truncation is explicit.";
    for (name, required, purpose) in [
        (
            "get_outline",
            vec!["projectId"],
            "Ordered id/parentId/kind/name/sortKey of the whole project tree. Start here for the page or frame ID of a scoped read; depth:1 lists every page (level 0) with its root frames. properties adds props with only those authored keys. Instances: componentId, childCount and slot children. nodeFormat:ocd: the same as indented OCD lines in source, far smaller.",
        ),
        (
            "get_subtree",
            vec!["projectId", "nodeId"],
            "Authored props of one node and its descendants, token and style references unresolved.",
        ),
        (
            "get_design_context",
            vec!["projectId", "frameId"],
            "What implementing one frame needs: its subtree with authored props next to resolvedProps for the requested theme, plus the token and style values behind them. Write code against the authored reference and your own named token for it, so a theme change stays one change in code; resolvedProps are only its value today. When the frame has links or flowStart, the first page adds navigation {flowStart, out, in}.",
        ),
    ] {
        let mut properties = tree.clone();
        let mut description = format!("{purpose}{CAPS}");
        if name == "get_outline" {
            properties["nodeFormat"] = json!({"enum":["ocd"]});
        } else {
            description.push(' ');
            description.push_str(TEXT_ESCAPED);
        }
        if name == "get_design_context" {
            properties["viewports"] = json!({"type":"array","minItems":1,"maxItems":4,"items":viewport()});
            properties["waitMs"] = wait_ms();
            properties["compact"] = json!({"type":"boolean"});
            properties["nodeFormat"] = json!({"type":"string","enum":["rows","ocd"],"description":"Omit for node objects. ocd: smallest, best for implementing a frame: tree, masters, tokens and styles as OCD text in source (always compact; no node limit unless limit is given; syntax in implement-frame.md). rows: nodes as arrays in nodeColumns order; merge a trailing extra object into the node, keeping nulls. Repeat it on every cursor page."});
            properties["notes"] = json!({"enum":["open","all","none"]});
            properties["instances"] = json!({"enum":["reference","expand"]});
            properties["statesMode"] = json!({"enum":["none","resolved"]});
            description.push_str(" statesMode:resolved adds resolvedStates with only visual overrides differing from default; none (default) omits it.");
            description.push_str(" animated lists animation refs and triggers (triggerNodeId) across the frame; if animatedTruncated, page find_nodes in this frame with properties:[\"animations\"] and the animated node IDs or kinds for complete declarations.");
            description.push_str(" notes lists the intent notes on the frame, its descendants and ancestors: open (default), all (adds resolved:true ones) or none; absent when none.");
            description.push_str(" compact:true shrinks objects and rows: resolvedProps keep only keys that differ from authored (resolvedPropsMode:\"differing\"; the full value is authored props without styleId overlaid with them), and tokens/styles/assets/fonts are only those the frame references, also through styles, aliases and themes (resources:\"referenced\"). Diagnostics and reflow still cover the whole frame.");
            description.push_str(" Optional viewports (1–4, mutually exclusive with viewport, total 16M pixels) render at each size: ready nodes include computedBounds in viewport order and reflow compares all descendants, excluding the root. waitMs waits for all of them together (default 0); repeat the read while computed.status is pending. Pending/failed comparisons return reflow:null.");
        }
        add(name, description, object(properties, &required));
    }
    let kinds =
        json!({"enum":["page","frame","group","rectangle","text","image","instance","vector"]});
    add(
        "find_nodes",
        format!("Find nodes in one call by name, visible text, kind or ID; use get_outline for structure. Criteria are ANDed (kinds is OR within the list) and at least one is required. Matching is a case-insensitive substring, without accent folding or Unicode normalization; textContains only matches text nodes' props.text; parentId matches the direct children of that node, so parentId:<pageId> with kinds:[\"frame\"] lists a page's root frames. Scope is the project, or one nodeId or frameId subtree. Returns preorder matches with id, kind, name, parentId, depth and the ancestor path (up to 8 nearest, pathTruncated when cut; paths:shared: one ancestors map per page instead, linked by parentId), plus textPreview and the requested authored properties. instances:reference (default) skips virtual nodes inside instances (IDs with /) unless nodeId is on or inside the instance or ids/parentId names them; expand searches them. totalMatches and scannedNodes cover the whole scope in that mode, before paging: totalMatches 0 means nothing matched, not an error; skippedInstanceMatches (only when >0) counts what reference skipped: repeat with instances:expand to list it. Position (left/right) is not searchable: read bounds with get_design_context viewports or inspect_layout nodeIds. One revision, up to 200 matches and 64 KiB per page, nextCursor for more. {TEXT_ESCAPED}"),
        object(
            json!({"projectId":id(),"nodeId":node_id(),"frameId":id(),"kinds":{"type":"array","minItems":1,"maxItems":8,"items":kinds},"nameContains":text(128),"textContains":text(256),"ids":{"type":"array","minItems":1,"maxItems":200,"items":node_id()},"parentId":node_id(),"paths":{"enum":["shared"]},"properties":{"type":"array","maxItems":20,"items":text(64)},"instances":{"enum":["reference","expand"]},"limit":count(200),"budget":{"type":"integer","minimum":1024,"maximum":65536},"cursor":text(1024),"revision":{"type":"integer","minimum":0}}),
            &["projectId"],
        ),
    );
    let resource = json!({"projectId":id(),"ids":{"type":"array","maxItems":100,"items":id()},"limit":count(100),"cursor":text(1024),"revision":{"type":"integer","minimum":0}});
    for (name, purpose) in [
        ("list_tokens", "Named design tokens and their per-theme values: the system behind the token references in authored props."),
        ("list_styles", "Named styles and the properties each one sets, as referenced by authored props."),
        ("list_assets", "Image and binary asset metadata; bytes are at the HTTP resource URL, never a local path."),
        ("list_fonts", "Font metadata text nodes reference by ID, incl. the bundled font_bundled."),
    ] {
        add(
            name,
            format!("{purpose} One revision, at most 100 items."),
            object(resource.clone(), &["projectId"]),
        );
    }
    add(
        "get_changes",
        "Commits after sinceRevision from the durable log: each revision with its changedIds (operations with includeOperations:true), and their union grouped at currentRevision into nodes/tokens/styles/assets/fonts/notes, or removed when gone. Use it to catch up or to rebase after REVISION_CONFLICT; re-read nodes with find_nodes ids. Up to limit (max 100) whole commits within budget per page; truncated:true means repeat with sinceRevision:nextRevision. Ahead of the project or missing history returns RESET_REQUIRED: re-read the snapshot.".into(),
        object(
            json!({"projectId":id(),"sinceRevision":{"type":"integer","minimum":0},"limit":count(100),"includeOperations":{"type":"boolean"},"budget":{"type":"integer","minimum":1024,"maximum":65536}}),
            &["projectId", "sinceRevision"],
        ),
    );
    add(
        "get_edit_context",
        "Read a page edit guard and transitive dependency keys at one authoritative revision. Read authored data at this same revision, or use the revision of an existing authored read directly with pageIds in apply_batch/apply_batch_file. Never replace a stale design read's revision with a newer guard. Storage derives dependencies; conflicts require rereading and rebasing with a new key. Returns noteCount/noteLimit.".into(),
        object(json!({"projectId":id(),"pageIds":{"type":"array","minItems":1,"maxItems":100,"uniqueItems":true,"items":id()}}), &["projectId","pageIds"]),
    );
    add(
        "apply_batch",
        batch::INLINE_DESCRIPTION.into(),
        copied(batch::inline()),
    );
    add(
        "apply_batch_file",
        batch::FILE_DESCRIPTION.into(),
        copied(batch::file()),
    );
    add(
        "import_asset",
        import::DESCRIPTION.into(),
        import::published(),
    );
    add(
        "import_assets",
        import::MANY_DESCRIPTION.into(),
        import::many(),
    );
    add(
        "render_frame",
        render::DESCRIPTION.into(),
        copied(render::published()),
    );
    add(
        "export_nodes",
        export::DESCRIPTION.into(),
        copied(export::schema()),
    );
    add(
        "inspect_layout",
        inspect::DESCRIPTION.into(),
        copied(inspect::published()),
    );
    crate::viewer_auth::admin::tools(&mut add);
    let guide = tools.iter_mut().find(|t| t.name == "read_guide").unwrap();
    guide.annotations = Some(ToolAnnotations::new().read_only(true).idempotent(true));
    tools
}
fn wait_ms() -> Value {
    json!({"type":"integer","minimum":0,"maximum":crate::jobs::MAX_WAIT_MS})
}
fn viewport() -> Value {
    object(
        json!({"width":{"type":"number","exclusiveMinimum":0,"maximum":100000},"height":{"type":"number","exclusiveMinimum":0,"maximum":100000}}),
        &["width", "height"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_schema_differs_from_the_strict_one_only_in_the_ids() {
        let strict = export::schema();
        let mut shown = copied(strict.clone());
        let any = json!({"type":"string"});
        assert_eq!(shown["properties"]["projectId"], any);
        assert_eq!(shown["properties"]["nodeIds"]["items"], any);
        shown["properties"]["projectId"] = strict["properties"]["projectId"].clone();
        shown["properties"]["nodeIds"] = strict["properties"]["nodeIds"].clone();
        shown["properties"]["theme"] = strict["properties"]["theme"].clone();
        assert_eq!(shown, strict);
    }

    /// A published schema that takes any string for an ID says nothing about its characters:
    /// the connect text does, and so does the error of a value the strict form rejects.
    #[test]
    fn what_a_published_schema_leaves_out_is_told_on_connect_and_by_the_error() {
        assert!(crate::instructions::CONNECT.contains("IDs (A-Za-z0-9_-)"));
        let any = json!({"type":"string"});
        let mut loose = 0;
        for tool in tools() {
            let strict = &catalog().1[tool.name.as_ref()];
            let forms = strict["oneOf"].as_array();
            let forms = forms.map_or(std::slice::from_ref(strict), Vec::as_slice);
            for (name, shown) in tool.input_schema["properties"].as_object().unwrap() {
                let rule = forms
                    .iter()
                    .find_map(|f| f["properties"].get(name))
                    .unwrap();
                let (at, shown, inner) = match shown.get("items") {
                    Some(items) => (format!("{name}[0]"), items, &rule["items"]),
                    None => (name.clone(), shown, rule),
                };
                if *shown != any || *inner == any {
                    continue;
                }
                loose += 1;
                let (bad, reason) = match inner["pattern"].as_str() {
                    Some(pattern) => ("a b".to_owned(), format!("must match {pattern}")),
                    None => {
                        let max = &inner["maxLength"];
                        (
                            "x".repeat(2000),
                            format!("must have at most {max} characters"),
                        )
                    }
                };
                let sent = if at == *name {
                    json!(bad)
                } else {
                    json!([bad])
                };
                let error = validation::validate_field(rule, &sent, name).unwrap_err();
                assert_eq!(error.0.field, Some(at), "{}", tool.name);
                assert!(error.0.message.ends_with(&reason), "{}", error.0.message);
            }
        }
        assert!(loose > 10, "{loose} loosened fields");
        // The whole call is checked in the strict form.
        let args = json!({"projectId":"p","jobId":"j","sceneKey":"k","nodeIds":["a","a b"]});
        let error = validate("inspect_layout", &args).unwrap_err();
        assert_eq!(error.0.field.as_deref(), Some("nodeIds[1]"));
    }

    #[test]
    fn every_bad_field_of_a_batch_is_told_though_its_published_schema_takes_it() {
        let args =
            json!({"projectId":"a b","idempotencyKey":"k","pageIds":["p","p 2"],"preview":1});
        for tool in ["apply_batch", "apply_batch_file"] {
            let errors = field_errors(tool, &args);
            let fields: Vec<_> = errors.iter().filter_map(|e| e.0.field.as_deref()).collect();
            assert_eq!(fields, ["pageIds[1]", "preview", "projectId"], "{tool}");
        }
    }
}
