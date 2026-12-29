//! `GET /jobs/:id/pictures`: what of a scene the HTML preview cannot make itself (Task 65).
#[allow(dead_code)]
mod support;
use fagent_server::RenderBackend;
use serde_json::{json, Value};
use support::Server;

fn create(id: &str, kind: &str, parent: Option<&str>, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

#[tokio::test]
async fn a_scene_has_the_outlines_of_its_tapers_by_state() {
    let s = Server::configured(|config| config.render_backend = RenderBackend::Vello).await;
    let p = s.project().await;
    let icon = |stroke: Value| {
        json!({"width":40,"height":40,"path":[{"d":"M2 12h20"},{"d":"M2 20h20","stroke":{"taper":[1, 1]}}],
            "stroke":stroke,"states":{"hover":{"stroke":{"width":2}}}})
    };
    let ops = json!([
        create("page", "page", None, json!({})),
        create(
            "frame",
            "frame",
            Some("page"),
            json!({"width":400,"height":300,"layout":{"mode":"free"}})
        ),
        create(
            "line",
            "vector",
            Some("frame"),
            icon(json!({"color":"#111111","width":4,"cap":"butt","taper":[1, 0.5]}))
        ),
        create(
            "even",
            "vector",
            Some("frame"),
            icon(json!({"color":"#111111"}))
        ),
    ]);
    assert_eq!(s.batch(&p, 0, "design", ops).await["committedRevision"], 1);
    let pictures = |state: &'static str| {
        let (s, p) = (&s, &p);
        async move {
            let args = json!({"projectId":p,"revision":1,"frameId":"frame","state":state,
                "viewport":{"width":400,"height":300},"waitMs":10_000});
            let job = s.call("render_frame", args).await;
            let id = job["jobId"].as_str().unwrap();
            s.wait_job(id).await;
            let url = format!("{}/api/v1/jobs/{id}/pictures", s.url);
            let ask = || async {
                let answer = s.client.get(&url).send().await.unwrap();
                assert_eq!(answer.headers()["content-type"], "application/json");
                answer.json::<Value>().await.unwrap()
            };
            let first = ask().await;
            assert_eq!(ask().await, first);
            first
        }
    };
    // For each part, in the units of its view box.
    let line = |d: &str| json!({"outlines":[{"nodeId":"line","parts":[d, null]}]});
    assert_eq!(pictures("default").await, line("M2 14L22 13L22 11L2 10Z"));
    assert_eq!(pictures("hover").await, line("M2 13L22 12.5L22 11.5L2 11Z"));
    let gone = format!("{}/api/v1/jobs/none/pictures", s.url);
    assert_eq!(s.client.get(gone).send().await.unwrap().status(), 404);
}
