//! The outlines of vectors and of dashes as the lines that Vello draws. How fine they are follows the size
//! on screen in steps of 19 %, so a zoom makes new ones at a step only, and a painter that draws later,
//! or on another thread, can keep them instead of copying them.
use fagent_vector::{flatten, Outline};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use vello_common::kurbo::{BezPath, PathEl};

/// Device px between a curve and its lines, about, at the large end of a step: the coarsest that
/// keeps every test icon within 3 % of its pixels of exact coverage, with some room.
/// `spikes/vector-parity` measures it. Exports use the same.
const TOLERANCE: f64 = 0.08;

/// Device px of the longest side of a view box below which its lines do not get coarser: what is
/// thinner than the tolerance would be lost.
const SMALLEST: f64 = 16.0;

/// Steps for each doubling of the size. With two, icons have 3 % more lines than they need.
const PER_DOUBLING: f64 = 4.0;

/// Steps that an outline keeps for each size of its nodes: a board and its covers or a window on
/// another screen.
const STEPS: usize = 2;

/// Elements that the outlines of a scene keep in all, 56 MiB. Beyond that lines are made for each
/// draw: only paths made for it get there.
const MOST_KEPT: usize = 1 << 20;

/// A path without curves.
#[derive(Debug)]
pub struct Lines {
    path: BezPath,
    #[cfg(feature = "gpu")]
    size: vello_gpu::PathSize,
}

impl Lines {
    fn new(path: BezPath) -> Self {
        Self {
            #[cfg(feature = "gpu")]
            size: vello_gpu::PathSize::of(&path),
            path,
        }
    }

    pub fn path(&self) -> &BezPath {
        &self.path
    }

    fn len(&self) -> usize {
        self.path.elements().len()
    }
}

#[cfg(feature = "gpu")]
impl vello_gpu::PathRun for Lines {
    fn count(&self) -> usize {
        1
    }

    fn size(&self) -> vello_gpu::PathSize {
        self.size
    }

    fn path(&self, _index: usize) -> (&BezPath, vello_common::kurbo::Vec2) {
        (&self.path, vello_common::kurbo::Vec2::ZERO)
    }
}

/// How many elements the lines of a scene have that are kept.
pub(crate) type Kept = Arc<AtomicUsize>;

/// An outline with its lines for the sizes it was drawn at last.
#[derive(Debug)]
pub(crate) struct Drawn {
    pub outline: Outline,
    lines: BySize,
}

/// The lines of one thing for the sizes it was drawn at last.
#[derive(Debug)]
pub(crate) struct BySize {
    /// The step below which they do not get coarser.
    least: i32,
    steps: Mutex<Steps>,
    kept: Kept,
}

#[derive(Debug, Default)]
struct Steps {
    /// Those that its nodes are at when nothing is scaled. The same icon at 16, 20 and 24 px is
    /// drawn at three steps in every picture.
    sizes: Vec<i32>,
    /// The last used one is the last.
    lines: VecDeque<(i32, Arc<Lines>)>,
}

impl Drawn {
    /// `longest` is the longest side of its view box.
    pub fn new(outline: Outline, longest: f64, kept: Kept) -> Self {
        Self {
            outline,
            lines: BySize::new(SMALLEST / longest, kept),
        }
    }

    /// One more node has this outline, with `scale` scene px per view box unit.
    pub fn add_size(&self, scale: f64) {
        self.lines.add_size(scale);
    }

    /// The outline for `scale` device px per view box unit.
    pub fn lines(&self, scale: f64) -> Arc<Lines> {
        let make = |size: Size| flatten(&self.outline.path, size.tolerance);
        self.lines.get(scale, make)
    }

    pub fn heap_bytes(&self) -> usize {
        size_of_val(self.outline.path.elements()) + self.lines.heap_bytes()
    }
}

/// What lines are made for: a step of the scale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Size {
    /// The largest scale of the step.
    pub scale: f64,
    /// How far the lines may be from what they are of, before they are scaled.
    pub tolerance: f64,
}

impl BySize {
    /// They do not get coarser below the scale `least`.
    pub fn new(least: f64, kept: Kept) -> Self {
        Self {
            least: step(least),
            steps: Mutex::default(),
            kept,
        }
    }

    fn add_size(&self, scale: f64) {
        let size = step(scale);
        let mut steps = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
        if !steps.sizes.contains(&size) {
            steps.sizes.push(size);
        }
    }

    /// Those for `scale`, which `make` makes when there are none for its step.
    pub fn get(&self, scale: f64, make: impl FnOnce(Size) -> BezPath) -> Arc<Lines> {
        let step = step(scale).max(self.least);
        let mut steps = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
        let most = STEPS * steps.sizes.len().max(1);
        let steps = &mut steps.lines;
        if let Some(at) = steps.iter().position(|(known, _)| *known == step) {
            // Often the last one, which stays where it is.
            if at + 1 < steps.len() {
                let used = steps.remove(at);
                steps.extend(used);
            }
            return steps[steps.len() - 1].1.clone();
        }
        let scale = 2.0_f64.powf(f64::from(step) / PER_DOUBLING);
        let size = Size {
            scale,
            tolerance: TOLERANCE / scale,
        };
        let lines = Arc::new(Lines::new(make(size)));
        let fits = || self.kept.load(Ordering::Relaxed) + lines.len() <= MOST_KEPT;
        while steps.len() >= most || !fits() {
            let Some((_, old)) = steps.pop_front() else {
                break;
            };
            self.kept.fetch_sub(old.len(), Ordering::Relaxed);
        }
        if fits() {
            self.kept.fetch_add(lines.len(), Ordering::Relaxed);
            steps.push_back((step, lines.clone()));
        }
        lines
    }

    pub fn heap_bytes(&self) -> usize {
        let steps = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
        let lines: usize = steps.lines.iter().map(|(_, lines)| lines.len()).sum();
        lines * size_of::<PathEl>()
            + steps.sizes.capacity() * size_of::<i32>()
            + steps.lines.capacity() * size_of::<(i32, Arc<Lines>)>()
            + steps.lines.len() * size_of::<Lines>()
    }
}

/// The number of the step that `scale` is in, whose large end is 2 to the power of this many
/// [`PER_DOUBLING`]ths.
fn step(scale: f64) -> i32 {
    // 1 and 2 are ends, whatever the logarithm makes of them.
    let step = (PER_DOUBLING * scale.log2() - 1e-9).ceil();
    // Far beyond what is drawn, and a number for one that is none.
    step.clamp(-256.0, 256.0) as i32
}

#[cfg(all(test, feature = "cpu"))]
#[path = "lines_tests.rs"]
mod tests;
