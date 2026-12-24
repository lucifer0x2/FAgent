//! `inspect_layout` takes one of two exclusive argument shapes: a frame at a revision and
//! viewport, or an existing job. As in `render`, clients see the flat union of both.
use super::{count, id, node_id, object, render, text, viewport};
use serde_json::{json, Map, Value};

pub const DESCRIPTION: &str = "Frame-local pixel bounds and exact text lines: measured ground truth for checking a design or its implementation at one viewport. Pass revision, frameId and viewport (theme, state optional): one call renders or reuses the scene, waits up to waitMs (default 10000) and returns rows under nodeColumns and lineColumns (exact to 0.001 px, empty trailing columns left out) and imageUrl; status pending: repeat the call. Or pass jobId and sceneKey of a render for node objects (no byte cap without budget). No layout explanation or diff. Nodes in scene order, up to limit (default/max 200) per page; fields picks bounds and/or lines (default both; [\"bounds\"] is much smaller). truncated:true has nextCursor: repeat the call with cursor; later commits keep it valid. diagnosticsOffset/Limit page overflow items. A visible:false node has hidden:true and zero bounds at its parent's origin.";

/// Fields of both modes: what to show of the scene, and which page of it.
fn page() -> Map<String, Value> {
    let properties = json!({"projectId":id(),"nodeIds":{"type":"array","maxItems":200,"items":node_id()},"fields":{"type":"array","minItems":1,"maxItems":2,"items":{"enum":["bounds","lines"]}},"limit":count(200),"budget":{"type":"integer","minimum":1024,"maximum":65536},"cursor":text(1024),"diagnosticsOffset":{"type":"integer","minimum":0},"diagnosticsLimit":count(500)});
    properties.as_object().unwrap().clone()
}
fn job() -> Map<String, Value> {
    let mut properties = page();
    properties.insert("jobId".into(), id());
    properties.insert("sceneKey".into(), text(128));
    properties
}
fn frame() -> Map<String, Value> {
    let scene = json!({"revision":{"type":"integer","minimum":0},"frameId":id(),"viewport":viewport(),"theme":text(64),"state":render::state(),"waitMs":render::wait_ms()});
    let mut properties = page();
    properties.extend(scene.as_object().unwrap().clone());
    properties
}
/// What `tools/list` shows: every field of both modes, only `projectId` required.
pub fn published() -> Value {
    let mut properties = frame();
    properties.extend(job());
    object(Value::Object(properties), &["projectId"])
}
/// What `validate` enforces: exactly one of the two modes, each closed to the other's fields.
pub fn validation() -> Value {
    let job = object(Value::Object(job()), &["projectId", "jobId", "sceneKey"]);
    let frame = object(
        Value::Object(frame()),
        &["projectId", "revision", "frameId", "viewport"],
    );
    json!({"oneOf":[job, frame]})
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn check(args: Value) -> Result<(), String> {
        crate::schemas::validate("inspect_layout", &args).map_err(|e| e.0.code)
    }

    #[test]
    fn a_call_names_a_job_or_a_frame_never_both_or_neither() {
        let job = json!({"projectId":"p","jobId":"j","sceneKey":"k"});
        let viewport = json!({"width":390,"height":844});
        let frame = json!({"projectId":"p","revision":1,"frameId":"f","viewport":viewport});
        let with = |base: &Value, extra: Value| {
            let mut args = base.clone();
            let extra = extra.as_object().unwrap().clone();
            args.as_object_mut().unwrap().extend(extra);
            args
        };
        let page = json!({"nodeIds":["a","b/c"],"fields":["bounds"],"limit":5,"budget":2048,"cursor":"x","diagnosticsOffset":0,"diagnosticsLimit":3});
        for accepted in [
            job.clone(),
            frame.clone(),
            with(&job, page.clone()),
            with(&frame, page),
            with(&frame, json!({"theme":"dark","state":"hover","waitMs":0})),
        ] {
            assert_eq!(check(accepted.clone()), Ok(()), "{accepted}");
        }
        for rejected in [
            json!({"projectId":"p"}),
            json!({"projectId":"p","jobId":"j"}),
            json!({"projectId":"p","frameId":"f","viewport":viewport}),
            with(&job, frame.clone()),
            with(&job, json!({"waitMs":1})),
            with(&job, json!({"theme":"dark"})),
            with(&frame, json!({"sceneKey":"k"})),
            with(&frame, json!({"scale":2})),
            with(&frame, json!({"waitMs":10_001})),
            with(&frame, json!({"state":"active"})),
        ] {
            assert_eq!(
                check(rejected.clone()),
                Err("INVALID_REQUEST".into()),
                "{rejected}"
            );
        }
    }

    #[test]
    fn the_published_schema_is_the_flat_union_of_both_modes() {
        let published = super::published();
        let mut union = serde_json::Map::new();
        for mode in super::validation()["oneOf"].as_array().unwrap() {
            for (key, field) in mode["properties"].as_object().unwrap() {
                let shared = union.insert(key.clone(), field.clone());
                assert!(shared.is_none_or(|f| f == *field), "{key}");
            }
        }
        assert_eq!(published["properties"], Value::Object(union));
        assert_eq!(published["required"], json!(["projectId"]));
        assert_eq!(published["additionalProperties"], false);
    }
}
