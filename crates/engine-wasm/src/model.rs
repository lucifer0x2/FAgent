//! Engine state that does not depend on a GPU: the accepted project revision (parsed once,
//! or a view shared with a native host), verified font bytes, computed frame scenes (never
//! serialized back to the page) and their board placement. Hit testing and bounds read the
//! same scenes.
//!
//! A committed frame can be written as a persistent record (`export_record`) for the
//! Worker's own store, and a record staged again on a later load (`import_record`) exactly
//! as `compute` would stage it; records go to that store, never to the page.
use crate::frame::{Frame, NodeBounds, Placement, Summary};
use crate::record::{self, Expected};
use accepted::Accepted;
use fagent_paint_vello::{asset_of, Image, Resources, Room};
use fagent_scene_wasm::{check_viewport, SceneEngine, SceneOptions, Snapshot, StorageError};
use std::collections::{BTreeSet, HashMap};

mod accepted;

pub type Result<T> = std::result::Result<T, StorageError>;

const THEME: &str = "default";

#[derive(Default)]
pub struct Model {
    for_board: bool,
    scenes: SceneEngine,
    accepted: Option<Accepted>,
    /// Verified bytes by font id, bound to a paint face once a scene names its manifest.
    font_bytes: HashMap<String, (String, Vec<u8>)>,
    /// Manifest id → content hash currently bound in `paint`.
    painted_fonts: HashMap<String, String>,
    /// Fonts and images the encoder draws with; image sources belong to the live backend.
    pub paint: Resources,
    /// Computed but not yet shown: resources (images) may still be loading.
    staged: HashMap<String, Frame>,
    frames: HashMap<String, Frame>,
    layout: Vec<Placement>,
    /// For the pictures of all frames in view ([`crate::make_pictures`]).
    pub(crate) room: Room,
    /// How often they were taken ([`crate::take_pictures`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) turn: u64,
    /// For copies of images ([`Model::longest_side`]).
    copies: Room,
    /// Width and height of images, and the longest side that they were given.
    sides: HashMap<String, ((u32, u32), u32)>,
}

/// The images that `frames` draw, by asset.
fn ways<'a>(frames: impl Iterator<Item = &'a Frame>) -> HashMap<&'a str, BTreeSet<&'a str>> {
    let mut ways = HashMap::<_, BTreeSet<_>>::new();
    for image in frames.flat_map(|frame| &frame.summary.assets) {
        let of = ways.entry(asset_of(&image.id)).or_default();
        of.insert(&*image.id);
    }
    ways
}

/// Whether `id` is not the first of the `ways` that its asset is shown in.
fn is_copy(ways: &HashMap<&str, BTreeSet<&str>>, id: &str) -> bool {
    let ways = ways.get(asset_of(id));
    ways.is_some_and(|ways| ways.contains(id) && ways.first() != Some(&id))
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    /// One whose frames are only drawn on a board ([`fagent_paint_vello::Prepared::for_board`]).
    pub fn for_board() -> Self {
        Self {
            for_board: true,
            ..Self::default()
        }
    }

    /// Parses `json` unless this project revision is already loaded. Another project
    /// drops every frame and staged scene of the previous one (frame ids, digests and
    /// revision numbers mean nothing across projects).
    ///
    /// The board layout is kept: it is the page's, sent before this sync (the page places
    /// the new project's skeletons before it asks for their scenes) and never resent while
    /// unchanged. Clearing it here left every frame of the new project computed but
    /// unplaced, so nothing was drawn once the skeletons were gone.
    pub fn load_snapshot(&mut self, json: &str) -> Result<()> {
        let snapshot: Snapshot = serde_json::from_str(json)?;
        self.accept(Accepted::new(snapshot));
        Ok(())
    }

    fn accept(&mut self, accepted: Accepted) {
        let project = &accepted.project_id;
        if (self.accepted.as_ref()).is_some_and(|a| a.project_id != *project) {
            self.frames.clear();
            self.staged.clear();
        }
        self.accepted = Some(accepted);
    }

    pub fn snapshot_revision(&self) -> Option<u64> {
        self.accepted.as_ref().map(|a| a.revision)
    }

    fn accepted(&self, revision: u64) -> Result<&Accepted> {
        self.accepted
            .as_ref()
            .filter(|a| a.revision == revision)
            .ok_or_else(|| {
                StorageError::new(
                    "SNAPSHOT_MISSING",
                    "The engine has no accepted snapshot for this revision",
                )
            })
    }

    fn options(frame_id: &str, width: f64, height: f64) -> SceneOptions {
        SceneOptions {
            frame_id: frame_id.into(),
            width,
            height,
            theme: THEME.into(),
            state: "default".into(),
        }
    }

    /// `[{frameId, digest} | {frameId, error}]` for `[{frameId, width, height}]`.
    pub fn frame_keys(&self, revision: u64, frames_json: &str) -> Result<String> {
        let accepted = self.accepted(revision)?;
        let frames: Vec<fagent_scene_wasm::FrameKeyRequest> = serde_json::from_str(frames_json)?;
        let keys = fagent_scene_wasm::frame_keys_with(accepted.header(), &frames, THEME, |id| {
            accepted.resolved(id)
        })?;
        Ok(serde_json::to_string(&keys)?)
    }

    /// Font manifests a frame needs before it can be measured (JSON array).
    pub fn required_fonts(
        &self,
        revision: u64,
        frame_id: &str,
        width: f64,
        height: f64,
    ) -> Result<String> {
        let accepted = self.accepted(revision)?;
        let options = Self::options(frame_id, width, height);
        check_viewport(width, height, 1.0)?;
        let resolved = accepted.resolved(frame_id)?;
        (self.scenes).required_fonts_resolved(accepted.header(), &resolved, &options)
    }

    /// Hash-checked by the scene engine before anything is replaced.
    pub fn load_font(&mut self, id: &str, hash: &str, bytes: &[u8]) -> Result<()> {
        if self.font_bytes.get(id).is_some_and(|(h, _)| h == hash) {
            return Ok(());
        }
        self.scenes.load_font(id, hash, bytes)?;
        self.font_bytes
            .insert(id.to_owned(), (hash.to_owned(), bytes.to_vec()));
        Ok(())
    }

    pub fn has_font(&self, id: &str, hash: &str) -> bool {
        self.font_bytes.get(id).is_some_and(|(h, _)| h == hash)
    }

    /// Computes a frame at `revision` into the staging area and returns its summary.
    pub fn compute(
        &mut self,
        revision: u64,
        frame_id: &str,
        width: f64,
        height: f64,
        digest: &str,
    ) -> Result<Summary> {
        let accepted = self.accepted(revision)?;
        check_viewport(width, height, 1.0)?;
        let resolved = accepted.resolved(frame_id)?;
        let (scene, diagnostics) = self.scenes.compute_with_diagnostics_resolved(
            accepted.header(),
            &resolved,
            &Self::options(frame_id, width, height),
        )?;
        let p = &scene.provenance;
        if p.project_id != accepted.project_id || p.revision != revision || p.frame_id != frame_id {
            return Err(StorageError::new(
                "SCENE_IDENTITY",
                "Computed scene does not answer this request",
            ));
        }
        for manifest in &scene.fonts {
            self.bind_paint_font(manifest)?;
        }
        let request = [width, height];
        let digest = digest.to_owned();
        let frame = Frame::new(self.for_board, scene, diagnostics, digest, request);
        let summary = frame.summary.clone();
        self.staged.insert(frame_id.to_owned(), frame);
        Ok(summary)
    }

    /// Whether the shown frame `frame_id` has content `digest` (`reuse` would succeed).
    pub fn shows(&self, frame_id: &str, digest: &str) -> bool {
        self.frames
            .get(frame_id)
            .is_some_and(|f| !digest.is_empty() && f.digest == digest)
    }

    /// The persistent record of the shown frame `frame_id`, when it still has `digest`.
    pub fn export_record(&self, frame_id: &str, digest: &str) -> Result<Vec<u8>> {
        match self.frames.get(frame_id) {
            Some(frame) if frame.digest == digest => record::encode(frame),
            _ => Err(StorageError::new(
                "RECORD_UNAVAILABLE",
                "The engine no longer shows this frame content",
            )),
        }
    }

    /// `[{id, hash}]` of the fonts the shown frame draws with (stored beside its record, so
    /// a later load fetches them before `import_record`).
    pub fn record_fonts(&self, frame_id: &str) -> Vec<(String, String)> {
        self.frames.get(frame_id).map_or_else(Vec::new, |f| {
            f.scene
                .fonts
                .iter()
                .map(|font| (font.id.clone(), font.hash.clone()))
                .collect()
        })
    }

    /// Stages a record exactly as `compute` would stage the frame at `revision`, and
    /// returns its summary. The record must answer this project, frame, viewport and digest;
    /// every font it draws with must be loaded (a missing one is an error, never a frame
    /// drawn without its text). Like `reuse`, the frame keeps its computing provenance
    /// (`sourceSceneKey`) and answers `revision`.
    pub fn import_record(
        &mut self,
        bytes: &[u8],
        revision: u64,
        frame_id: &str,
        width: f64,
        height: f64,
        digest: &str,
    ) -> Result<Summary> {
        let accepted = self.accepted(revision)?;
        let expected = Expected {
            project_id: &accepted.project_id,
            frame_id,
            width,
            height,
            digest,
        };
        let record = record::decode(bytes, &expected)?;
        if let Some(font) = record
            .scene
            .fonts
            .iter()
            .find(|font| !self.has_font(&font.id, &font.hash))
        {
            return Err(StorageError::new(
                "FONT_MISSING",
                &format!("Font {} is not loaded for this frame record", font.id),
            ));
        }
        for manifest in &record.scene.fonts {
            self.bind_paint_font(manifest)?;
        }
        let mut frame = Frame::new(
            self.for_board,
            record.scene,
            record.diagnostics,
            record.digest,
            [width, height],
        );
        frame.revision = revision;
        frame.summary.revision = revision;
        let summary = frame.summary.clone();
        self.staged.insert(frame_id.to_owned(), frame);
        Ok(summary)
    }

    /// Stages an already computed scene-3 document (parity and benchmark harnesses that
    /// compare painters on fixed scenes); fonts must be loaded first.
    pub fn insert_scene(&mut self, scene_json: &str) -> Result<Summary> {
        let scene: fagent_layout::Scene = serde_json::from_str(scene_json)?;
        for manifest in &scene.fonts {
            self.bind_paint_font(manifest)?;
        }
        let diagnostics = scene
            .diagnostics
            .iter()
            .map(|d| serde_json::Value::String(d.clone()))
            .collect();
        let request = [
            scene.provenance.viewport.width,
            scene.provenance.viewport.height,
        ];
        let frame = Frame::new(self.for_board, scene, diagnostics, String::new(), request);
        let summary = frame.summary.clone();
        self.staged.insert(summary.frame_id.clone(), frame);
        Ok(summary)
    }

    fn bind_paint_font(&mut self, manifest: &fagent_layout::Font) -> Result<()> {
        if self.painted_fonts.get(&manifest.id) == Some(&manifest.hash) {
            return Ok(());
        }
        let Some((hash, bytes)) = self.font_bytes.get(&manifest.id) else {
            return Ok(());
        };
        if *hash != manifest.hash {
            return Ok(());
        }
        self.paint
            .add_font(manifest, bytes)
            .map_err(|message| StorageError::new("FONT_INVALID", &message))?;
        self.painted_fonts
            .insert(manifest.id.clone(), manifest.hash.clone());
        Ok(())
    }

    /// The images the staged frame `frame_id` draws ([`crate::AssetRef::id`]), with their content hashes.
    pub fn staged_assets(&self, frame_id: &str) -> Vec<(String, String)> {
        self.staged.get(frame_id).map_or_else(Vec::new, |f| {
            f.summary
                .assets
                .iter()
                .map(|a| (a.id.clone(), a.hash.clone()))
                .collect()
        })
    }

    /// Shows a staged frame in place of the frame's previous scene.
    pub fn commit(&mut self, frame_id: &str) -> bool {
        let Some(mut frame) = self.staged.remove(frame_id) else {
            return false;
        };
        if let Some(p) = self.layout.iter().find(|p| p.id == frame_id) {
            frame.placement = p.clone();
        }
        if let Some(last) = self.frames.get(frame_id) {
            let (new, old) = (&frame.scene.nodes, &last.scene.nodes);
            frame.prepared.follow(new, &last.prepared, old);
        }
        self.frames.insert(frame_id.to_owned(), frame);
        true
    }

    pub fn discard(&mut self, frame_id: &str) {
        self.staged.remove(frame_id);
    }

    /// A frame whose render input is unchanged answers `revision` without recomputing.
    pub fn reuse(&mut self, frame_id: &str, digest: &str, revision: u64) -> bool {
        match self.frames.get_mut(frame_id) {
            Some(f) if !digest.is_empty() && f.digest == digest => {
                f.revision = revision;
                f.summary.revision = revision;
                true
            }
            _ => false,
        }
    }

    /// Board order and placement; frames that are not placed are released.
    pub fn set_layout(&mut self, layout: Vec<Placement>) {
        self.frames
            .retain(|id, _| layout.iter().any(|p| &p.id == id));
        self.staged
            .retain(|id, _| layout.iter().any(|p| &p.id == id));
        for p in &layout {
            if let Some(f) = self.frames.get_mut(&p.id) {
                f.placement = p.clone();
            }
        }
        self.layout = layout;
    }

    /// Frames in board order with their placement (drawing order).
    pub fn placed(&self) -> impl Iterator<Item = &Frame> {
        self.layout.iter().filter_map(|p| self.frames.get(&p.id))
    }

    /// Placed frames in drawing order, with the paint resources the encoder mutates.
    pub(crate) fn frames_and_paint(&mut self) -> (Vec<&Frame>, &mut Resources) {
        let frames = self
            .layout
            .iter()
            .filter_map(|p| self.frames.get(&p.id))
            .collect();
        (frames, &mut self.paint)
    }

    /// Bounds of `ids` in `frame_id` (every placed frame when empty); with `revision`,
    /// only from frames current at it (Inspector), otherwise from whatever is shown.
    pub fn bounds(&self, frame_id: &str, revision: Option<u64>, ids: &[String]) -> Vec<NodeBounds> {
        self.placed()
            .filter(|f| frame_id.is_empty() || f.id() == frame_id)
            .filter(|f| revision.is_none_or(|r| f.revision == r))
            .flat_map(|f| f.bounds(ids))
            .collect()
    }

    pub fn frame(&self, frame_id: &str) -> Option<&Frame> {
        self.frames.get(frame_id)
    }

    /// Topmost node under board point (`x`, `y`), searching only frames current at
    /// `revision` (later frames first), as the Canvas2D board hit test does.
    pub fn hit_test(&self, x: f64, y: f64, revision: u64) -> Option<NodeBounds> {
        self.layout.iter().rev().find_map(|p| {
            let f = self.frames.get(&p.id).filter(|f| f.revision == revision)?;
            let node = f.hit_test(x - f.placement.x, y - f.placement.y)?;
            f.bounds(&[node.to_owned()]).pop()
        })
    }

    /// Whether the effects of a frame, shown or not yet, need the pixels of image `id` on the CPU.
    pub fn copies_image(&self, id: &str) -> bool {
        let mut frames = self.staged.values().chain(self.frames.values());
        frames.any(|frame| frame.copied_images().iter().any(|image| image == id))
    }

    /// The images whose pixels the effects of a frame, shown or not yet, need on the CPU
    /// ([`Resources::add_copy`]) and do not have.
    pub fn copies_wanted(&self) -> impl Iterator<Item = &str> {
        let frames = self.staged.values().chain(self.frames.values());
        let images = frames.flat_map(Frame::copied_images).map(String::as_str);
        images.filter(|id| !self.paint.has_copy(id))
    }

    /// The longest side that image `id` of `width` × `height` px may have on this board. All ways but one that an
    /// asset is shown in are copies, which share what there is for them.
    pub fn longest_side(&mut self, id: &str, width: u32, height: u32) -> u32 {
        let ways = ways(self.staged.values().chain(self.frames.values()));
        let own = asset_of(id);
        let assets = ways.iter().filter_map(|(asset, ways)| {
            // One that is still loading counts when it is there.
            let mut there = ways.iter().filter_map(|id| self.paint.image_size(id));
            let size = (*asset == own).then_some((width, height));
            Some((size.or_else(|| there.next())?, ways.len()))
        });
        self.copies.fit_copies(assets);
        let side = match is_copy(&ways, id) {
            true => self.copies.side((width, height)),
            false => width.max(height),
        };
        self.sides
            .retain(|id, _| ways.get(asset_of(id)).is_some_and(|w| w.contains(&**id)));
        self.sides.insert(id.to_owned(), ((width, height), side));
        side
    }

    /// The images that have more pixels than there is room for since others came. They are to be brought again,
    /// as large as [`Model::longest_side`] then says, and are shown as they are until then.
    pub fn crowded(&self) -> Vec<String> {
        let ways = ways(self.staged.values().chain(self.frames.values()));
        let sides = self.sides.iter();
        let large = sides.filter(|(_, (size, side))| self.copies.side(*size) < *side);
        let large = large.filter(|(id, _)| is_copy(&ways, id));
        large.map(|(id, _)| id.clone()).collect()
    }

    /// Whether a frame, shown or not yet, draws image `id`.
    pub fn draws_image(&self, id: &str) -> bool {
        let mut frames = self.staged.values().chain(self.frames.values());
        frames.any(|frame| frame.summary.assets.iter().any(|image| image.id == id))
    }

    /// Records the decoded image (premultiplied RGBA8) the painter reads by [`crate::AssetRef::id`].
    pub fn add_image(&mut self, id: &str, image: Image) {
        self.paint.add_image(id, image);
    }

    pub fn has_image(&self, id: &str) -> bool {
        self.paint.has_image(id)
    }
}

#[cfg(test)]
mod tests;
