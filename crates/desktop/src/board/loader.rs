//! Fills the engine model with a page's frames on the UI thread, a slice at a time, so the
//! window keeps drawing while a large board loads. Each frame is reused when its content
//! digest is unchanged, else computed once its fonts are there and shown once its images are.
//! New frames are shown together, because the whole board is drawn anew for them; until then the
//! model stays what the board shows, so a pan can draw more of it (`render::board`).
//! What it needs is asked for through [`Loader::take_requests`] and answered by the host.
use super::FrameSpec;
use fagent_engine_wasm::{AssetRef, Model};
use fagent_paint_vello::Image;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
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
    pub id: String,
    pub hash: String,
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
    /// Images the model gets with the frames that wait for them.
    images: Vec<(String, Image)>,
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

#[derive(Deserialize)]
struct Key {
    digest: Option<String>,
}

impl Loader {
    /// Starts over with `frames` at the revision the model has loaded. Frames the model
    /// already shows stay on screen until their replacement is ready.
    pub fn begin(&mut self, model: &mut Model, frames: &[FrameSpec]) {
        for (step, _) in self.waiting.drain(..) {
            if let Step::Staged(frame) = step {
                model.discard(&frame.id);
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
        model.paint.clear_images();
        let gone = |resource: &Resource, state: &State| {
            resource.kind == ResourceKind::Image && *state == State::Ready
        };
        self.resources
            .retain(|resource, state| !gone(resource, state));
    }

    /// Work that `run` can do now or soon (not only waiting for resources).
    pub fn has_work(&self) -> bool {
        !self.queue.is_empty() || !self.ready.is_empty()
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
    pub fn font(&mut self, model: &mut Model, font: Resource, bytes: Option<&[u8]>) {
        let loaded = bytes.is_some_and(|bytes| {
            model
                .load_font(&font.id, &font.hash, bytes)
                .inspect_err(|error| eprintln!("font {}: {}", font.id, error.message))
                .is_ok()
        });
        self.arrived(font, loaded);
    }

    /// A decoded and uploaded image, or `None` when it is unavailable: the frame is then shown
    /// without it.
    pub fn image(&mut self, image: Resource, source: Option<Image>) {
        let loaded = source.is_some();
        if let Some(source) = source {
            self.images.push((image.id.clone(), source));
        }
        self.arrived(image, loaded);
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
                self.errors.insert(id, error);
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
        let digest = digest(model, revision, &frame);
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
            .collect();
        let needs = self.need(fonts);
        if !needs.is_empty() {
            self.waiting.push((Step::Frame(frame), needs));
            return Ok(());
        }
        pass.computed += 1;
        let summary = model
            .compute(revision, &frame.id, frame.width, frame.height, &digest)
            .map_err(message)?;
        let needs = self.need(manifests(&summary.assets));
        if needs.is_empty() {
            self.ready.push(frame);
        } else {
            self.waiting.push((Step::Staged(frame), needs));
        }
        Ok(())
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
        if self.ready.is_empty() {
            return;
        }
        self.shown_at = Some(Instant::now());
        for (id, image) in self.images.drain(..) {
            model.add_image(&id, image);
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
    }
}

fn manifests(images: &[AssetRef]) -> Vec<(ResourceKind, String, String)> {
    let manifest = |image: &AssetRef| (ResourceKind::Image, image.id.clone(), image.hash.clone());
    images.iter().map(manifest).collect()
}

/// The frame's content digest, or an empty one (never reused) when it has none.
fn digest(model: &Model, revision: u64, frame: &FrameSpec) -> String {
    let request = json!([{"frameId":frame.id,"width":frame.width,"height":frame.height}]);
    model
        .frame_keys(revision, &request.to_string())
        .ok()
        .and_then(|keys| serde_json::from_str::<Vec<Key>>(&keys).ok())
        .and_then(|keys| keys.into_iter().next()?.digest)
        .unwrap_or_default()
}
