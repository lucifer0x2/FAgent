//! Past revisions rebuilt from per-commit before-images (Task 39).
//!
//! Each commit stores, next to its history, the previous stored row of every entity it
//! wrote (`null` when the entity did not exist). Revision R is the latest snapshot at C
//! with the before-images of commits C..R+1 applied newest first, then sorted as a
//! database read sorts. Nothing is cached and nothing enters node memory.
use crate::*;
use fagent_node_memory::Rows;
use fagent_scene_input::read_scope::ReadView;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// At most this many commits are applied by one rewind.
pub const MAX_REWIND_COMMITS: usize = 1000;
/// At most this much before-image text is read by one rewind.
pub const MAX_REWIND_BYTES: u64 = 64 << 20;
/// A commit whose before-images are larger stores none, which ends the window there.
pub const MAX_COMMIT_IMAGE_BYTES: usize = 16 << 20;

/// A revision rebuilt for a read or render, or the range that can be rebuilt.
#[derive(Debug, Clone, PartialEq)]
// One value per call, moved once to the caller: boxing it would only add an allocation.
#[allow(clippy::large_enum_variant)]
pub enum RevisionSnapshot {
    Ready(Snapshot),
    /// `oldest..=current` can be read; the requested revision is outside it.
    Unavailable {
        current: u64,
        oldest: u64,
    },
}

impl SharedSnapshot {
    /// A revision rebuilt by [`StorageBackend::revision_snapshot`], with its own read
    /// indexes. It is untrusted (no write validated it as a whole), so scoped reads
    /// validate it once; it is never cached.
    pub fn past(snapshot: Snapshot) -> Self {
        let indexes = Arc::new(RevisionIndexes::new(&snapshot.nodes));
        Self::untrusted(Arc::new(snapshot), indexes)
    }
}

type Images<T> = Vec<(String, Option<T>)>;

/// The previous stored rows of one commit, by entity kind.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeforeImages {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nodes: Images<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Images<Note>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tokens: Images<Token>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    styles: Images<Style>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    assets: Images<Asset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fonts: Images<Font>,
}

impl BeforeImages {
    /// The base rows of a batch staged in node memory: one lookup per changed row.
    pub(crate) fn from_rows(before: &ReadView, rows: &Rows) -> Self {
        let node = |id: &String| (id.clone(), before.node(id).cloned());
        let note = |id: &String| (id.clone(), before.note(id).cloned());
        let meta = before.metadata();
        Self {
            nodes: rows
                .nodes
                .iter()
                .map(|n| &n.id)
                .chain(&rows.deleted_nodes)
                .map(node)
                .collect(),
            notes: rows
                .notes
                .iter()
                .map(|n| &n.id)
                .chain(&rows.deleted_notes)
                .map(note)
                .collect(),
            tokens: lookup(&meta.tokens, |t| &t.id, rows.tokens.iter().map(|t| &t.id)),
            styles: lookup(&meta.styles, |s| &s.id, rows.styles.iter().map(|s| &s.id)),
            ..Self::default()
        }
    }

    /// The base rows of a candidate write, for the written `(kind, id)` keys; kinds are
    /// `node`, `note`, `token`, `style`, `asset` and `font`.
    pub(crate) fn from_snapshot<'a>(
        before: &Snapshot,
        written: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut ids: HashMap<&str, Vec<&str>> = HashMap::new();
        for (kind, id) in written {
            ids.entry(kind).or_default().push(id);
        }
        let of = |kind: &str| ids.get(kind).into_iter().flatten().copied();
        Self {
            nodes: lookup(&before.nodes, |n| &n.id, of("node")),
            notes: lookup(&before.notes, |n| &n.id, of("note")),
            tokens: lookup(&before.tokens, |t| &t.id, of("token")),
            styles: lookup(&before.styles, |s| &s.id, of("style")),
            assets: lookup(&before.assets, |a| &a.id, of("asset")),
            fonts: lookup(&before.fonts, |f| &f.id, of("font")),
        }
    }

    /// The stored text, or `None` above [`MAX_COMMIT_IMAGE_BYTES`].
    pub(crate) fn encode(&self) -> Result<Option<String>> {
        encode_capped(self, MAX_COMMIT_IMAGE_BYTES)
    }
}

fn encode_capped(images: &BeforeImages, cap: usize) -> Result<Option<String>> {
    let text = serde_json::to_string(images)?;
    Ok((text.len() <= cap).then_some(text))
}

/// `(id, previous row)` for each id; a map is built only when some id is wanted.
fn lookup<'a, T: Clone, I: AsRef<str> + ?Sized + 'a>(
    rows: &[T],
    id_of: impl Fn(&T) -> &String,
    ids: impl IntoIterator<Item = &'a I>,
) -> Images<T> {
    let mut ids = ids.into_iter().peekable();
    if ids.peek().is_none() {
        return vec![];
    }
    let index: HashMap<&str, &T> = rows.iter().map(|r| (id_of(r).as_str(), r)).collect();
    ids.map(|id| {
        let id = id.as_ref();
        (id.to_owned(), index.get(id).map(|row| (*row).clone()))
    })
    .collect()
}

/// The oldest revision reachable from `current`, walking down through commits that
/// stored before-images, within both rewind bounds. `sizes` holds `(revision, bytes)`
/// newest first; `None` bytes is a commit without before-images.
pub(crate) fn oldest_usable(current: u64, sizes: &[(u64, Option<u64>)]) -> u64 {
    oldest_within(current, sizes, MAX_REWIND_COMMITS, MAX_REWIND_BYTES)
}

fn oldest_within(current: u64, sizes: &[(u64, Option<u64>)], commits: usize, bytes: u64) -> u64 {
    let (mut oldest, mut total) = (current, 0u64);
    for &(revision, size) in sizes.iter().take(commits) {
        let Some(size) = size.filter(|_| revision == oldest && revision > 0) else {
            break;
        };
        total = total.saturating_add(size);
        if total > bytes {
            break;
        }
        oldest = revision - 1;
    }
    oldest
}

/// What one engine read of the history yields.
pub(crate) enum Window {
    /// `(commit revision, before-images)` of commits `revision+1..=current`, newest first.
    Images(Vec<(u64, String)>),
    Unavailable {
        oldest: u64,
    },
}

/// Decides the window from `sizes` (as [`oldest_usable`]) and, when `revision` is in it,
/// fetches the before-images of `revision+1..=current` as `(revision, text)` newest first.
pub(crate) fn window(
    current: u64,
    revision: u64,
    sizes: &[(u64, Option<u64>)],
    fetch: impl FnOnce() -> Result<Vec<(u64, Option<String>)>>,
) -> Result<Window> {
    let oldest = oldest_usable(current, sizes);
    if revision < oldest || revision > current {
        return Ok(Window::Unavailable { oldest });
    }
    let rows = fetch()?;
    let expected = (revision + 1..=current).rev();
    let complete = rows.len() as u64 == current - revision
        && rows
            .iter()
            .zip(expected)
            .all(|((r, text), e)| *r == e && text.is_some());
    if !complete {
        return Ok(Window::Unavailable { oldest: current });
    }
    Ok(Window::Images(
        rows.into_iter()
            .filter_map(|(r, text)| Some((r, text?)))
            .collect(),
    ))
}

/// Revision `revision` of the project whose latest snapshot is `current`; `read` gets
/// `(revision, current revision)` and reads the engine's history in one transaction.
pub(crate) fn rebuild(
    current: Arc<Snapshot>,
    revision: u64,
    read: impl FnOnce(u64, u64) -> Result<Window>,
) -> Result<RevisionSnapshot> {
    let latest = current.revision;
    if revision == latest {
        return Ok(RevisionSnapshot::Ready(Arc::unwrap_or_clone(current)));
    }
    match read(revision, latest)? {
        Window::Unavailable { oldest } => Ok(RevisionSnapshot::Unavailable {
            current: latest,
            oldest,
        }),
        Window::Images(texts) => match decode(texts) {
            Ok(images) => {
                let current = Arc::unwrap_or_clone(current);
                Ok(RevisionSnapshot::Ready(rewind(current, revision, images)))
            }
            // A commit whose before-images do not decode ends the window there: the
            // revisions it produced and later ones stay readable.
            Err(oldest) => Ok(RevisionSnapshot::Unavailable {
                current: latest,
                oldest,
            }),
        },
    }
}

/// Decodes `(revision, text)` newest first, or the revision of the newest commit whose
/// before-images do not decode.
fn decode(texts: Vec<(u64, String)>) -> std::result::Result<Vec<BeforeImages>, u64> {
    texts
        .into_iter()
        .map(|(revision, text)| serde_json::from_str(&text).map_err(|_| revision))
        .collect()
}

/// `current` with `images` (newest first) applied: the oldest image of each id wins.
fn rewind(mut s: Snapshot, revision: u64, images: Vec<BeforeImages>) -> Snapshot {
    let mut wanted = BeforeImages::default();
    for image in images {
        wanted.nodes.extend(image.nodes);
        wanted.notes.extend(image.notes);
        wanted.tokens.extend(image.tokens);
        wanted.styles.extend(image.styles);
        wanted.assets.extend(image.assets);
        wanted.fonts.extend(image.fonts);
    }
    apply(&mut s.nodes, wanted.nodes, |n| &n.id);
    apply(&mut s.notes, wanted.notes, |n| &n.id);
    apply(&mut s.tokens, wanted.tokens, |t| &t.id);
    apply(&mut s.styles, wanted.styles, |t| &t.id);
    apply(&mut s.fonts, wanted.fonts, |f| &f.id);
    // Asset rows are never rewritten: an asset imported after `revision` is dropped and
    // every other asset keeps its current row and readiness.
    let assets = oldest_images(wanted.assets);
    s.assets
        .retain(|a| !matches!(assets.get(&a.id), Some(None)));
    for (id, row) in assets {
        if let Some(row) = row.filter(|_| !s.assets.iter().any(|a| a.id == id)) {
            s.assets.push(row);
        }
    }
    sort(&mut s);
    crate::project::font_status_from_assets(&mut s);
    s.revision = revision;
    s
}

/// Replaces rows by their oldest image (the last one in newest-first order).
fn apply<T>(rows: &mut Vec<T>, images: Images<T>, id_of: impl Fn(&T) -> &String) {
    if images.is_empty() {
        return;
    }
    let oldest = oldest_images(images);
    rows.retain(|row| !oldest.contains_key(id_of(row)));
    rows.extend(oldest.into_values().flatten());
}

/// The image of each id that comes last in newest-first order: its row at the target.
fn oldest_images<T>(images: Images<T>) -> HashMap<String, Option<T>> {
    let mut oldest = HashMap::with_capacity(images.len());
    for (id, row) in images {
        oldest.insert(id, row);
    }
    oldest
}

/// The public entity order of a full snapshot, independent of input order: nodes by
/// (parent, sort key, id) with roots first, every other kind by id. SQLite reads in this
/// order; PostgreSQL reads and every rewind sort with it.
pub(crate) fn sort(s: &mut Snapshot) {
    s.nodes
        .sort_by(|a, b| (&a.parent_id, a.sort_key, &a.id).cmp(&(&b.parent_id, b.sort_key, &b.id)));
    // SQL text ordering follows the database locale; public arrays use Rust's
    // bytewise order regardless of how PostgreSQL was initialized.
    s.tokens.sort_by(|a, b| a.id.cmp(&b.id));
    s.styles.sort_by(|a, b| a.id.cmp(&b.id));
    s.assets.sort_by(|a, b| a.id.cmp(&b.id));
    s.fonts.sort_by(|a, b| a.id.cmp(&b.id));
    s.notes.sort_by(|a, b| a.id.cmp(&b.id));
}

#[cfg(test)]
#[path = "past_tests.rs"]
mod tests;
