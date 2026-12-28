//! Generates the strips of a scene on several threads.
//!
//! This module is not part of `vello_gpu`, see `vendor/README.md`.
//!
//! The recording thread resolves paints and transforms as it does without threads, but keeps each
//! command in a [`Batch`] instead of generating its strips at once. Threads take the batches and
//! generate their strips on their own, and those of the clips they need. [`Recording::finish`] then goes through the
//! batches in the order they were recorded in, appends their strips and alphas to the scene's and
//! runs their commands through the scene's recorder. So the scene ends up exactly as if one thread
//! had recorded it. As long as batches are missing, the recording thread generates strips as well.
//!
//! Threads are only woken for a scene that is worth it ([`WORTH_THREADS`]).

mod batch;
mod clip;
mod pool;
#[cfg(test)]
mod tests;

use crate::path_run::{PathRun, PathSize};
use crate::scene::RecordedDraw;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
pub(crate) use batch::PathRunPlace;
use batch::{Batch, Command, Job, Layer, PlacedRun, Shape};
pub(crate) use clip::ClipSource;
use clip::Clips;
use pool::{Next, Pool};
use vello_common::clip::ClipShape;
use vello_common::fearless_simd::Level;
use vello_common::filter::FilterData;
use vello_common::kurbo::{Affine, BezPath, Rect, Stroke};
use vello_common::paint::Paint;
use vello_common::peniko::{BlendMode, Fill};
use vello_common::record::{CommandRecorder, PoppedLayer};
use vello_common::strip_generator::{StripGenerator, StripStorage};
use vello_common::viewport::ViewportState;

/// Cost at which a batch is closed: about 50 µs on a fast core, and three times that on the slow
/// ones the recording thread may have to wait for in the end.
const BATCH: usize = 4096;
/// Cost from which on a scene is given to the threads.
const WORTH_THREADS: usize = 10 * BATCH;

/// Cost of the batches that are given to them at once from then on, as they may have to be woken.
const SENT: usize = 4 * BATCH;

/// How much work it is to turn a path into strips, in units of 10 to 15 ns.
///
/// Every element has to be flattened, and every pixel of the outline passes through tiles. Glyphs
/// of 2 to 80 px were measured for this.
#[expect(clippy::cast_possible_truncation, reason = "it is an estimate")]
fn cost(size: PathSize, transform: Affine, viewport: &ViewportState) -> usize {
    // What is beyond the viewport is soon left out.
    let visible = 2.0 * (f64::from(viewport.width()) + f64::from(viewport.height()));
    let length = (size.length * transform.determinant().abs().sqrt()).min(visible);
    size.elements + (0.5 * length) as usize
}

/// The commands of a scene that are not in its recorder yet.
#[derive(Debug)]
pub(crate) struct Recording {
    pool: Pool,
    /// The recording thread's.
    generator: StripGenerator,
    /// What is being recorded.
    batch: Batch,
    /// Closed batches the threads were not told of.
    held: Vec<Batch>,
    held_cost: usize,
    /// How many batches were closed since the recording was finished the last time.
    closed: usize,
    /// The threads are at work on this recording.
    sent: bool,
    /// [`Self::finish`] began and did not end: it panicked, and part of the recording is lost.
    broken: bool,
    /// Lets this thread panic as well.
    #[cfg(test)]
    panic: bool,
    clips: Clips,
    /// Finished batches: those that threads generated, and all.
    done: (usize, usize),
    /// Kinds of the layers that are open.
    layers: Vec<PoppedLayer>,
    free: Vec<Batch>,
}

impl Recording {
    /// `None` when there would be no threads.
    pub(crate) fn new(
        threads: usize,
        level: Level,
        started: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let pool = Pool::new(threads, level, started);
        (pool.threads() > 0).then(|| Self {
            pool,
            generator: StripGenerator::new(1, 1, level),
            batch: Batch::default(),
            held: Vec::new(),
            held_cost: 0,
            closed: 0,
            sent: false,
            broken: false,
            #[cfg(test)]
            panic: false,
            clips: Clips::default(),
            done: (0, 0),
            layers: Vec::new(),
            free: Vec::new(),
        })
    }

    pub(crate) fn threads(&self) -> usize {
        self.pool.threads()
    }

    pub(crate) fn batches_done(&self) -> (usize, usize) {
        self.done
    }

    #[cfg(test)]
    fn panic_on_threads(&self) {
        self.pool.panic_on_threads();
    }

    /// Whether every command is in the scene's recorder.
    pub(crate) fn is_finished(&self) -> bool {
        self.closed == 0 && self.batch.commands.is_empty() && !self.broken
    }

    pub(crate) fn fill_path(
        &mut self,
        path: &BezPath,
        fill_rule: Fill,
        transform: Affine,
        aliasing_threshold: Option<u8>,
        paint: Paint,
        viewport: &ViewportState,
    ) {
        self.batch.cost += cost(PathSize::of(path), transform, viewport);
        let shape = Shape::Fill(self.copy(path), fill_rule);
        let job = self.job(shape, transform, aliasing_threshold, viewport);
        self.push(Command::Path(job, paint));
    }

    /// Refers to `run` until the scene is finished. Takes [`Scene::fill_path_run`]'s arguments.
    ///
    /// [`Scene::fill_path_run`]: crate::Scene::fill_path_run
    pub(crate) fn fill_path_run(
        &mut self,
        run: &Arc<dyn PathRun>,
        place: PathRunPlace,
        fill_rule: Fill,
        aliasing_threshold: Option<u8>,
        paint: Paint,
        viewport: &ViewportState,
    ) {
        let count = run.count();
        let of_one = Affine::scale_non_uniform(place.scale.x, place.scale.y);
        let of_each = PathSize {
            elements: run.size().elements.div_ceil(count.max(1)),
            length: run.size().length / count.max(1) as f64,
        };
        let cost = cost(of_each, place.transform * of_one, viewport) + 1;
        let mut start = 0;
        while start < count {
            // A clip may have filled the batch before.
            let room = BATCH.saturating_sub(self.batch.cost).div_ceil(cost).max(1);
            let end = count.min(start + room);
            self.batch.cost += (end - start) * cost;
            self.batch.runs.push(PlacedRun {
                run: run.clone(),
                paths: start..end,
                place,
                fill_rule,
                aliasing_threshold,
                viewport: size(viewport),
                clip: self.clips.active().cloned(),
            });
            self.push(Command::PathRun(paint.clone()));
            start = end;
        }
    }

    pub(crate) fn stroke_path(
        &mut self,
        path: &BezPath,
        stroke: Stroke,
        transform: Affine,
        aliasing_threshold: Option<u8>,
        paint: Paint,
        viewport: &ViewportState,
    ) {
        // It has two sides.
        self.batch.cost += 2 * cost(PathSize::of(path), transform, viewport);
        let shape = Shape::Stroke(self.copy(path), Box::new(stroke));
        let job = self.job(shape, transform, aliasing_threshold, viewport);
        self.push(Command::Path(job, paint));
    }

    /// A rectangle that needs strips.
    pub(crate) fn fill_rect(&mut self, rect: Rect, paint: Paint, viewport: &ViewportState) {
        let job = self.job(Shape::Rect(rect), Affine::IDENTITY, None, viewport);
        self.push(Command::Path(job, paint));
    }

    /// A rectangle that needs none.
    pub(crate) fn draw_rect(&mut self, rect: Rect, paint: Paint) {
        self.push(Command::Rect(rect, paint));
    }

    /// `clip_path` with its transform and fill rule; `viewport` is that of the layer's contents.
    pub(crate) fn push_layer(
        &mut self,
        clip_path: Option<(&BezPath, Affine, Fill)>,
        aliasing_threshold: Option<u8>,
        blend_mode: BlendMode,
        opacity: f32,
        filter_data: Option<FilterData>,
        viewport: &ViewportState,
    ) {
        self.layers.push(if filter_data.is_some() {
            PoppedLayer::Filter
        } else {
            PoppedLayer::Regular
        });
        let clip_path = clip_path.map(|(path, transform, fill_rule)| {
            self.batch.cost += cost(PathSize::of(path), transform, viewport);
            let shape = Shape::Fill(self.copy(path), fill_rule);
            self.job(shape, transform, aliasing_threshold, viewport)
        });
        self.push(Command::PushLayer(Box::new(Layer {
            clip_path,
            blend_mode,
            opacity,
            filter_data,
        })));
    }

    pub(crate) fn pop_layer(&mut self) -> PoppedLayer {
        self.push(Command::PopLayer);
        self.layers.pop().expect("a layer is open")
    }

    /// The known shape of the active clip.
    pub(crate) fn clip_shape(&self) -> Option<ClipShape> {
        self.clips.shape()
    }

    pub(crate) fn push_clip(&mut self, clip: ClipSource, viewport: &ViewportState) {
        let cost = match &clip {
            ClipSource::Path {
                path, transform, ..
            } => cost(PathSize::of(path), *transform, viewport),
            ClipSource::Rect(_) => 0,
        };
        if !self.clips.push(clip, size(viewport)) {
            self.batch.cost += cost;
        }
    }

    pub(crate) fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// `viewport` is that of a filter layer that begins, which shifts what is in it.
    pub(crate) fn push_root_viewport(&mut self, shift: (u16, u16), viewport: &ViewportState) {
        self.clips.push_viewport(shift, size(viewport));
    }

    /// `viewport` is the one around the filter layer that ended.
    pub(crate) fn pop_root_viewport(&mut self, viewport: &ViewportState) {
        self.clips.pop_viewport(size(viewport));
    }

    /// Puts what was recorded into the scene.
    pub(crate) fn finish(
        &mut self,
        storage: &mut StripStorage,
        recorder: &mut CommandRecorder<RecordedDraw>,
    ) {
        assert!(
            !self.broken,
            "a scene whose strips could not be generated has to be reset"
        );
        self.close();
        self.broken = true;
        if !self.sent {
            for mut batch in core::mem::take(&mut self.held) {
                self.generate(&mut batch);
                self.join(batch, storage, recorder);
            }
        } else {
            self.send();
            let mut index = 0;
            while index < self.closed {
                match self.pool.next(index) {
                    Next::Join(mut batch) => {
                        if batch.failed {
                            batch.by_thread = false;
                            self.generate(&mut batch);
                        }
                        self.join(batch, storage, recorder);
                        index += 1;
                    }
                    Next::Generate(mut batch) => {
                        self.generate(&mut batch);
                        self.pool.put(batch);
                    }
                }
            }
        }
        self.start_over();
    }

    /// Forgets what was recorded since the last [`Self::finish`].
    pub(crate) fn reset(&mut self) {
        self.batch.clear();
        let mut batches = core::mem::take(&mut self.held);
        if self.sent {
            batches.append(&mut self.pool.recall());
        }
        for mut batch in batches {
            batch.clear();
            self.free.push(batch);
        }
        self.layers.clear();
        self.done = (0, 0);
        self.clips.clear();
        self.start_over();
    }

    /// Frees the memory that earlier scenes needed.
    pub(crate) fn shrink(&mut self) {
        self.reset();
        self.batch = Batch::default();
        self.free = Vec::new();
    }

    fn start_over(&mut self) {
        self.held_cost = 0;
        self.closed = 0;
        self.sent = false;
        self.broken = false;
    }

    fn generate(&mut self, batch: &mut Batch) {
        #[cfg(test)]
        assert!(!self.panic, "as the test asked for");
        batch.generate(&mut self.generator);
    }

    fn join(
        &mut self,
        mut batch: Batch,
        storage: &mut StripStorage,
        recorder: &mut CommandRecorder<RecordedDraw>,
    ) {
        self.done.0 += usize::from(batch.by_thread);
        self.done.1 += 1;
        batch.join(storage, recorder);
        batch.clear();
        self.free.push(batch);
    }

    fn copy(&mut self, path: &BezPath) -> core::ops::Range<usize> {
        let elements = &mut self.batch.elements;
        let start = elements.len();
        elements.extend_from_slice(path.elements());
        start..elements.len()
    }

    fn push(&mut self, command: Command) {
        self.batch.commands.push(command);
        // What a command costs besides its elements.
        self.batch.cost += 1;
        if self.batch.cost >= BATCH {
            self.close();
        }
    }

    fn job(
        &self,
        shape: Shape,
        transform: Affine,
        aliasing_threshold: Option<u8>,
        viewport: &ViewportState,
    ) -> Job {
        Job {
            shape,
            transform,
            aliasing_threshold,
            viewport: size(viewport),
            clip: self.clips.active().cloned(),
        }
    }

    fn send(&mut self) {
        self.sent = true;
        self.held_cost = 0;
        self.pool.send(self.held.drain(..));
    }

    fn close(&mut self) {
        if self.batch.commands.is_empty() {
            return;
        }
        let next = self.free.pop().unwrap_or_default();
        let mut batch = core::mem::replace(&mut self.batch, next);
        batch.index = self.closed;
        self.closed += 1;
        self.held_cost += batch.cost;
        self.held.push(batch);
        if self.held_cost >= if self.sent { SENT } else { WORTH_THREADS } {
            self.send();
        }
    }
}

/// Width and height.
fn size(viewport: &ViewportState) -> (u16, u16) {
    (viewport.width(), viewport.height())
}
