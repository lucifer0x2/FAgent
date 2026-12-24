use crate::{cache_hints::Cached, error::ApiError, props_doc};
use fagent_storage::suggest_among;
use rmcp::{model::*, ErrorData};
use serde_json::{json, Value};
#[path = "capabilities.rs"]
mod capabilities;

const SKILLS: [(&str, &str, &str); 4] = [
    (
        "skill://fagent/implement-frame.md",
        "Implement an FAgent frame",
        include_str!("../skills/implement-frame.md"),
    ),
    (
        "skill://fagent/author-frame.md",
        "Author an FAgent frame",
        include_str!("../skills/author-frame.md"),
    ),
    (
        "skill://fagent/ocd.md",
        "OCD source for apply_batch",
        include_str!("../skills/ocd.md"),
    ),
    (
        "skill://fagent/json-operations.md",
        "JSON operations for apply_batch",
        include_str!("../skills/json-operations.md"),
    ),
];

/// Static skills plus the property resources generated from the validator's tables.
fn skills() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    SKILLS.into_iter().chain(props_doc::resources())
}

pub(crate) fn list() -> ListResourcesResult {
    ListResourcesResult::with_all_items(
        skills()
            .map(|(uri, name, text)| {
                Resource::new(uri, name)
                    .with_mime_type("text/markdown")
                    .with_size(text.len() as u64)
            })
            .chain([Resource::new(capabilities::URI, capabilities::NAME)
                .with_mime_type("application/json")
                .with_size(capabilities::text().len() as u64)])
            .collect(),
    )
    .cached()
}

/// No templates are advertised; the empty list still carries the cache hints that
/// protocol 2026-07-28 requires (rmcp's default handler omits them).
pub(crate) fn templates() -> ListResourceTemplatesResult {
    ListResourceTemplatesResult::default().cached()
}

/// The MIME type and text of a published resource.
fn find(uri: &str) -> Option<(&'static str, &'static str)> {
    if uri == capabilities::URI {
        return Some(("application/json", capabilities::text()));
    }
    let (_, _, text) = skills().find(|(known, _, _)| *known == uri)?;
    Some(("text/markdown", text))
}

pub(crate) fn read(uri: &str) -> Result<ReadResourceResponse, ErrorData> {
    let (mime, text) = find(uri)
        .ok_or_else(|| ErrorData::resource_not_found("Unknown FAgent skill resource", None))?;
    Ok(
        ReadResourceResult::new(vec![ResourceContents::text(text, uri).with_mime_type(mime)])
            .cached()
            .into(),
    )
}

/// The file name of a URI, without its extension.
fn name(uri: &str) -> &str {
    let file = uri.rsplit('/').next().unwrap_or_default();
    file.trim_end_matches(".md")
}

/// The `read_guide` tool: the same resources for a client whose agent cannot read resources.
/// Any other URI fails with the list of them, and the one a bare file name means.
pub(crate) fn guide(uri: &str) -> crate::error::Result<Value> {
    if let Some((mime, text)) = find(uri) {
        return Ok(json!({"uri":uri,"mimeType":mime,"text":text}));
    }
    let uris: Vec<&str> = skills()
        .map(|(uri, _, _)| uri)
        .chain([capabilities::URI])
        .collect();
    let meant = uris.iter().copied().find(|known| name(known) == name(uri));
    let meant = meant.or_else(|| suggest_among(uri, uris.iter().copied()));
    let mut error = ApiError::new("GUIDE_NOT_FOUND", "No such guide; read one of uris");
    error.0.field = Some("uri".into());
    if let Some(meant) = meant {
        error.0.node_context().suggestion = Some(meant.into());
    }
    Err(error.with_detail("uris", json!(uris)))
}
