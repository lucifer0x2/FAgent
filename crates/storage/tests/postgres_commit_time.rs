//! Task 62, step 4a: PostgreSQL stores when a commit was made. A database of the version before
//! gains `commits.created_at` on startup, with NULL for the commits it has, and both versions
//! can share it. Every test has a schema of its own.
mod postgres_support;
use fagent_storage::*;
use postgres_support::*;
use std::time::SystemTime;

/// What the version before runs at every start, without the tables of the viewer.
const TABLES_BEFORE: &str = "
    CREATE TABLE IF NOT EXISTS schema_registry (
        singleton BOOLEAN PRIMARY KEY CHECK(singleton), version INTEGER NOT NULL,
        namespace TEXT NOT NULL);
    INSERT INTO schema_registry(singleton,version,namespace)
        VALUES(true,1,'before') ON CONFLICT DO NOTHING;
    CREATE TABLE IF NOT EXISTS projects (
        project_id TEXT PRIMARY KEY, slug TEXT NOT NULL UNIQUE, name BYTEA NOT NULL,
        schema_version INTEGER NOT NULL, revision BIGINT NOT NULL CHECK(revision>=0),
        generation BIGINT GENERATED ALWAYS AS IDENTITY, oldest_revision BIGINT NOT NULL DEFAULT 1);
    CREATE TABLE IF NOT EXISTS entities (
        project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
        kind TEXT NOT NULL CHECK(kind IN ('node','token','style','asset','font','note')),
        id TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(project_id,kind,id));
    CREATE TABLE IF NOT EXISTS binaries (
        project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
        content_hash TEXT NOT NULL, bytes BYTEA NOT NULL,
        PRIMARY KEY(project_id,content_hash));
    CREATE TABLE IF NOT EXISTS commits (
        project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
        revision BIGINT NOT NULL, base_revision BIGINT NOT NULL, batch_id TEXT NOT NULL,
        operations TEXT NOT NULL, changed_ids TEXT NOT NULL, PRIMARY KEY(project_id,revision));
    CREATE TABLE IF NOT EXISTS idempotency (
        project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
        key TEXT NOT NULL, request_hash TEXT NOT NULL, response TEXT NOT NULL,
        import_asset TEXT, PRIMARY KEY(project_id,key));
    ALTER TABLE projects ADD COLUMN IF NOT EXISTS privacy_status TEXT NOT NULL DEFAULT 'private'
        CHECK(privacy_status IN ('private','public'));
    ALTER TABLE commits ADD COLUMN IF NOT EXISTS before_rows TEXT;";

/// How the version before writes a commit: the columns by name, in one statement with the revision.
const COMMIT_BEFORE: &str = "WITH revised AS (UPDATE projects SET revision=$2 WHERE project_id=$1)
    INSERT INTO commits(project_id,revision,base_revision,batch_id,operations,changed_ids,before_rows)
    VALUES($1,$2,$2-1,'before-'||$2,'[]','[]','[]')";

/// A database of the version before, holding one project.
fn database_before() -> (OwnSchema, postgres::Client) {
    let schema = OwnSchema::new();
    sql()
        .batch_execute(&format!("CREATE SCHEMA \"{}\"", schema.0))
        .unwrap();
    let mut client = schema.sql();
    client.batch_execute(TABLES_BEFORE).unwrap();
    client
        .execute(
            "INSERT INTO projects(project_id,slug,name,schema_version,revision)
             VALUES('p','p','p'::bytea,$1,0)",
            &[&(SCHEMA_VERSION as i32)],
        )
        .unwrap();
    (schema, client)
}

/// The time of every commit of a project, in the order of revisions.
fn times(client: &mut postgres::Client, project: &str) -> Vec<Option<SystemTime>> {
    client
        .query(
            "SELECT created_at FROM commits WHERE project_id=$1 ORDER BY revision",
            &[&project],
        )
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect()
}

/// Every column of `commits` with its default, and every stored row version.
fn stored(client: &mut postgres::Client) -> Vec<String> {
    client
        .query(
            "SELECT attnum||' '||attname||' '||coalesce(pg_get_expr(adbin,adrelid),'-')
               FROM pg_attribute LEFT JOIN pg_attrdef ON adrelid=attrelid AND adnum=attnum
              WHERE attrelid='commits'::regclass AND attnum>0
             UNION ALL
             SELECT revision||' '||xmin||' '||ctid::text FROM commits
             ORDER BY 1",
            &[],
        )
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect()
}

fn database_time(client: &mut postgres::Client) -> SystemTime {
    client
        .query_one("SELECT clock_timestamp()", &[])
        .unwrap()
        .get(0)
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn commits_of_the_version_before_have_no_time_and_new_ones_do() {
    let (schema, mut client) = database_before();
    for revision in 1..=2_i64 {
        client.execute(COMMIT_BEFORE, &[&"p", &revision]).unwrap();
    }
    let before = stored(&mut client);
    let ready = probe_postgres(&schema.config()).unwrap();
    assert!(matches!(ready, PostgresProbe::Ready { projects: 1, .. }));
    assert_eq!(stored(&mut client), before, "the probe only reads");

    let p = schema.storage().open_project("p").unwrap();
    assert_eq!(times(&mut client, "p"), [None, None]);
    let start = database_time(&mut client);
    p.apply_batch(request("p", 2, "after", page("After")))
        .unwrap();
    let made = times(&mut client, "p");
    assert_eq!(made[..2], [None, None]);
    let new = made[2].expect("a new commit has a time");
    assert!(start <= new && new <= database_time(&mut client));
    assert_eq!(p.commits_after(0, 10).unwrap().len(), 3);

    let after = stored(&mut client);
    let reopened = schema.storage().open_project("p").unwrap();
    assert_eq!(stored(&mut client), after, "a second start changes nothing");
    assert_eq!(times(&mut client, "p"), made);
    assert_eq!(reopened.snapshot().unwrap(), p.snapshot().unwrap());
    assert_eq!(probe_postgres(&schema.config()).unwrap(), ready);
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn a_server_of_the_version_before_keeps_writing_and_its_commits_get_a_time() {
    let (schema, mut client) = database_before();
    // A server keeps its statements prepared, so this one is older than the column.
    let commit = client.prepare(COMMIT_BEFORE).unwrap();
    client.execute(&commit, &[&"p", &1_i64]).unwrap();
    let p = schema.storage().open_project("p").unwrap();
    client.execute(&commit, &[&"p", &2_i64]).unwrap();
    p.apply_batch(request("p", 2, "new", page("New"))).unwrap();

    // It starts again after the new version did.
    let after = stored(&mut client);
    let mut restarted = schema.sql();
    restarted.batch_execute(TABLES_BEFORE).unwrap();
    assert_eq!(stored(&mut client), after);
    restarted.execute(COMMIT_BEFORE, &[&"p", &4_i64]).unwrap();

    let made = times(&mut client, "p");
    assert_eq!(made[0], None);
    assert!(made[1..].iter().all(Option::is_some), "{made:?}");
    assert!(made.is_sorted(), "{made:?}");
    assert_eq!(p.commits_after(0, 10).unwrap().len(), 4);
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn a_start_on_a_current_database_waits_for_no_open_transaction() {
    let schema = OwnSchema::new();
    let p = project(&schema.storage(), "busy");
    let mut client = schema.sql();
    let mut open = client.transaction().unwrap();
    // What a server holds while it writes; `ALTER TABLE` would run into the lock timeout.
    open.batch_execute("LOCK TABLE projects, commits IN ROW EXCLUSIVE MODE")
        .unwrap();
    PostgresBackend::with_config(schema.config()).unwrap();
    open.rollback().unwrap();
    p.apply_batch(request(p.id(), 0, "one", page("One")))
        .unwrap();
    assert!(times(&mut client, p.id())[0].is_some());
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn times_follow_the_revisions_when_an_older_transaction_commits_later() {
    let schema = OwnSchema::new();
    let p = project(&schema.storage(), "order");
    let (mut client, mut reader) = (schema.sql(), schema.sql());
    // It begins first and gets to write second, as one that waited for the project row does.
    let mut waited = client.transaction().unwrap();
    waited.query_one("SELECT now()", &[]).unwrap();
    p.apply_batch(request(p.id(), 0, "one", page("One")))
        .unwrap();
    waited.execute(COMMIT_BEFORE, &[&p.id(), &2_i64]).unwrap();
    waited.commit().unwrap();
    let made = times(&mut reader, p.id());
    assert!(made[0].is_some() && made[0] < made[1], "{made:?}");
}
