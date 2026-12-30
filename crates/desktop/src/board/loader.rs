//! Fills the engine model with a page's frames on the UI thread, a slice at a time, so the
//! window keeps drawing while a large board loads. Each frame is reused when its content
//! digest is unchanged, else computed once its fonts are there and shown once its images are.
//! New frames are shown together, because the whole board is drawn anew for them; until then the
//! model stays what the board shows, so a pan can draw more of it (`render::board`).
//! What it needs is asked for through [`Loader::take_requests`] and answered by the host.
use super::FrameSpec;
use fagent_engine_wasm::{AssetRef, Model};
use fagent_paint_vello::{
    asset_of,
    vello_common::{paint::ImageSource, TextureId},
    Image,
};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

/// New frames are shown at most this often while more of them are on their way.
const SHOW_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Font,
    Image,
}

/// Immutable bytes, by manifest ID and content hash.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Resource {
    pub kind: ResourceKind,
    /// Of an image that of its [`AssetRef`]: one that is adjusted is an image of its own.
    pub id: String,
    pub hash: String,
}

impl Resource {
    /// What to ask the server for.
    pub fn source(&self) -> &str {
        match self.kind {
            ResourceKind::Font => &self.id,
            ResourceKind::Image => asset_of(&self.id),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Requested,
    Ready,
    /// Not asked for again until the next explicit reload.
    Failed,
}

enum Step {
    Frame(FrameSpec),
    /// In the model, staged or shown already; its images are still loading.
    Staged(FrameSpec),
}

/// What one [`Loader::run`] changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pass {
    /// Frames now shown with new content.
    pub shown: usize,
    /// `compute` calls made.
    pub computed: usize,
    /// Images the model got that frames were shown without.
    pub images: usize,
    /// A hug frame's height changed: place the board again.
    pub resized: bool,
}

#[derive(Default)]
pub struct Loader {
    revision: u64,
    queue: VecDeque<Step>,
    waiting: Vec<(Step, Vec<Resource>)>,
    /// Computed and staged, with all their images: to be shown.
    ready: Vec<FrameSpec>,
    /// Images the model gets with the frames that wait for them, and the pixels of those that
    /// effects need.
    images: Vec<(String, Image)>,
    /// Images the model has, by asset ID.
    held: HashMap<String, Image>,
    /// Textures that others of the same images took the place of.
    replaced: Vec<TextureId>,
    copies: Vec<(String, Image)>,
    /// Images the model has or is about to get, asked for again because of their pixels alone. One
    /// whose pixels did not come stays here for the next time.
    repeated: HashSet<Resource>,
    shown_at: Option<Instant>,
    resources: HashMap<Resource, State>,
    requests: Vec<Resource>,
    errors: HashMap<String, String>,
    /// Computed heights of hug frames.
    heights: HashMap<String, f64>,
}

#[derive(Deserialize)]
struct Manifest {
    id: String,
    hash: String,
}

impl Loader {
    /// Starts over with `frames` at the revision the model has loaded. Frames the model
    /// already shows stay on screen until their replacement is ready.
    pub fn begin(&mut self, model: &mut Model, frames: &[FrameSpec]) {
        let waiting = self.waiting.drain(..).map(|(step, _)| step);
        // What a step waited for may have come: it is in the queue again.
        for step in self.queue.drain(..).chain(waiting) {
            match step {
                Step::Staged(frame) => model.discard(&frame.id),
                // It kept its nodes for the font it waited for.
                Step::Frame(frame) => model.forget_resolved(&frame.id),
            }
        }
        self.revision = model.snapshot_revision().unwrap_or_default();
        self.queue = frames.iter().cloned().map(Step::Frame).collect();
        self.errors.clear();
    }

    /// Asks for failed resources again at the next [`Loader::begin`]. Returns whether there are
    /// any.
    pub fn retry_failed(&mut self) -> bool {
        let before = self.resources.len();
        self.resources.retain(|_, state| *state != State::Failed);
        self.resources.len() < before
    }

    /// Every image the model has is gone: [`Loader::begin`] asks for them again.
    pub fn forget_images(&mut self, model: &mut Model) {
        self.images.clear();
        self.copies.clear();
        self.repeated.clear();
        self.replaced.clear();
        let held = std::mem::take(&mut self.held);
        model.paint.clear_images();
        let gone = |resource: &Resource, state: &State| match state {
            State::Ready => resource.kind == ResourceKind::Image,
            // It was there, and failed when it was asked for again.
            State::Failed => held.contains_key(&resource.id),
            State::Requested => false,
        };
        self.resources
            .retain(|resource, state| !gone(resource, state));
    }

    /// Takes the images from the model that no frame on the board has and `is_used` denies.
    /// Their textures can be freed, and those of images that were brought again.
    pub fn release(&mut self, model: &mut Model, is_used: impl Fn(&str) -> bool) -> Vec<TextureId> {
        // A frame that cannot be computed shows an older revision.
        let is_drawn = |id: &str| model.placed().any(|frame| names(&frame.summary.assets, id));
        let unused = |id: &&String| !is_used(id) && !is_drawn(id);
        let unused: Vec<String> = self.held.keys().filter(unused).cloned().collect();
        let mut free = std::mem::take(&mut self.replaced);
        if unused.is_empty() {
            return free;
        }
        self.resources.retain(|resource, _| {
            resource.kind != ResourceKind::Image || !unused.contains(&resource.id)
        });
        self.repeated.retain(|image| !unused.contains(&image.id));
        let released = unused.iter().filter_map(|id| self.held.remove(id));
        free.extend(released.filter_map(|image| texture(&image)));
        for id in &unused {
            model.paint.remove_image(id);
        }
        free
    }

    /// The textures of the images it brought, when neither it nor the model is used any more.
    pub fn into_images(self) -> Vec<TextureId> {
        let new = self.images.iter().map(|(_, image)| image);
        let images = new.chain(self.held.values()).filter_map(texture);
        images.chain(self.replaced.iter().copied()).collect()
    }

    /// Work that `run` can do now or soon (not only waiting for resources).
    pub fn has_work(&self) -> bool {
        let arrived = !self.images.is_empty() || !self.copies.is_empty();
        !self.queue.is_empty() || !self.ready.is_empty() || arrived
    }

    /// Frames not shown yet at this revision.
    pub fn remaining(&self) -> usize {
        self.queue.len() + self.waiting.len() + self.ready.len()
    }

    pub fn error(&self, frame: &str) -> Option<&str> {
        self.errors.get(frame).map(String::as_str)
    }

    /// The height a frame is shown at.
    pub fn height(&self, frame: &FrameSpec) -> f64 {
        match self.heights.get(&frame.id) {
            Some(height) if frame.hug => *height,
            _ => frame.height,
        }
    }

    /// Resources to fetch; each is named once.
    pub fn take_requests(&mut self) -> Vec<Resource> {
        std::mem::take(&mut self.requests)
    }

    /// Verified font bytes for the model (it checks the hash), or `None` when the fetch failed.
    /// Returns whether frames failed for want of it before: [`Loader::begin`] computes them.
    pub fn font(&mut self, model: &mut Model, font: Resource, bytes: Option<&[u8]>) -> bool {
        let loaded = bytes.is_some_and(|bytes| {
            model
                .load_font(&font.id, &font.hash, bytes)
                .inspect_err(|error| eprintln!("font {}: {}", font.id, error.message))
                .is_ok()
        });
        let failed = self.resources.get(&font) == Some(&State::Failed);
        self.arrived(font, loaded);
        failed && loaded
    }

    /// Whether the model has `image` already and only its pixels are missing.
    pub fn has_image(&self, image: &Resource) -> bool {
        self.repeated.contains(image)
    }

    /// The pixels of an image, when effects need them, before [`Loader::image`] of the same one.
    pub fn copy(&mut self, image: &Resource, copy: Image) {
        self.copies.push((image.id.clone(), copy));
    }

    /// A decoded and uploaded image, or `None` when it is unavailable: the frame is then shown
    /// without it. One that the model has needs no `source` again, and no pixels when no effect
    /// needs them any more.
    pub fn image(&mut self, model: &Model, image: Resource, source: Option<Image>) {
        let is_there = self.repeated.contains(&image) && !self.lacks_copy(model, &image.id);
        let loaded = source.is_some() || is_there;
        if loaded {
            self.repeated.remove(&image);
        }
        if let Some(source) = source {
            self.images.push((image.id.clone(), source));
        }
        self.arrived(image, loaded);
    }

    /// Whether effects need the pixels of an image that are neither in the model nor on their way there.
    fn lacks_copy(&self, model: &Model, id: &str) -> bool {
        // An image that the CPU has brings them itself.
        let whole = |(_, image): &&(String, Image)| matches!(image.source, ImageSource::Pixmap(_));
        let mut came = self.copies.iter().chain(self.images.iter().filter(whole));
        !came.any(|(own, _)| own == id) && model.copies_wanted().any(|wanted| wanted == id)
    }

    fn arrived(&mut self, resource: Resource, loaded: bool) {
        // A closed tab of this project may have asked for it.
        if !loaded && self.resources.get(&resource) != Some(&State::Requested) {
            return;
        }
        for (_, needs) in &mut self.waiting {
            needs.retain(|need| *need != resource);
        }
        let state = if loaded { State::Ready } else { State::Failed };
        self.resources.insert(resource, state);
        // Ready frames go first: they are the oldest.
        let (ready, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(_, needs)| needs.is_empty());
        self.waiting = waiting;
        let ready: Vec<(Step, Vec<Resource>)> = ready;
        for (step, _) in ready.into_iter().rev() {
            self.queue.push_front(step);
        }
    }

    /// Works through the queue until it is empty or `deadline` has passed; at least one frame.
    /// Shows what is ready when it is time for it.
    pub fn run(&mut self, model: &mut Model, deadline: Instant) -> Pass {
        let mut pass = Pass::default();
        while let Some(step) = self.queue.pop_front() {
            let (Step::Frame(frame) | Step::Staged(frame)) = &step;
            let id = frame.id.clone();
            if let Err(error) = self.advance(model, step, &mut pass) {
                model.discard(&id);
                self.errors.insert(id.clone(), error);
            }
            // Only a frame that waits for its fonts is computed from them later.
            let waits = |(step, _): &(Step, _)| matches!(step, Step::Frame(f) if f.id == id);
            if !self.waiting.last().is_some_and(waits) {
                model.forget_resolved(&id);
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        let last = self.queue.is_empty() && self.waiting.is_empty();
        let due = |at: Instant| at.elapsed() >= SHOW_EVERY;
        if last || self.shown_at.is_none_or(due) {
            self.show(model, &mut pass);
        }
        pass
    }

    fn advance(&mut self, model: &mut Model, step: Step, pass: &mut Pass) -> Result<(), String> {
        let frame = match step {
            Step::Staged(frame) => {
                self.ready.push(frame);
                return Ok(());
            }
            Step::Frame(frame) => frame,
        };
        let revision = self.revision;
        // An empty digest is never reused.
        let size = [frame.width, frame.height];
        let digest = model.frame_digest(revision, &frame.id, size);
        let digest = digest.unwrap_or_default();
        if model.reuse(&frame.id, &digest, revision) {
            // It may be shown without an image that failed to load.
            let images = model
                .frame(&frame.id)
                .map(|shown| &shown.summary.assets[..]);
            let needs = self.need(manifests(images.unwrap_or_default()));
            if !needs.is_empty() {
                self.waiting.push((Step::Staged(frame), needs));
            }
            return Ok(());
        }
        let message = |error: fagent_storage::StorageError| error.message;
        let fonts = model
            .required_fonts(revision, &frame.id, frame.width, frame.height)
            .map_err(message)?;
        let fonts: Vec<Manifest> =
            serde_json::from_str(&fonts).map_err(|_| "Invalid font manifests")?;
        let fonts = fonts
            .into_iter()
            .filter(|font| !model.has_font(&font.id, &font.hash))
            .map(|font| (ResourceKind::Font, font.id, font.hash))
            .collect::<Vec<_>>();
        for (kind, id, hash) in fonts.iter().cloned() {
            let font = Resource { kind, id, hash };
            // The model has one file for each ID, and another one took the place of this.
            if self.resources.get(&font) == Some(&State::Ready) {
                self.resources.remove(&font);
            }
        }
        let needs = self.need(fonts);
        if !needs.is_empty() {
            self.waiting.push((Step::Frame(frame), needs));
            return Ok(());
        }
        pass.computed += 1;
        let summary = model
            .compute(revision, &frame.id, frame.width, frame.height, &digest)
            .map_err(message)?;
        self.repeat(model, &summary.assets);
        let needs = self.need(manifests(&summary.assets));
        if needs.is_empty() {
            self.ready.push(frame);
        } else {
            self.waiting.push((Step::Staged(frame), needs));
        }
        Ok(())
    }

    /// Forgets that images among `assets` are there when their pixels, which only the GPU has, are
    /// needed after all.
    fn repeat(&mut self, model: &Model, assets: &[AssetRef]) {
        for (kind, id, hash) in manifests(assets) {
            let resource = Resource { kind, id, hash };
            let is_ready = self.resources.get(&resource) == Some(&State::Ready);
            if is_ready && self.lacks_copy(model, &resource.id) {
                self.resources.remove(&resource);
                self.repeated.insert(resource);
            }
        }
    }

    /// Asks again for images that others have come to share their room with: the host makes them smaller. They
    /// are shown as they are until then.
    fn shrink(&mut self, model: &Model) {
        let crowded = model.crowded();
        for (resource, state) in &mut self.resources {
            if *state == State::Ready && crowded.contains(&resource.id) {
                *state = State::Requested;
                self.requests.push(resource.clone());
            }
        }
    }

    /// The resources among `wanted` that are still on their way; new ones are requested.
    fn need(&mut self, wanted: Vec<(ResourceKind, String, String)>) -> Vec<Resource> {
        let mut needs = Vec::new();
        for (kind, id, hash) in wanted {
            let resource = Resource { kind, id, hash };
            match self.resources.get(&resource) {
                Some(State::Ready | State::Failed) => continue,
                Some(State::Requested) => {}
                None => {
                    self.resources.insert(resource.clone(), State::Requested);
                    self.requests.push(resource.clone());
                }
            }
            needs.push(resource);
        }
        needs
    }

    /// Puts what is ready into the model. The board has to be drawn whole after it.
    pub fn show(&mut self, model: &mut Model, pass: &mut Pass) {
        // A frame can be on the board without it and not wait for it: it failed before, or a
        // new revision began since.
        let is_late = |model: &Model, id: &str| {
            let mut placed = model.placed();
            placed.any(|frame| names(&frame.summary.assets, id))
        };
        let came = !self.images.is_empty();
        for (id, image) in self.images.drain(..) {
            pass.images += usize::from(is_late(model, &id));
            model.add_image(&id, same(&image));
            let last = self.held.insert(id, image);
            self.replaced.extend(last.as_ref().and_then(texture));
        }
        if came {
            self.shrink(model);
        }
        for (id, copy) in self.copies.drain(..) {
            pass.images += usize::from(is_late(model, &id));
            model.paint.add_copy(id, copy);
        }
        for frame in self.ready.drain(..) {
            // Without a staged scene the frame is there already and got an image.
            model.commit(&frame.id);
            pass.shown += 1;
            if !frame.hug {
                continue;
            }
            if let Some(shown) = model.frame(&frame.id) {
                let height = shown.summary.height;
                pass.resized |= self.heights.insert(frame.id, height) != Some(height);
            }
        }
        if pass.shown + pass.images > 0 {
            self.shown_at = Some(Instant::now());
        }
    }
}

fn names(images: &[AssetRef], id: &str) -> bool {
    images.iter().any(|image| image.id == id)
}

fn texture(image: &Image) -> Option<TextureId> {
    match image.source {
        ImageSource::ExternalTexture { id, .. } => Some(id),
        _ => None,
    }
}

/// The same picture; its pixels are not copied.
fn same(image: &Image) -> Image {
    Image {
        source: image.source.clone(),
        width: image.width,
        height: image.height,
    }
}

fn manifests(images: &[AssetRef]) -> Vec<(ResourceKind, String, String)> {
    let manifest = |image: &AssetRef| (ResourceKind::Image, image.id.clone(), image.hash.clone());
    images.iter().map(manifest).collect()
}
