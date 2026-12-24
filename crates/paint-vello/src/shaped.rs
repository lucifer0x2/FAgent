//! Shaped lines and glyph outlines of a font. Labels change and boards are left, so what is not
//! drawn any more has to go; what is on screen has to stay, because shaping is the costly part of
//! text.
use crate::outlines::{Outline, Outlines};
use crate::painter::Glyph;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use vello_common::kurbo::{BezPath, PathEl, Rect};

/// One shaped line.
#[derive(Debug)]
pub(crate) struct Run {
    pub(crate) glyphs: Box<[Glyph]>,
    /// See `Font::outlines`.
    pub(crate) outlines: OnceLock<Arc<Outlines>>,
    /// See `Font::ink`.
    pub(crate) ink: OnceLock<Option<Rect>>,
}

impl Run {
    pub(crate) fn new(glyphs: Box<[Glyph]>) -> Self {
        Self {
            glyphs,
            outlines: OnceLock::new(),
            ink: OnceLock::new(),
        }
    }

    /// With the outlines' places, which come later.
    fn bytes(&self) -> usize {
        size_of::<Self>() + self.glyphs.len() * (size_of::<Glyph>() + size_of::<Outline>())
    }
}

/// Bits of the font size and the letter spacing.
pub(crate) type Style = (u32, u32);
/// Glyph ID and bits of the font size: optical size varies outlines.
pub(crate) type GlyphKey = (u32, u32);

/// `None` is a glyph without ink.
type Path = Option<Arc<BezPath>>;

/// What was used in some time.
#[derive(Debug, Default)]
struct Age {
    runs: HashMap<Style, HashMap<String, Arc<Run>>>,
    paths: HashMap<GlyphKey, Path>,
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
        style: Style,
        shape: impl FnOnce() -> Option<Run>,
    ) -> Option<Arc<Run>> {
        let runs = self.recent.runs.entry(style).or_default();
        if let Some(run) = runs.get(text) {
            return Some(run.clone());
        }
        let before = self.before.runs.get_mut(&style);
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
