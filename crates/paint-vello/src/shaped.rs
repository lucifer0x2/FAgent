//! Shaped lines and glyph outlines of a font. Labels change and boards are left, so what is not
//! drawn any more has to go; what is on screen has to stay, because shaping is the costly part of
//! text.
use crate::outlines::{Outline, Outlines};
use crate::painter::Glyph;
use crate::text_path::Bent;
use crate::typeface::{Setting, Shape};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use vello_common::kurbo::{BezPath, PathEl, Rect};

/// One shaped line.
#[derive(Debug)]
pub(crate) struct Run {
    pub(crate) glyphs: Box<[Glyph]>,
    /// See `Font::outlines`.
    pub(crate) outlines: OnceLock<Arc<Outlines>>,
    /// See `Font::ink`.
    pub(crate) ink: OnceLock<Option<Rect>>,
    /// See `Font::stroked`, by the bits of the width.
    stroked: Mutex<Vec<(u32, Arc<Outlines>)>>,
}

impl Run {
    pub(crate) fn new(glyphs: Box<[Glyph]>) -> Self {
        Self {
            glyphs,
            outlines: OnceLock::new(),
            ink: OnceLock::new(),
            stroked: Mutex::default(),
        }
    }

    /// With the outlines' places, which come later.
    fn bytes(&self) -> usize {
        let runs = 1 + self.lines().len();
        size_of::<Self>() + self.glyphs.len() * (size_of::<Glyph>() + runs * size_of::<Outline>())
    }

    fn lines(&self) -> std::sync::MutexGuard<'_, Vec<(u32, Arc<Outlines>)>> {
        self.stroked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The outlines of a line as wide as the bits `width` say, which `draw` makes if they are not
    /// known.
    pub(crate) fn stroked(&self, width: u32, draw: impl FnOnce() -> Outlines) -> Arc<Outlines> {
        let mut lines = self.lines();
        if let Some((_, known)) = lines.iter().find(|(of, _)| *of == width) {
            return known.clone();
        }
        // Texts that differ in this alone are few; an animation of it would not be.
        if lines.len() == 4 {
            lines.remove(0);
        }
        let new = Arc::new(draw());
        lines.push((width, new.clone()));
        new
    }
}

/// Glyph ID, how it is drawn, and the bits of the width of the line along the outline, which is 0
/// for the outline itself.
pub(crate) type GlyphKey = (u32, Shape, u32);

/// How a line along a path is set, and the hash of what else decides about it
/// ([`crate::text_path`]).
pub(crate) type BentKey = (Setting, u64);

/// `None` is a glyph without ink.
type Path = Option<Arc<BezPath>>;

/// What was used in some time.
#[derive(Debug, Default)]
struct Age {
    runs: HashMap<Setting, HashMap<String, Arc<Run>>>,
    paths: HashMap<GlyphKey, Path>,
    bent: HashMap<BentKey, Bent>,
    bytes: usize,
}

/// What was used lately, and what was not used since then but some time before.
#[derive(Debug, Default)]
pub(crate) struct Shaped {
    recent: Age,
    before: Age,
}

impl Shaped {
    /// The line, which `shape` makes if it is not known (any more).
    pub fn run(
        &mut self,
        text: &str,
        set: Setting,
        shape: impl FnOnce() -> Option<Run>,
    ) -> Option<Arc<Run>> {
        let runs = self.recent.runs.entry(set).or_default();
        if let Some(run) = runs.get(text) {
            return Some(run.clone());
        }
        let before = self.before.runs.get_mut(&set);
        let (text, run) = match before.and_then(|runs| runs.remove_entry(text)) {
            Some(known) => known,
            None => (text.to_owned(), Arc::new(shape()?)),
        };
        self.recent.bytes += run.bytes() + size_of::<String>() + text.len();
        runs.insert(text, run.clone());
        Some(run)
    }

    /// The outline, which `draw` makes if it is not known (any more).
    pub fn path(&mut self, glyph: GlyphKey, draw: impl FnOnce() -> Path) -> Path {
        if let Some(path) = self.recent.paths.get(&glyph) {
            return path.clone();
        }
        let path = self.before.paths.remove(&glyph).unwrap_or_else(draw);
        let elements = path.as_ref().map_or(0, |path| path.elements().len());
        self.recent.bytes += size_of::<(GlyphKey, Path)>() + elements * size_of::<PathEl>();
        self.recent.paths.insert(glyph, path.clone());
        path
    }

    /// The line along its path, if it is known (still).
    pub fn bent(&mut self, key: &BentKey) -> Option<Bent> {
        if let Some(bent) = self.recent.bent.get(key) {
            return Some(bent.clone());
        }
        let known = self.before.bent.remove(key)?;
        self.keep_bent(*key, known.clone());
        Some(known)
    }

    /// Each of its glyphs has an outline of its own.
    pub fn keep_bent(&mut self, key: BentKey, bent: Bent) {
        let elements = bent.outlines.iter().map(|o| o.path.elements().len());
        self.recent.bytes += size_of::<(BentKey, Bent)>()
            + bent.outlines.len() * size_of::<Outline>()
            + elements.sum::<usize>() * size_of::<PathEl>();
        self.recent.bent.insert(key, bent);
    }

    /// Bytes of what was used since [`Shaped::age`].
    pub fn recent_bytes(&self) -> usize {
        self.recent.bytes
    }

    /// Forgets what was not used since the last time, and lets the rest be the next to go.
    pub fn age(&mut self) {
        self.before = std::mem::take(&mut self.recent);
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.recent.bytes + self.before.bytes
    }
}
