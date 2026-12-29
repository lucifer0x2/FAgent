//! Asset imports, batch files and the `svg` of a vector may name a file in the project's inbox
//! instead of carrying their bytes. The inbox is a local directory for every engine: SQLite uses
//! its data root, and any other backend uses the root given to `with_inbox_root`. Only
//! `create_inbox` creates a path; reads never do.
use super::{ProjectHandle, Storage};
use crate::{
    batch_file,
    inbox::{self, Purpose},
    validate::validate_slug,
    BatchFile, BatchFileRequest, Result, StorageError,
};
use std::{path::PathBuf, sync::Arc};

impl Storage {
    /// Selects the local directory whose `<slug>/inbox` holds files for path imports and
    /// batch files. It is resolved on each read, so it may appear after startup.
    pub fn with_inbox_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.inbox_root = Some(Arc::new(root.into()));
        self
    }

    /// The configured inbox root as an absolute path, or `None` without one. It is canonical
    /// when it exists, so `<root>/<slug>/inbox/<file>` is accepted as an absolute `path`;
    /// nothing is created.
    pub fn inbox_root(&self) -> Option<PathBuf> {
        let root = self.inbox_root.as_deref()?;
        std::fs::canonicalize(root)
            .or_else(|_| std::path::absolute(root))
            .ok()
    }

    /// The absolute path of a project's inbox, whether or not it exists: nothing is created.
    /// `None` without an inbox root, and when [`Self::create_inbox`] would refuse the path. A
    /// root that is absent may still appear.
    pub fn inbox_dir(&self, slug: &str) -> Option<PathBuf> {
        let root = self.inbox_root()?;
        validate_slug(slug).ok()?;
        let root_is_absent = std::fs::symlink_metadata(&root)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
        let available = root_is_absent || inbox::available(&root, slug);
        available.then(|| root.join(slug).join("inbox"))
    }

    /// Creates a project's inbox, `<inbox root>/<slug>/inbox`, and returns its absolute path.
    /// `None` without an inbox root, or when it cannot be created: file inputs are optional, so
    /// a caller keeps the project it just made. Symlinks below the root are not followed.
    pub fn create_inbox(&self, slug: &str) -> Option<PathBuf> {
        let root = self.inbox_root.as_deref()?;
        validate_slug(slug).ok()?;
        std::fs::create_dir_all(root).ok()?;
        let root = std::fs::canonicalize(root).ok()?;
        inbox::create(&root, slug).ok()?;
        Some(root.join(slug).join("inbox"))
    }
}

impl ProjectHandle {
    /// Bytes of one asset file in this project's inbox, at most `MAX_ASSET_BYTES`, under
    /// the same containment rules as staged batches: no traversal, symlinks or special files.
    pub fn read_inbox_asset(&self, path: &str) -> Result<Vec<u8>> {
        let (root, project) = self.configured_inbox(Purpose::Asset, "send base64")?;
        inbox::read(&root, &project, path, Purpose::Asset)
    }

    /// A reader of SVG files in this project's inbox, each UTF-8 text of at most
    /// [`crate::MAX_SVG_BYTES`], under the containment rules of batch files. The project is
    /// looked up once, for any number of files.
    pub fn svg_files(&self) -> Result<impl Fn(&str) -> Result<String>> {
        let (root, project) = self.configured_inbox(Purpose::Svg, "send the markup itself")?;
        Ok(move |path: &str| {
            let bytes = inbox::read(&root, &project, path, Purpose::Svg)?;
            let text = String::from_utf8(bytes)
                .map_err(|_| StorageError::validation("path", "SVG file must be UTF-8 text"))?;
            Ok(match text.strip_prefix('\u{feff}') {
                Some(rest) => rest.to_owned(),
                None => text,
            })
        })
    }

    /// [`Self::inbox`], or the error of a server without one: `instead` is what a caller can do
    /// without an inbox.
    fn configured_inbox(&self, purpose: Purpose, instead: &str) -> Result<(PathBuf, PathBuf)> {
        self.inbox(purpose)?.ok_or_else(|| {
            StorageError::new(
                "STAGING_UNSUPPORTED",
                &format!(
                    "This server has no filesystem inbox; {instead}, or {}",
                    inbox::NEEDS_DATA_ROOT
                ),
            )
        })
    }

    /// A batch file from the configured inbox root, read exactly as SQLite reads its own
    /// inbox (`batch_file::read_staged`); `None` when no inbox root is configured.
    pub(super) fn read_inbox_batch(&self, request: &BatchFileRequest) -> Result<Option<BatchFile>> {
        if self.storage.inbox_root.is_none() {
            return Ok(None);
        }
        // Request checks precede any metadata or filesystem access, as in SQLite.
        crate::project::request_ids(self.id(), &request.project_id, &request.idempotency_key)?;
        let Some((root, project)) = self.inbox(Purpose::Batch)? else {
            return Ok(None);
        };
        batch_file::read_staged(&root, &project, self.id(), request).map(Some)
    }

    /// The canonical inbox root and this project's directory below it, or `None` without a
    /// configured root. An absent root reads as an absent file.
    fn inbox(&self, purpose: Purpose) -> Result<Option<(PathBuf, PathBuf)>> {
        let meta = self.storage.backend.project_meta(self.id())?;
        validate_slug(&meta.slug)?;
        let Some(root) = self.storage.inbox_root.as_deref() else {
            return Ok(None);
        };
        // The descriptor walk opens the canonical root; an absent root is an absent file.
        let root = std::fs::canonicalize(root).map_err(|_| purpose.missing())?;
        let project = root.join(&meta.slug);
        Ok(Some((root, project)))
    }
}
