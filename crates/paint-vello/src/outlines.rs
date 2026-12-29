//! The outlines of one shaped line. They stay the same while the line moves and zooms, so a
//! painter that draws them later, or on another thread, can keep them instead of copying them.
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath};

/// A glyph with ink.
#[derive(Clone, Debug)]
pub struct Outline {
    /// Font units, y up.
    pub path: Arc<BezPath>,
    /// CSS px from the line origin, y down.
    pub x: f32,
    pub y: f32,
}

#[derive(Debug)]
pub struct Outlines {
    all: Vec<Outline>,
    /// Of `all`.
    #[cfg(feature = "gpu")]
    size: vello_gpu::PathSize,
}

impl Outlines {
    pub fn new(all: Vec<Outline>) -> Self {
        Self {
            #[cfg(feature = "gpu")]
            size: all.iter().map(|o| vello_gpu::PathSize::of(&o.path)).sum(),
            all,
        }
    }

    /// All of them as one path in CSS px, the line origin at `(x, y)`, with `scale` CSS px per font
    /// unit.
    pub(crate) fn joined(&self, (x, y): (f64, f64), scale: f64) -> BezPath {
        let mut path = BezPath::new();
        for outline in &self.all {
            let at = (x + f64::from(outline.x), y + f64::from(outline.y));
            // Font units are y-up.
            let place = Affine::translate(at) * Affine::scale_non_uniform(scale, -scale);
            path.extend(outline.path.iter().map(|el| place * el));
        }
        path
    }
}

impl std::ops::Deref for Outlines {
    type Target = [Outline];

    fn deref(&self) -> &[Outline] {
        &self.all
    }
}

#[cfg(feature = "gpu")]
impl vello_gpu::PathRun for Outlines {
    fn count(&self) -> usize {
        self.all.len()
    }

    fn size(&self) -> vello_gpu::PathSize {
        self.size
    }

    fn path(&self, index: usize) -> (&BezPath, vello_common::kurbo::Vec2) {
        let outline = &self.all[index];
        (
            &outline.path,
            (f64::from(outline.x), f64::from(outline.y)).into(),
        )
    }
}
