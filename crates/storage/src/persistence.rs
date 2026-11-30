use crate::*;
mod memory;

impl Project {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn persist(
        &self,
        conn: &mut Connection,
        before: &Snapshot,
        after: &Candidate,
        key: &str,
        request_hash: &str,
        ops: &Value,
        result: &BatchResult,
        metrics: &mut BatchMetrics,
    ) -> Result<()> {
        let time = Instant::now();
        let tx = begin(conn, before.revision)?;
        let old = Candidate::from_snapshot(before);
        // Every (kind, id) this commit writes, for its before-images.
        let mut written: Vec<(&str, &str)> = vec![];
        for id in old.nodes.keys().filter(|id| !after.nodes.contains_key(*id)) {
            tx.execute("DELETE FROM nodes WHERE id=?1", [id])?;
            written.push(("node", id));
        }
        {
            let mut stmt=tx.prepare_cached("INSERT INTO nodes(id,parent_id,sort_key,kind,props_json) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET parent_id=excluded.parent_id,sort_key=excluded.sort_key,kind=excluded.kind,props_json=excluded.props_json")?;
            for n in after
                .nodes
                .values()
                .filter(|n| old.nodes.get(&n.id) != Some(*n))
            {
                stmt.execute(params![
                    n.id,
                    n.parent_id,
                    n.sort_key,
                    n.kind.as_str(),
                    serde_json::to_string(&n.props)?
                ])?;
                written.push(("node", &n.id));
            }
        }
        for t in after
            .tokens
            .values()
            .filter(|t| old.tokens.get(&t.id) != Some(*t))
        {
            tx.execute("INSERT INTO tokens(id,data_json) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data_json=excluded.data_json",params![t.id,serde_json::to_string(t)?])?;
            written.push(("token", &t.id));
        }
        for s in after
            .styles
            .values()
            .filter(|s| old.styles.get(&s.id) != Some(*s))
        {
            tx.execute("INSERT INTO styles(id,data_json) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data_json=excluded.data_json",params![s.id,serde_json::to_string(s)?])?;
            written.push(("style", &s.id));
        }
        for a in after
            .assets
            .values()
            .filter(|a| old.assets.get(&a.id) != Some(*a))
        {
            tx.execute("INSERT INTO assets(id,content_hash,relative_key,data_json) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET data_json=excluded.data_json",params![a.id,a.content_hash,a.relative_key,serde_json::to_string(a)?])?;
            written.push(("asset", &a.id));
        }
        for f in after
            .fonts
            .values()
            .filter(|f| old.fonts.get(&f.id) != Some(*f))
        {
            tx.execute("INSERT INTO fonts(id,data_json) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data_json=excluded.data_json",params![f.id,serde_json::to_string(f)?])?;
            written.push(("font", &f.id));
        }
        for id in old.notes.keys().filter(|id| !after.notes.contains_key(*id)) {
            tx.execute("DELETE FROM notes WHERE id=?1", [id])?;
            written.push(("note", id));
        }
        for n in after
            .notes
            .values()
            .filter(|n| old.notes.get(&n.id) != Some(*n))
        {
            tx.execute("INSERT INTO notes(id,data_json) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data_json=excluded.data_json",params![n.id,serde_json::to_string(n)?])?;
            written.push(("note", &n.id));
        }
        let images = bench_phase::time("history.before_images", || {
            past::BeforeImages::from_snapshot(before, written).encode()
        })?;
        let commit = CommitRow {
            base: before.revision,
            key,
            request_hash,
            ops,
            before: images.as_deref(),
        };
        finish(tx, commit, result, metrics, time)
    }
}

/// Opens the write transaction after the defensive revision check.
pub(crate) fn begin(conn: &mut Connection, base: u64) -> Result<rusqlite::Transaction<'_>> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Defensive check against writers bypassing the process/root lock.
    let actual = read_meta(&tx)?.revision;
    if actual != base {
        return Err(StorageError::conflict(actual));
    }
    Ok(tx)
}

/// The history row of one commit.
pub(crate) struct CommitRow<'a> {
    pub base: u64,
    pub key: &'a str,
    pub request_hash: &'a str,
    pub ops: &'a Value,
    /// Encoded before-images (`past::BeforeImages`), or `None` when over the cap.
    pub before: Option<&'a str>,
}

/// Writes the revision, history and replay response, then commits.
pub(crate) fn finish(
    tx: rusqlite::Transaction<'_>,
    commit: CommitRow<'_>,
    result: &BatchResult,
    metrics: &mut BatchMetrics,
    time: Instant,
) -> Result<()> {
    let CommitRow {
        base,
        key,
        request_hash,
        ops,
        before,
    } = commit;
    tx.execute("UPDATE project_meta SET current_revision=?1,updated_at=CURRENT_TIMESTAMP WHERE singleton=1",[result.committed_revision as i64])?;
    tx.execute("INSERT INTO commits(revision,base_revision,batch_id,ops_json,summary_json,before_json) VALUES(?1,?2,?3,?4,?5,?6)",params![result.committed_revision as i64,base as i64,key,serde_json::to_string(ops)?,serde_json::to_string(&result.changed_ids)?,before])?;
    tx.execute("INSERT INTO idempotency(key,request_hash,committed_revision,response_json) VALUES(?1,?2,?3,?4)",params![key,request_hash,result.committed_revision as i64,serde_json::to_string(result)?])?;
    metrics.sql_write_us = us(time);
    failpoint("before_commit");
    let time = Instant::now();
    tx.commit()?;
    metrics.commit_us = us(time);
    failpoint("after_commit");
    Ok(())
}
