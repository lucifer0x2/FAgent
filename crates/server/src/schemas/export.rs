//! `export_nodes` input: a flat object, like every published tool schema.
use super::{id, node_id, object, text};
use serde_json::{json, Value};

pub const DESCRIPTION: &str = "Export image files of nodes (not a backup): each node is cropped to its layout bounds in its root frame at authored size and drawn alone on transparency (own opacity applies, ancestor clip and opacity do not). settings (e.g. [{\"scale\":2}]) apply to every node; without them, each node's exportSettings prop, else one PNG at 1x. A setting is {format?:\"png\", scale? | width? | height? (pixels; one of three), suffix?} or {format:\"svg\", suffix?, svgIdAttribute?} (no size keys; svgIdAttribute wraps each node in <g id=nodeId>; text stays live <text>, flagged SVG_TEXT_NOT_OUTLINED). File name: node name + suffix, default \"@<scale>x\" unless scale is 1. preview also returns the ready PNGs as one image here: side by side in request order, longest edge at most preview px, never upscaled. Waits up to waitMs (default 10000). Each node has status ready with files (url, fileName, mimeType, scale, width, height, bytes), pending (repeat the identical call; same jobId) or failed with error (NODE_NOT_FOUND, EXPORT_UNSUPPORTED for pages, EMPTY_BOUNDS, PIXEL_BUDGET, EXPORT_SCALE_RANGE, QUEUE_FULL). Max 64,000,000 px per PNG (16,000,000 on chromium); PIXEL_BUDGET gives maxScale. Download urls over HTTP (no file paths) before expiresAt (Unix s; default 24h, sooner on budget eviction; lost on restart), then re-run.";

/// One export setting; cross-field rules (one size key, distinct file names) are checked by
/// the storage validator shared with the `exportSettings` prop.
fn setting() -> Value {
    let size = json!({"type":"integer","minimum":1,"maximum":16384});
    object(
        json!({"format":{"enum":["png","svg"]},"scale":{"type":"number","minimum":0.01,"maximum":4},"width":size,"height":size,"suffix":{"type":"string","maxLength":64},"svgIdAttribute":{"type":"boolean"}}),
        &[],
    )
}

pub fn schema() -> Value {
    let wait = json!({"type":"integer","minimum":0,"maximum":crate::jobs::MAX_WAIT_MS});
    // MCP only: `export::create` refuses it on the HTTP route.
    let preview = json!({"type":"integer","minimum":256,"maximum":2048});
    object(
        json!({"projectId":id(),"nodeIds":{"type":"array","minItems":1,"maxItems":8,"items":node_id()},"settings":{"type":"array","minItems":1,"maxItems":8,"items":setting()},"theme":text(64),"revision":{"type":"integer","minimum":0},"waitMs":wait,"preview":preview}),
        &["projectId", "nodeIds"],
    )
}
