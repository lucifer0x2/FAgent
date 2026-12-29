use super::*;

#[test]
fn the_event_names_ids_and_codes_only() {
    let error = StorageError::validation("width", "Expected a number, got secret text")
        .on_node("n1", "frame");
    let line = event("p1", &error);
    assert_eq!(
        line,
        json!({"event":"node_memory_admission","project":"p1","code":"VALIDATION_FAILED",
            "field":"width","node":"n1"})
    );
    assert!(!line.to_string().contains("secret"));
}

#[test]
fn the_event_keeps_only_the_fixed_head_of_the_field() {
    for (field, head) in [
        ("props.privateKeyName", "props"),
        ("props.overrides.customer-target.text", "props"),
        ("states[secretState].fill", "states"),
        ("layout.userKey", "layout"),
        ("links[0].to", "links"),
        ("width", "width"),
    ] {
        let error = StorageError::validation(field, "bad").on_node("n1", "frame");
        let line = event("p1", &error);
        assert_eq!(line["field"], head, "{field}");
        for secret in ["privateKeyName", "customer", "secretState", "userKey"] {
            assert!(!line.to_string().contains(secret), "{field}");
        }
    }
}

mod checks {
    use super::super::*;
    use crate::{Begin, ManualClock, MemoryConfig, NodeMemory, Operation};
    use fagent_scene_input::{NodeKind, Snapshot};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    /// Long enough for a loaded machine; reached only when something blocks.
    const PATIENCE: Duration = Duration::from_secs(20);

    fn loaded() -> (NodeMemory, HotProject) {
        let nodes = json!([
            {"id":"p","kind":"page","parentId":null,"sortKey":0,"props":{}},
            {"id":"f","kind":"frame","parentId":"p","sortKey":0,"props":{"width":9,"height":9}},
        ]);
        let snapshot: Snapshot = serde_json::from_value(json!({
            "schemaVersion":4,"projectId":"proj","slug":"s","name":"n","revision":7,
            "nodes":nodes,"tokens":[],"styles":[],"assets":[],"fonts":[],"notes":[],
            "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"},
        }))
        .unwrap();
        let memory = NodeMemory::new(MemoryConfig::default(), Arc::new(ManualClock::default()));
        let project = memory.load(snapshot).unwrap();
        (memory, project)
    }

    fn write(project: &HotProject, id: &str) {
        let create = Operation::CreateNode {
            id: id.into(),
            kind: NodeKind::Rectangle,
            parent_id: Some("f".into()),
            props: json!({"width":1,"height":1}),
            index: None,
        };
        match project.begin(project.view().metadata().revision, &[create]) {
            Ok(Begin::Ready(prepared)) => drop(prepared.commit()),
            _ => panic!("{id} was not written"),
        }
    }

    #[test]
    fn a_write_does_not_wait_for_a_slow_validation_and_ends_it() {
        let (memory, project) = loaded();
        let (began, begun) = mpsc::channel();
        let (written, wait) = mpsc::channel::<()>();
        std::thread::scope(|scope| {
            let check = scope.spawn(|| {
                project.validate_by(&|| true, move |_, wanted| {
                    assert!(wanted());
                    began.send(()).unwrap();
                    let written = wait.recv_timeout(PATIENCE);
                    assert!(written.is_ok(), "the write waits for the validation");
                    // As `Candidate::validate_while` between two nodes.
                    wanted().then_some(Ok(()))
                })
            });
            begun.recv_timeout(PATIENCE).unwrap();
            write(&project, "a");
            assert_eq!(project.view().metadata().revision, 8);
            written.send(()).unwrap();
            assert!(check.join().unwrap().is_none(), "about an old revision");
        });
        assert_eq!(memory.stats().admissions, 0);
        // The next one looks at the revision of its time.
        assert_eq!(project.validate(&|| true).unwrap().revision, 8);
        assert_eq!(memory.stats().admissions, 1);
    }

    #[test]
    fn a_validation_nobody_wants_any_more_is_given_up() {
        let (memory, project) = loaded();
        assert!(project.validate(&|| false).is_none());
        assert_eq!(memory.stats().admissions, 0);
    }
}
