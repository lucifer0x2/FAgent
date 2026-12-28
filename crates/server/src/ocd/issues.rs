//! The errors of one source. The compiler goes on after an error so that a caller learns of
//! several mistakes at once, but only of mistakes: what an earlier error may have caused is
//! left out ([`Class`]).
//!
//! Phases run whole (all lines are split, then parsed, then expanded), so the first error is
//! the one a compiler that stops at once reports. A line's further errors count while each
//! earlier one is plain on its own (`colr=1`, `fillx44`); after a word that fits nowhere
//! (`gap = 8`, an unquoted text) the rest of the line is unread. Lines after a string or JSON
//! value that has no end are read again from the first that begins like a statement.
use super::error::{Class, OcdError};
use fagent_storage::MAX_FAILURES;
use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub struct Issues {
    /// In the order they were met; the first is the primary one.
    pub errors: Vec<OcdError>,
    /// More errors were met than `errors` holds: the compiler stops.
    pub more: bool,
    /// An indentation or nesting error was met: the depth of any line means little.
    pub nesting: bool,
    /// Lines with an error, whether it was added or left out.
    pub lines: BTreeSet<usize>,
    /// Those of them that could not be read as a statement, or whose ID could not: where their
    /// words end is a guess.
    pub unread: BTreeSet<usize>,
}

impl Issues {
    /// Adds an error unless an earlier one may have caused it. `cut`: its line already lost
    /// a part to an error.
    pub fn add(&mut self, error: OcdError, cut: bool) {
        self.lines.insert(error.line);
        let caused = match error.class {
            Class::Plain => false,
            Class::Lacking => cut,
            Class::Placed => self.nesting,
            Class::Nesting => std::mem::replace(&mut self.nesting, true),
        };
        if caused {
            return;
        }
        match self.errors.len() < MAX_FAILURES {
            true => self.errors.push(error),
            false => self.more = true,
        }
    }

    pub fn none(&self) -> bool {
        self.errors.is_empty()
    }
}
