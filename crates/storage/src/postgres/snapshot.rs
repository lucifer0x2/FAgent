use super::*;
use crate::{Retention, Snapshot};
use ::postgres::GenericClient;
use std::{collections::BTreeSet, sync::Arc};

mod stored;
pub(super) use stored::Stored;

const ENTITIES: &str = "SELECT kind,id,data FROM entities WHERE project_id=$1 UNION ALL SELECT 'binary',content_hash,'' FROM binaries WHERE project_id=$1";

/// A snapshot with the generation and namespace that authorized it.
pub(super) type Identified = (Arc<Snapshot>, i64, String);

/// The cache identity of a snapshot read with this generation and namespace.
pub(super) fn identity(
    project_id: String,
    schema_version: u32,
    revision: u64,
    generation: i64,
    namespace: &str,
) -> crate::SnapshotCacheIdentity {
    crate::SnapshotCacheIdentity {
        project_id,
        schema_version,
        revision,
        incarnation: format!("postgres:{generation}:{namespace}"),
        asset_readiness: vec![],
    }
}

/// Content hashes with a stored binary for one project.
pub(super) type Binaries = BTreeSet<String>;

/// The project's entities in one repeatable-read transaction, with the identity of
/// that same transaction.
pub(super) fn read(session: &mut Session, key: &str) -> Result<Identified> {
    let (mut tx, statements) = session.read_only()?;
    let mut db = Db::new(&mut tx, statements);
    let project = projects::lookup(&mut db, key, false)?;
    let generation = project.generation;
    let namespace = project.namespace.clone();
    let snapshot = entities(&mut db, project, true)?;
    tx.commit().map_err(sql)?;
    Ok((Arc::new(snapshot), generation, namespace))
}

pub(super) fn entities<C: GenericClient>(
    db: &mut Db<'_, C>,
    project: projects::ProjectRow,
    readiness: bool,
) -> Result<Snapshot> {
    let (mut snapshot, binaries) = entities_with_binaries(db, project)?;
    if readiness {
        apply_readiness(&mut snapshot, &binaries);
        fill_from_binaries(db, &mut snapshot);
    }
    Ok(snapshot)
}

/// Sizes of ready image assets and axes of fonts stored without them (imported before they were
/// recorded), read from their binaries. Nothing is written back.
fn fill_from_binaries<C: GenericClient>(db: &mut Db<'_, C>, snapshot: &mut Snapshot) {
    let project = snapshot.project_id.clone();
    let mut read = |key: &String| {
        let limit = crate::MAX_ASSET_BYTES as i32;
        let row = db
            .query_opt(resources::BINARY, &[&project, key, &limit])
            .ok()??;
        row.get::<_, Option<Vec<u8>>>(0)
    };
    crate::image_size::fill_missing(&mut snapshot.assets, |asset| read(&asset.relative_key));
    crate::font_axes::fill_missing(&mut snapshot.fonts, |font| {
        read(font.content_hash.as_ref()?)
    });
}

/// Entities as stored, plus the project's binary hashes from the same query.
pub(super) fn entities_with_binaries<C: GenericClient>(
    db: &mut Db<'_, C>,
    project: projects::ProjectRow,
) -> Result<(Snapshot, Binaries)> {
    load(db, project, None)
}

/// As `entities_with_binaries`, also keeping each row's stored text for a write.
pub(super) fn entities_for_write<C: GenericClient>(
    db: &mut Db<'_, C>,
    project: projects::ProjectRow,
) -> Result<(Snapshot, Binaries, Stored)> {
    let mut stored = Stored::default();
    let (snapshot, binaries) = load(db, project, Some(&mut stored))?;
    stored.sort();
    Ok((snapshot, binaries, stored))
}

fn load<C: GenericClient>(
    db: &mut Db<'_, C>,
    project: projects::ProjectRow,
    mut stored: Option<&mut Stored>,
) -> Result<(Snapshot, Binaries)> {
    let mut snapshot = header(project);
    let mut binaries = Binaries::new();
    for row in db.query(ENTITIES, &[&snapshot.project_id])? {
        let kind: &str = row.get(0);
        let data: &str = row.get(2);
        macro_rules! push {
            ($field:ident) => {{
                snapshot.$field.push(serde_json::from_str(data)?);
                if let (Some(stored), Some(entity)) = (stored.as_mut(), snapshot.$field.last()) {
                    stored.$field.push((entity.id.clone(), data.to_owned()));
                }
            }};
        }
        match kind {
            "node" => push!(nodes),
            "token" => push!(tokens),
            "style" => push!(styles),
            "asset" => push!(assets),
            "font" => push!(fonts),
            "note" => push!(notes),
            "binary" => {
                binaries.insert(row.get(1));
            }
            _ => {
                return Err(crate::StorageError::new(
                    "STORAGE_FAILED",
                    "Project contains unsupported entity data",
                ))
            }
        }
    }
    crate::past::sort(&mut snapshot);
    Ok((snapshot, binaries))
}

fn header(project: projects::ProjectRow) -> Snapshot {
    let meta = project.meta;
    Snapshot {
        schema_version: meta.schema_version,
        project_id: meta.project_id,
        slug: meta.slug,
        name: meta.name,
        revision: meta.revision,
        nodes: vec![],
        tokens: vec![],
        styles: vec![],
        assets: vec![],
        fonts: vec![],
        notes: vec![],
        retention: Retention {
            oldest_commit_revision: project.oldest,
            idempotency_policy: "Retained for project lifetime; no expiration".into(),
        },
    }
}

/// Asset status follows its binary; an asset-backed font follows its asset.
/// Bundled fonts keep their stored status. Requires `past::sort` first.
pub(super) fn apply_readiness(snapshot: &mut Snapshot, binaries: &Binaries) {
    for asset in &mut snapshot.assets {
        asset.status = if binaries.contains(&asset.content_hash) {
            "ready"
        } else {
            "missing"
        }
        .into();
    }
    for font in &mut snapshot.fonts {
        if let Some(id) = &font.asset_id {
            // Assets are sorted by id; the lower bound is the first match.
            let assets = &snapshot.assets;
            let index = assets.partition_point(|asset| &asset.id < id);
            font.status = assets
                .get(index)
                .filter(|asset| &asset.id == id)
                .map_or("missing", |asset| asset.status.as_str())
                .into();
        }
    }
}
