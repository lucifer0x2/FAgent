use super::{
    super::{renders::Renders, turn, File},
    *,
};
use crate::{jobs::Prepared, RenderBackend};
use fagent_storage::{read_scope::resource_builds, Store};

struct Design {
    root: tempfile::TempDir,
    state: AppState,
    project: String,
}

impl Design {
    /// The screens `a`, which holds `x`, and `b`, rendered by the native backend.
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let project = store.create_project("looks", "Looks").unwrap();
        let project = project.id().to_owned();
        let config = Config::for_backend(root.path().into(), 0, RenderBackend::Vello);
        let state = AppState::new(store, config);
        let design = Self {
            root,
            state,
            project,
        };
        let frame = |id: &str| json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":40,"height":30,"fill":"#ffffff"}});
        let seed = json!([
            {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
            frame("a"),
            frame("b"),
            {"op":"create_node","id":"x","kind":"rectangle","parentId":"a","props":{"width":10,"height":10}},
        ]);
        design.commit(seed).await;
        design
    }

    /// A commit on top of whatever is there, as a non-strict batch makes it.
    async fn commit(&self, operations: Value) -> Value {
        let args = json!({"projectId":self.project,"idempotencyKey":uuid::Uuid::new_v4().simple().to_string(),"operations":operations});
        domain::mutate(&self.state, "apply_batch", args)
            .await
            .unwrap()
    }

    /// The project as a caller reads it now.
    fn read(&self) -> SharedSnapshot {
        let store = &self.state.store;
        store.reader_snapshot(&self.project).unwrap().shared
    }
}

/// The deadline of a call made now.
fn soon() -> Instant {
    Instant::now() + Duration::from_millis(MAX_WAIT_MS)
}

/// Storage that cannot give the committed revision back (here one it never had) ends the
/// picture, not the result: `preview` names the revision and the reason.
#[tokio::test]
async fn a_revision_that_cannot_be_read_is_an_error_in_the_preview_alone() {
    let d = Design::new().await;
    let done = json!({"projectId":d.project,"committedRevision":9,"changedIds":["a"]});
    let (about, png) = look(&d.state, None, &done, 256, soon()).await;
    assert_eq!(about["revision"], 9);
    assert_eq!(about["error"]["code"], "REVISION_UNAVAILABLE", "{about}");
    assert!(png.is_none() && about.get("nodeIds").is_none());
}

/// Another writer moves `x` to `b` between the read before a batch and its commit, which
/// deletes `x`: the screen that lost it is `b`, whatever the caller had seen before.
#[tokio::test]
async fn frames_are_those_the_commit_changed_not_an_earlier_one_of_somebody_else() {
    let d = Design::new().await;
    let seen = d.read();
    d.commit(json!([{"op":"reparent_node","id":"x","parentId":"b"}]))
        .await;
    let done = d.commit(json!([{"op":"delete_subtree","id":"x"}])).await;
    for before in [Some(seen), None] {
        let (about, png) = look(&d.state, before, &done, 256, soon()).await;
        assert_eq!(about["nodeIds"], json!(["b"]), "{about}");
        assert!(about.get("incomplete").is_none(), "{about}");
        assert!(png.is_some());
    }
}

/// The revision under the commit can be gone while the commit itself is still readable. What
/// the comparison would have told is then not known, and `incomplete` says so.
#[tokio::test]
async fn a_commit_without_a_readable_predecessor_says_what_it_does_not_know() {
    let d = Design::new().await;
    let deleted = json!([
        {"op":"delete_subtree","id":"x"},
        {"op":"update_node","id":"b","props":{"fill":"#000000"}},
    ]);
    let done = d.commit(deleted).await;
    let db = rusqlite::Connection::open(d.root.path().join("looks/db.sql")).unwrap();
    db.execute("UPDATE commits SET before_json = NULL", [])
        .unwrap();
    let (about, png) = look(&d.state, None, &done, 256, soon()).await;
    assert_eq!(about["nodeIds"], json!(["b"]), "{about}");
    let incomplete = about["incomplete"].as_str().unwrap();
    assert!(incomplete.contains("Revision 1 "), "{incomplete}");
    assert!(png.is_some());
}

/// Others are drawing for longer than the call may wait: the commit's result comes back in
/// time, with the frames it could not show as pending, and the next call shows them.
#[tokio::test]
async fn a_commit_is_not_held_back_by_the_previews_of_others() {
    let d = Design::new().await;
    let done = d
        .commit(json!([{"op":"update_node","id":"a","props":{"fill":"#ff0000"}},{"op":"update_node","id":"b","props":{"fill":"#ff0000"}}]))
        .await;
    let (about, png) = look(&d.state, None, &done, 256, soon()).await;
    assert_eq!(about["nodeIds"], json!(["a", "b"]), "both are rendered now");
    assert!(png.is_some());

    let others = turn().await;
    let started = Instant::now();
    let deadline = started + Duration::from_millis(1500);
    let (about, png) = look(&d.state, None, &done, 256, deadline).await;
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(
        about,
        json!({"revision":2,"nodeIds":[],"pending":["a","b"]})
    );
    assert!(png.is_none());

    drop(others);
    let (about, _) = look(&d.state, None, &done, 256, soon()).await;
    assert_eq!(about["nodeIds"], json!(["a", "b"]));
    assert!(about.get("pending").is_none());
}

/// Others hold the revisions they compare for longer than the call may wait: it reads none of
/// its own, and the commit's result comes back in time.
#[tokio::test]
async fn a_preview_reads_no_revision_before_its_turn() {
    let d = Design::new().await;
    let done = d
        .commit(json!([{"op":"update_node","id":"a","props":{"fill":"#ff0000"}}]))
        .await;
    let others = (Reading::turn(soon()).await, Reading::turn(soon()).await);
    let deadline = Instant::now() + Duration::from_millis(300);
    let (about, png) = look(&d.state, None, &done, 256, deadline).await;
    assert!(Instant::now() < deadline + Duration::from_secs(4));
    assert_eq!(about["error"]["code"], "PREVIEW_UNAVAILABLE", "{about}");
    assert_eq!(about["revision"], 2);
    assert!(png.is_none());
    drop(others);
    let (about, _) = look(&d.state, None, &done, 256, soon()).await;
    assert_eq!(about["nodeIds"], json!(["a"]));
}

/// A replay shows a past revision, which has to be validated as a whole: once for all of its
/// frames. Their jobs are the ones they had when it was the latest.
#[tokio::test]
async fn the_frames_of_a_past_revision_are_prepared_from_one_view() {
    let d = Design::new().await;
    let latest = d.read();
    let past = SharedSnapshot::past(d.state.store.snapshot(&d.project).unwrap());
    let config = &d.state.config;
    let before = resource_builds();
    let frames = ["b", "page", "a"].map(String::from).to_vec();
    let (ready, omitted) = renders(&past, frames, config).unwrap();
    assert_eq!(resource_builds() - before, 1);
    assert_eq!(omitted, ["page"]);
    assert_eq!(ready.len(), 2);
    for (request, prepared) in ready {
        let one = Prepared::shared(&latest, request.clone(), config, None).unwrap();
        let alone = Prepared::shared(&past, request, config, None).unwrap();
        let prepared = prepared.unwrap();
        assert_eq!((&prepared.key, &prepared.scene), (&one.key, &one.scene));
        assert_eq!(prepared.key, alone.key);
        assert_eq!(prepared.input, one.input);
    }
}

/// After the deadline a frame that lost its job is not asked for again, which would read the
/// project once more.
#[tokio::test]
async fn a_frame_without_a_job_is_pending_after_the_deadline() {
    let d = Design::new().await;
    let (renders, _) = renders(&d.read(), vec!["a".into()], &d.state.config).unwrap();
    let asked = Asked::of(&d.state, renders).await;
    let Ok(Fate::Pending(job) | Fate::Ready(job, _)) = &asked.0[0].1 else {
        panic!("the frame has a job");
    };
    let job = job.clone();
    d.state.jobs.evict(&job).await;
    let asked = Asked(vec![(asked.0[0].0.clone(), Ok(Fate::Pending(job)))]);
    let before = d.state.jobs.records().await.len();
    let renders = asked.wait(&d.state, &d.project, Instant::now()).await;
    assert!(matches!(renders.0[0].1, Fate::Pending(_)));
    assert_eq!(d.state.jobs.records().await.len(), before);
}

/// A waiting call holds no image, so other jobs can take the place of its record meanwhile.
#[tokio::test]
async fn a_frame_whose_record_went_while_the_call_waited_is_pending() {
    let d = Design::new().await;
    let size = json!({"scale":1,"width":40,"height":30});
    let ready = Fate::Ready("job_gone".into(), File::of(&size).unwrap());
    let mut renders = Renders(vec![("a".into(), ready)]);
    assert!(renders.picture(&d.state, 256, soon()).await.is_none());
    assert!(matches!(renders.0[0].1, Fate::Pending(_)));
}
