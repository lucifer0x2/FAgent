//! Task 39 (FB-16/FB-48) on PostgreSQL: every write type rewinds exactly, and a
//! database created by the previous binary gains `commits.before_rows` on startup.
mod past_support;
mod postgres_support;
use fagent_storage::*;
use past_support::{check_all, run};
use postgres_support::*;
use std::sync::{Mutex, MutexGuard};

/// The migration test drops `commits.before_rows` for the whole shared database, so
/// the tests in this binary never overlap, even without `--test-threads=1`.
static SHARED_DATABASE: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    SHARED_DATABASE.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_rewinds_every_write_type_to_every_earlier_revision() {
    let _guard = exclusive();
    let (_backend, storage) = setup();
    let p = project(&storage, "past");
    let saved = run(&p);
    check_all(&p, &saved);
    let latest = saved.len() as u64 - 1;
    assert_eq!(
        p.revision_snapshot(latest + 1).unwrap(),
        RevisionSnapshot::Unavailable {
            current: latest,
            oldest: 0
        }
    );
    // A cold backend (empty node memory) rebuilds the same revisions.
    let cold = Storage::from_shared(std::sync::Arc::new(backend()));
    check_all(&cold.open_project(p.id()).unwrap(), &saved);
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_commits_of_the_previous_binary_have_no_before_images() {
    let _guard = exclusive();
    let (_backend, storage) = setup();
    let p = project(&storage, "legacy");
    p.apply_batch(request(p.id(), 0, "one", page("One")))
        .unwrap();
    let mut client = sql();
    client
        .batch_execute("ALTER TABLE fagent_runtime_v1.commits DROP COLUMN before_rows")
        .unwrap();
    // Startup of the new binary adds the column back; old commits keep NULL.
    let storage = Storage::from_shared(std::sync::Arc::new(backend()));
    let p = storage.open_project(p.id()).unwrap();
    let column = "SELECT count(*) FROM information_schema.columns WHERE table_schema='fagent_runtime_v1' AND table_name='commits' AND column_name='before_rows'";
    assert_eq!(client.query_one(column, &[]).unwrap().get::<_, i64>(0), 1);
    assert_eq!(
        p.revision_snapshot(0).unwrap(),
        RevisionSnapshot::Unavailable {
            current: 1,
            oldest: 1
        }
    );
    let one = p.snapshot().unwrap();
    p.apply_batch(request(p.id(), 1, "two", rename("Two")))
        .unwrap();
    assert_eq!(
        p.revision_snapshot(1).unwrap(),
        RevisionSnapshot::Ready(one)
    );
}
