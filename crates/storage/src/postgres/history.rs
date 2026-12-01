use super::*;
use crate::{Commit, StorageError};

const AFTER: &str = "SELECT revision,base_revision,batch_id,operations,changed_ids FROM commits WHERE project_id=$1 AND revision>$2 ORDER BY revision LIMIT $3";

pub(super) fn after(
    session: &mut Session,
    key: &str,
    revision: u64,
    limit: usize,
) -> Result<Vec<Commit>> {
    let (mut tx, statements) = session.read_only()?;
    let mut db = Db::new(&mut tx, statements);
    let project = projects::lookup(&mut db, key, false)?;
    if revision > project.meta.revision || revision.saturating_add(1) < project.oldest {
        let mut error = StorageError::new(
            "RESET_REQUIRED",
            "Event cursor is unavailable; refetch snapshot",
        );
        error.current_revision = Some(project.meta.revision);
        return Err(error);
    }
    let rows = db.query(
        AFTER,
        &[
            &project.meta.project_id,
            &(revision as i64),
            &(limit.clamp(1, 1000) as i64),
        ],
    )?;
    let commits = rows
        .into_iter()
        .map(|row| {
            Ok(Commit {
                revision: row.get::<_, i64>(0) as u64,
                base_revision: row.get::<_, i64>(1) as u64,
                batch_id: row.get(2),
                operations: crate::scoped::operations(serde_json::from_str(
                    &row.get::<_, String>(3),
                )?),
                changed_ids: serde_json::from_str(&row.get::<_, String>(4))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    tx.commit().map_err(sql)?;
    Ok(commits)
}

const SIZES: &str = "SELECT revision,octet_length(before_rows) FROM commits WHERE project_id=$1 AND revision<=$2 ORDER BY revision DESC LIMIT $3";
const IMAGES: &str = "SELECT revision,before_rows FROM commits WHERE project_id=$1 AND revision>$2 AND revision<=$3 ORDER BY revision DESC";

/// The before-images that rewind the latest snapshot at `current` to `revision`, read
/// in one repeatable-read transaction; see `past::window`.
pub(super) fn before_images(
    session: &mut Session,
    key: &str,
    revision: u64,
    current: u64,
) -> Result<crate::past::Window> {
    let (mut tx, statements) = session.read_only()?;
    let mut db = Db::new(&mut tx, statements);
    let project = projects::lookup(&mut db, key, false)?.meta.project_id;
    let limit = crate::past::MAX_REWIND_COMMITS as i64;
    let sizes: Vec<(u64, Option<u64>)> = db
        .query(SIZES, &[&project, &(current as i64), &limit])?
        .into_iter()
        .map(|row| {
            let size: Option<i32> = row.get(1);
            (row.get::<_, i64>(0) as u64, size.map(|s| s as u64))
        })
        .collect();
    let window = crate::past::window(current, revision, &sizes, || {
        let rows = db.query(IMAGES, &[&project, &(revision as i64), &(current as i64)])?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get::<_, i64>(0) as u64, row.get(1)))
            .collect())
    })?;
    tx.commit().map_err(sql)?;
    Ok(window)
}
