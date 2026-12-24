//! Task 39 benchmark on SQLite: before-image bytes and the commit-time cost of writing
//! them (`history.before_images` phase) per commit type, and the time to rebuild a
//! revision 1, 10, 100 and 1,000 commits back, on a generated project
//! (`PAST_BENCH_NODES` expanded nodes, default 200k) in a temporary data root.
//! Prints counts, bytes and timings only, one JSON line per row; nothing is written
//! to the repository.
//!
//! `cargo test --release -p fagent-storage --features large-project-bench \
//!   --test past_revision_bench -- --ignored --nocapture`
#![cfg(feature = "large-project-bench")]
use fagent_storage::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

const RUNS: usize = 10;
const WARMUP: usize = 2;

/// Generates the fixture into `dir`, a per-run temporary directory, so parallel runs
/// with the same node count never share a file and nothing is left behind.
fn generate(dir: &Path, nodes: usize) -> Snapshot {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out = dir.join(format!("past-{nodes}.json"));
    let status = Command::new("node")
        .arg(manifest.join("../node-memory/fixtures/generate.mjs"))
        .args(["--nodes", &nodes.to_string(), "--seed", "7", "--out"])
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .status()
        .expect("node on PATH");
    assert!(status.success());
    serde_json::from_slice(&std::fs::read(out).unwrap()).unwrap()
}

/// Writes the generated rows into the project's database, as stored rows.
fn seed(db: &Path, s: &Snapshot) {
    let mut conn = rusqlite::Connection::open(db).unwrap();
    let tx = conn.transaction().unwrap();
    {
        let mut node = tx
            .prepare(
                "INSERT INTO nodes(id,parent_id,sort_key,kind,props_json) VALUES(?1,?2,?3,?4,?5)",
            )
            .unwrap();
        for n in &s.nodes {
            let props = serde_json::to_string(&n.props).unwrap();
            let row = rusqlite::params![n.id, n.parent_id, n.sort_key, n.kind.as_str(), props];
            node.execute(row).unwrap();
        }
        let mut font = tx
            .prepare("INSERT OR REPLACE INTO fonts(id,data_json) VALUES(?1,?2)")
            .unwrap();
        for f in &s.fonts {
            let data = serde_json::to_string(f).unwrap();
            font.execute(rusqlite::params![f.id, data]).unwrap();
        }
    }
    tx.commit().unwrap();
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

struct Bench {
    db: PathBuf,
    p: Arc<ProjectHandle>,
    revision: u64,
}

impl Bench {
    /// Commits `ops`, returning (wall ms, before-image phase µs).
    fn commit(&mut self, ops: Value) -> (f64, f64) {
        let request = BatchRequest {
            project_id: self.p.id().into(),
            expected_revision: Some(self.revision),
            strict: false,
            idempotency_key: format!("bench-{}", self.revision),
            operations: serde_json::from_value(ops).unwrap(),
        };
        bench_phase::take();
        let start = Instant::now();
        let result = self.p.apply_batch(request).unwrap();
        let wall = start.elapsed().as_secs_f64() * 1e3;
        let images: u64 = bench_phase::take()
            .into_iter()
            .filter(|(name, _)| *name == "history.before_images")
            .map(|(_, us)| us)
            .sum();
        self.revision = result.committed_revision;
        (wall, images as f64)
    }

    /// Stored before-image bytes of the latest commit.
    fn last_bytes(&self) -> i64 {
        let conn = rusqlite::Connection::open(&self.db).unwrap();
        conn.query_row(
            "SELECT octet_length(before_json) FROM commits ORDER BY revision DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// One row per commit type: `ops(run)` is committed WARMUP + RUNS times.
    fn case(&mut self, name: &str, mut ops: impl FnMut(usize) -> Value) {
        let (mut walls, mut phases, mut bytes) = (vec![], vec![], 0);
        for run in 0..WARMUP + RUNS {
            let (wall, phase) = self.commit(ops(run));
            if run >= WARMUP {
                walls.push(wall);
                phases.push(phase);
                bytes = self.last_bytes();
            }
        }
        let row = json!({"case":name,"runs":RUNS,"commitMs":round(median(walls)),
            "beforeImagesUs":median(phases),"beforeImageBytes":bytes});
        println!("{row}");
    }
}

#[test]
#[ignore = "large-project benchmark; run explicitly"]
fn past_revision_costs_on_a_generated_project() {
    let nodes = std::env::var("PAST_BENCH_NODES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(200_000);
    let fixture_dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let fixture = generate(fixture_dir.path(), nodes);
    drop(fixture_dir);
    let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    drop(
        Store::open(root.path())
            .unwrap()
            .create_project("bench", "Bench")
            .unwrap(),
    );
    let db = root.path().join("bench/db.sql");
    seed(&db, &fixture);
    let storage = Storage::from(Store::open(root.path()).unwrap());
    let p = storage.open_project("bench").unwrap();
    let text = fixture
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Text && n.parent_id.is_some())
        .unwrap()
        .id
        .clone();
    let mut sections: Vec<&Node> = fixture
        .nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Frame && n.parent_id.as_deref() == Some("root_5"))
        .collect();
    sections.sort_by_key(|n| n.id.clone());
    let section = sections[0].id.clone();
    let start = Instant::now();
    let loaded = p.snapshot().unwrap();
    let load_ms = start.elapsed().as_secs_f64() * 1e3;
    println!(
        "{}",
        json!({"case":"project","nodes":loaded.nodes.len(),"coldSnapshotMs":round(load_ms)})
    );
    let mut bench = Bench { db, p, revision: 0 };
    bench.case(
        "props_edit",
        |run| json!([{"op":"update_node","id":text,"props":{"text":format!("Edit {run}")}}]),
    );
    bench.case("reparent_section", |run| {
        let parent = if run % 2 == 0 { "root_6" } else { "root_5" };
        json!([{"op":"reparent_node","id":section,"parentId":parent}])
    });
    bench.case("token_write", |run| {
        json!([{"op":"upsert_token","token":{"id":"tok","name":"Tok","type":"color","value":format!("#0000{:02x}", run)}}])
    });
    bench.case("note_create", |run| {
        json!([{"op":"create_note","id":format!("note_{run}"),"nodeId":text,"text":"Bench note"}])
    });
    // One delete of the largest root frame: every deleted row is stored.
    let (largest, size) = largest_root(&fixture);
    let (wall, phase) = bench.commit(json!([{"op":"delete_subtree","id":largest}]));
    let row = json!({"case":"delete_root_frame","runs":1,"deletedNodes":size,"commitMs":round(wall),
        "beforeImagesUs":phase,"beforeImageBytes":bench.last_bytes()});
    println!("{row}");
    // Rebuild depth: fill up to 1,000 commits of small edits, then rewind.
    while bench.revision < MAX_REWIND_COMMITS as u64 {
        let run = bench.revision;
        bench
            .commit(json!([{"op":"update_node","id":text,"props":{"text":format!("Fill {run}")}}]));
    }
    let latest = bench.revision;
    let latest_ms = median(
        (0..5)
            .map(|_| {
                let start = Instant::now();
                bench.p.snapshot().unwrap();
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect(),
    );
    println!(
        "{}",
        json!({"case":"latest_snapshot","ms":round(latest_ms)})
    );
    for depth in [1u64, 10, 100, 1000] {
        let ms = median(
            (0..5)
                .map(|_| {
                    let start = Instant::now();
                    let past = bench.p.revision_snapshot(latest - depth).unwrap();
                    let ms = start.elapsed().as_secs_f64() * 1e3;
                    assert!(matches!(past, RevisionSnapshot::Ready(_)), "depth {depth}");
                    ms
                })
                .collect(),
        );
        println!("{}", json!({"case":"rebuild","depth":depth,"ms":round(ms)}));
    }
    let conn = rusqlite::Connection::open(&bench.db).unwrap();
    let (commits, total): (i64, i64) = conn
        .query_row(
            "SELECT count(*),coalesce(sum(octet_length(before_json)),0) FROM commits",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    println!(
        "{}",
        json!({"case":"history","commits":commits,"beforeImageBytes":total})
    );
}

/// The root frame (`root_N`) with the most authored descendants, and their count.
fn largest_root(s: &Snapshot) -> (String, usize) {
    let parent: std::collections::HashMap<&str, Option<&str>> = s
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.parent_id.as_deref()))
        .collect();
    let mut sizes: std::collections::BTreeMap<&str, usize> = Default::default();
    for node in &s.nodes {
        let mut id = node.id.as_str();
        while let Some(Some(p)) = parent.get(id) {
            if p.starts_with("root_") {
                *sizes.entry(p).or_default() += 1;
                break;
            }
            id = p;
        }
    }
    let (id, size) = sizes.into_iter().max_by_key(|(_, n)| *n).unwrap();
    (id.to_owned(), size + 1)
}
