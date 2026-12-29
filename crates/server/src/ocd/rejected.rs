//! A source that was not applied: its errors, and what is needed to find references to nothing
//! in the lines that did compile. Those lines are previewed on their own; what they miss is
//! only told when no wrong line can be what provides it. Where that is in doubt, the answer
//! says that there may be more errors.
use super::apply::Positions;
use super::node::UNKNOWN;
use super::Failed;
use crate::{error::ApiError, failures, schemas};
use fagent_storage::{StorageError, MAX_FAILURES};
use serde_json::Value;
use std::collections::HashSet;

/// Why a source was not applied.
pub struct Rejected {
    first: ApiError,
    others: Vec<ApiError>,
    more: bool,
    /// The lines without an error, when storage can still judge their operations.
    pub partial: Option<Partial>,
}

/// The lines of a rejected source that compiled, and the words of those that did not.
pub struct Partial {
    /// What is previewed: the operations of those lines, then the JSON ones sent with them.
    pub operations: Vec<Value>,
    positions: Positions,
    words: HashSet<String>,
    /// First words of wrong lines that may be a `@dup`, one of which is the prefix of the
    /// copies.
    copies: Vec<String>,
    /// The lines that could not be read as a statement, or whose ID could not.
    unread: Vec<String>,
}

/// What a reference to nothing says about the lines that compiled.
enum Miss {
    /// A mistake of its own: no wrong line can be what provides it.
    Certain,
    /// A wrong line names it.
    Caused,
    /// It may be either.
    Doubtful,
}

impl Partial {
    fn new(source: &str, failed: Failed) -> Self {
        let lines = failed.issues.lines;
        let wrong = source.lines().enumerate();
        let wrong = wrong.filter(|(i, _)| lines.contains(&(i + 1)));
        let (mut words, mut copies, mut unread) = (HashSet::new(), Vec::new(), Vec::new());
        for (i, line) in wrong {
            let directive = line.trim_start().starts_with('@');
            let read = !failed.issues.unread.contains(&(i + 1));
            let found = words_of(line, !directive);
            // `@copy` is no directive, but may be meant as one that copies.
            if directive && (!read || line.trim_start().starts_with("@dup")) {
                copies.extend(found.iter().take(4).cloned());
            }
            words.extend(found);
            unread.extend((!read).then(|| line.to_owned()));
        }
        let (operations, positions) = Positions::of(failed.partial);
        Self {
            operations,
            positions,
            words,
            copies,
            unread,
        }
    }

    /// What `error`, met by the lines that compiled, says when it is a reference to nothing.
    fn miss(&self, error: &ApiError) -> Option<Miss> {
        let missing = error.0.node.as_ref().and_then(|n| n.missing.as_deref());
        let (kind, id) = missing.and_then(|key| key.split_once(':'))?;
        let node = matches!(kind, "node" | "component");
        if !node && !matches!(kind, "token" | "style" | "font" | "asset") {
            return None;
        }
        let generated = || {
            let hash = id.rsplit('-').next().unwrap_or_default();
            hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        };
        // A copy lacks what a wrong line keeps from its original.
        let prefixes = self
            .operations
            .iter()
            .filter_map(|op| op["prefix"].as_str());
        let prefixes = prefixes.chain(self.copies.iter().map(String::as_str));
        let originals = prefixes.filter_map(|prefix| id.strip_prefix(prefix).filter(|_| node));
        let originals: Vec<_> = originals.collect();
        let named = |id: &str| self.words.contains(id);
        let caused = named(id) || originals.iter().any(|id| named(id)) || (node && id == UNKNOWN);
        let doubtful = (node && generated())
            || !originals.is_empty()
            || self.unread.iter().any(|line| line.contains(id));
        Some(match (caused, doubtful) {
            (true, _) => Miss::Caused,
            (false, true) => Miss::Doubtful,
            (false, false) => Miss::Certain,
        })
    }
}

impl Rejected {
    /// The error alone, for a source that cannot be applied whatever its lines say.
    pub fn only(first: impl Into<ApiError>) -> Box<Self> {
        Self::with(first.into(), Vec::new())
    }

    pub fn with(first: ApiError, others: Vec<ApiError>) -> Box<Self> {
        Box::new(Self {
            first,
            more: others.len() >= MAX_FAILURES,
            others,
            partial: None,
        })
    }

    pub fn failed(source: &str, failed: Failed) -> Box<Self> {
        let mut errors = failed.issues.errors.iter().map(ApiError::from);
        let first = errors.next().expect("a failed source has an error");
        let mut rejected = Self::with(first, errors.collect());
        rejected.more |= failed.issues.more;
        let partial = Partial::new(source, failed);
        let errors = schemas::operation_errors(&partial.operations);
        let shaped = errors.is_empty();
        rejected.more |= errors.len() > MAX_FAILURES;
        let errors = errors.into_iter();
        rejected
            .others
            .extend(errors.map(|e| partial.positions.locate(e)));
        rejected.partial = (shaped && !rejected.more).then_some(partial);
        rejected
    }

    /// Adds errors that operations of the lines that compiled have on their own.
    pub fn also(&mut self, errors: Vec<StorageError>) {
        if let Some(partial) = &self.partial {
            self.more |= errors.len() > MAX_FAILURES;
            let errors = errors.into_iter().map(ApiError::from);
            self.others
                .extend(errors.map(|e| partial.positions.locate(e)));
        }
    }

    /// The error to answer with. `found` is the storage error of the partial operations.
    pub fn report(mut self, found: Option<ApiError>) -> ApiError {
        if let (Some(partial), Some(mut found)) = (&self.partial, found) {
            let node = found.0.node.as_mut();
            let others = node.map(|n| std::mem::take(&mut n.others));
            let others = others.unwrap_or_default().into_iter().map(ApiError::from);
            for error in std::iter::once(found).chain(others) {
                match partial.miss(&error) {
                    Some(Miss::Certain) => self.others.push(partial.positions.locate(error)),
                    Some(Miss::Doubtful) => self.more = true,
                    Some(Miss::Caused) | None => {}
                }
            }
        }
        failures::report(self.first, self.others, self.more)
    }
}

/// The words of a line an ID could be. `uses`: leave out the ones that only refer to a token
/// (`$ink`) or a style (`.body`); on a directive they may be a wrongly written name.
fn words_of(line: &str, uses: bool) -> Vec<String> {
    let id = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut before = ' ';
    let mut words = Vec::new();
    for part in line.split_inclusive(|c| !id(c)) {
        let word = part.trim_end_matches(|c| !id(c));
        if !word.is_empty() && !(uses && matches!(before, '$' | '.')) {
            words.push(word.to_owned());
        }
        before = part.chars().last().unwrap_or(' ');
    }
    words
}
