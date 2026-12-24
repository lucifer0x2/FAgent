//! Commands of a scene in recording order, with the strips their paths turn into.

use crate::path_run::{PathRun, place_path};
use crate::scene::RecordedDraw;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use vello_common::clip::{ClipRef, ClipShape, PathDataRef};
use vello_common::filter::FilterData;
use vello_common::geometry::RectU16;
use vello_common::kurbo::{Affine, PathEl, Rect, Stroke, Vec2};
use vello_common::paint::Paint;
use vello_common::peniko::{BlendMode, Fill};
use vello_common::record::{CommandRecorder, LayerClip, LayerProps};
use vello_common::strip::Strip;
use vello_common::strip_generator::{GenerationMode, StripGenerator, StripStorage};
use vello_common::util::strip_bbox;

/// What strips are made of.
#[derive(Debug)]
pub(super) enum Shape {
    /// Elements of [`Batch::elements`].
    Fill(Range<usize>, Fill),
    /// Elements of [`Batch::elements`].
    Stroke(Range<usize>, Box<Stroke>),
    /// See [`StripGenerator::generate_filled_rect_fast`].
    Rect(Rect),
}

/// Everything the strips of one path depend on, except for the clip ([`Batch::clip`]).
#[derive(Debug)]
pub(super) struct Job {
    pub(super) shape: Shape,
    pub(super) transform: Affine,
    pub(super) aliasing_threshold: Option<u8>,
    /// Width and height of the viewport the path is drawn into.
    pub(super) viewport: (u16, u16),
}

/// Where the paths of a run are, see [`Scene::fill_path_run`].
///
/// [`Scene::fill_path_run`]: crate::Scene::fill_path_run
#[derive(Clone, Copy, Debug)]
pub(crate) struct PathRunPlace {
    /// Applied after `transform`.
    pub(crate) root: Affine,
    pub(crate) transform: Affine,
    pub(crate) origin: Vec2,
    pub(crate) scale: Vec2,
}

/// Some paths of a run.
#[derive(Debug)]
pub(super) struct PlacedRun {
    pub(super) run: Arc<dyn PathRun>,
    pub(super) paths: Range<usize>,
    pub(super) place: PathRunPlace,
    pub(super) fill_rule: Fill,
    pub(super) aliasing_threshold: Option<u8>,
    pub(super) viewport: (u16, u16),
}

#[derive(Debug)]
pub(super) enum Command {
    Path(Job, Paint),
    /// The next of [`Batch::runs`].
    PathRun(Paint),
    Rect(Rect, Paint),
    PushLayer(Box<Layer>),
    PopLayer,
}

#[derive(Debug)]
pub(super) struct Layer {
    pub(super) clip_path: Option<Job>,
    pub(super) blend_mode: BlendMode,
    pub(super) opacity: f32,
    pub(super) filter_data: Option<FilterData>,
}

impl PlacedRun {
    fn generate(
        &self,
        index: usize,
        generator: &mut StripGenerator,
        storage: &mut StripStorage,
        clip: Option<ClipRef<'_>>,
    ) {
        let (path, offset) = self.run.path(index);
        let PathRunPlace {
            root,
            transform,
            origin,
            scale,
        } = self.place;
        generator.generate_filled_path(
            path,
            self.fill_rule,
            root * place_path(transform, origin + offset, scale),
            self.aliasing_threshold,
            storage,
            clip.map(|clip| clip.path),
        );
    }
}

impl Job {
    fn generate(
        &self,
        elements: &[PathEl],
        generator: &mut StripGenerator,
        storage: &mut StripStorage,
        clip: Option<ClipRef<'_>>,
    ) {
        let clip_path = clip.map(|clip| clip.path);
        match &self.shape {
            Shape::Fill(range, fill_rule) => generator.generate_filled_path(
                elements[range.clone()].iter().copied(),
                *fill_rule,
                self.transform,
                self.aliasing_threshold,
                storage,
                clip_path,
            ),
            Shape::Stroke(range, stroke) => generator.generate_stroked_path(
                elements[range.clone()].iter().copied(),
                stroke,
                self.transform,
                self.aliasing_threshold,
                storage,
                clip_path,
            ),
            Shape::Rect(rect) => {
                generator.generate_filled_rect_fast(rect, storage, clip);
            }
        }
    }
}

/// Makes `generator` one of this width and height.
fn fit(generator: &mut StripGenerator, (width, height): (u16, u16)) {
    if (generator.width(), generator.height()) != (width, height) {
        generator.reset(width, height);
    }
}

/// A copy of the active clip.
#[derive(Debug)]
pub(super) struct Clip {
    strips: Vec<Strip>,
    alphas: Vec<u8>,
    bbox: RectU16,
    shape: ClipShape,
}

impl Clip {
    pub(super) fn new(clip: ClipRef<'_>) -> Self {
        Self {
            strips: clip.path.strips.to_vec(),
            alphas: clip.path.alphas.to_vec(),
            bbox: clip.path.bbox,
            shape: clip.shape,
        }
    }

    fn as_ref(&self) -> ClipRef<'_> {
        ClipRef {
            path: PathDataRef {
                strips: &self.strips,
                alphas: &self.alphas,
                bbox: self.bbox,
            },
            shape: self.shape,
        }
    }
}

/// A run of commands whose strips are generated together, by any thread.
#[derive(Debug)]
pub(super) struct Batch {
    /// Place among the batches of the recording.
    pub(super) index: usize,
    pub(super) commands: Vec<Command>,
    pub(super) runs: Vec<PlacedRun>,
    pub(super) elements: Vec<PathEl>,
    pub(super) clip: Option<Arc<Clip>>,
    /// Estimated work, see [`cost`](super::cost).
    pub(super) cost: usize,
    /// [`Self::generate`] panicked.
    pub(super) failed: bool,
    storage: StripStorage,
    /// What each path turned into.
    made: Vec<Made>,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            index: 0,
            commands: Vec::new(),
            runs: Vec::new(),
            elements: Vec::new(),
            clip: None,
            cost: 0,
            failed: false,
            storage: StripStorage::new(GenerationMode::Append),
            made: Vec::new(),
        }
    }
}

/// The strips of one path.
#[derive(Clone, Copy, Debug)]
struct Made {
    /// Where they end in [`Batch::storage`]. They begin where those of the path before end.
    end: usize,
    bbox: Option<RectU16>,
}

impl Made {
    fn since(start: usize, storage: &StripStorage) -> Self {
        Self {
            end: storage.strips.len(),
            bbox: strip_bbox(&storage.strips[start..]),
        }
    }
}

impl Batch {
    /// Empties the batch, but keeps its memory.
    pub(super) fn clear(&mut self) {
        self.commands.clear();
        self.runs.clear();
        self.elements.clear();
        self.clip = None;
        self.cost = 0;
        self.failed = false;
        self.storage.clear();
        self.made.clear();
    }

    /// Generates the strips of all commands.
    pub(super) fn generate(&mut self, generator: &mut StripGenerator) {
        self.storage.clear();
        self.made.clear();
        // Intersecting a path with a clip outside of it adds a lone sentinel, but only to a
        // storage that has strips already. Whether the scene's has some is known in `join`.
        self.storage.strips.push(Strip::sentinel(0, 0));

        let clip = self.clip.as_deref().map(Clip::as_ref);
        let mut runs = self.runs.iter();
        for command in &self.commands {
            let job = match command {
                Command::Path(job, _) => Some(job),
                Command::PathRun(_) => {
                    let run = runs.next().expect("one run per command");
                    fit(generator, run.viewport);
                    for index in run.paths.clone() {
                        let start = self.storage.strips.len();
                        run.generate(index, generator, &mut self.storage, clip);
                        self.made.push(Made::since(start, &self.storage));
                    }
                    None
                }
                Command::PushLayer(layer) => layer.clip_path.as_ref(),
                Command::Rect(..) | Command::PopLayer => None,
            };
            if let Some(job) = job {
                fit(generator, job.viewport);
                let start = self.storage.strips.len();
                job.generate(&self.elements, generator, &mut self.storage, clip);
                self.made.push(Made::since(start, &self.storage));
            }
        }
    }

    /// Appends the generated strips to the scene's and records the commands, as if both had
    /// happened one after the other on this thread.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "strips index alphas with 31 bits, which `set_alpha_idx` checks"
    )]
    pub(super) fn join(
        &mut self,
        scene: &mut StripStorage,
        recorder: &mut CommandRecorder<RecordedDraw>,
    ) {
        // Without the strip `generate` put in front, and the sentinels that would not be there
        // because nothing was before them.
        let mut skipped = 1;
        if scene.strips.is_empty() {
            for made in &self.made {
                if made.end - skipped > 1 {
                    break;
                }
                skipped = made.end;
            }
        }
        let strip_base = scene.strips.len();
        let alpha_base = scene.alphas.len() as u32;
        scene.alphas.extend_from_slice(&self.storage.alphas);
        scene
            .strips
            .extend(self.storage.strips[skipped..].iter().map(|strip| {
                let mut strip = *strip;
                strip.set_alpha_idx(strip.alpha_idx() + alpha_base);
                strip
            }));

        let mut start = strip_base;
        let mut made = self.made.iter();
        let mut next = || {
            let made = made.next().expect("every path was generated");
            let end = strip_base + made.end.saturating_sub(skipped);
            (core::mem::replace(&mut start, end)..end, made.bbox)
        };
        let mut runs = self.runs.drain(..);
        for command in self.commands.drain(..) {
            match command {
                Command::PathRun(paint) => {
                    for _ in runs.next().expect("one run per command").paths {
                        let (strips, bbox) = next();
                        if !strips.is_empty() {
                            let draw = RecordedDraw::new_path(strips, bbox, paint.clone());
                            recorder.push_draw(draw, &[]);
                        }
                    }
                }
                Command::Path(_, paint) => {
                    let (strips, bbox) = next();
                    if !strips.is_empty() {
                        recorder.push_draw(RecordedDraw::new_path(strips, bbox, paint), &[]);
                    }
                }
                Command::Rect(rect, paint) => {
                    recorder.push_draw(RecordedDraw::new_rect(rect, paint), &[]);
                }
                Command::PushLayer(layer) => {
                    let clip_path = layer.clip_path.is_some().then(|| {
                        let (strip_range, bbox) = next();
                        LayerClip {
                            bbox: bbox.unwrap_or(RectU16::ZERO),
                            strip_range,
                            thread_idx: 0,
                        }
                    });
                    recorder.push_layer(
                        LayerProps {
                            blend_mode: layer.blend_mode,
                            opacity: layer.opacity,
                            mask: None,
                            clip_path,
                        },
                        layer.filter_data,
                    );
                }
                Command::PopLayer => {
                    recorder.pop_layer();
                }
            }
        }
    }
}
