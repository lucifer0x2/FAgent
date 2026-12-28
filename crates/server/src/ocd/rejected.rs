//! A source that was not applied: its errors, and what is needed to find references to nothing
//! in the lines that did compile. Those lines are previewed on their own; what they miss is
//! only told when no wrong line can be what provides it.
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
    pub operations: Vec<Value>,
    positions: Positions,
    words: HashSet<String>,
    /// First words of wrong `@dup` lines, one of which is the prefix of the copies.
    copies: Vec<String>,
}

impl Partial {
    fn new(source: &str, failed: Failed) -> Self {
        let lines = failed.issues.lines;
        let wrong = source.lines().enumerate();
        let wrong = wrong.filter(|(i, _)| lines.contains(&(i + 1)));
        let (mut words, mut copies) = (HashSet::new(), Vec::new());
        for (_, line) in wrong {
            let directive = line.trim_start().starts_with('@');
            let found = words_of(line, !directive);
            if line.trim_start().starts_with("@dup") {
                copies.extend(found.iter().take(4).cloned());
            }
            words.extend(found);
        }
        let (operations, positions) = Positions::of(failed.partial);
        Self {
            operations,
            positions,
            words,
            copies,
        }
    }

    /// Whether `error`, met by the lines that compiled, is a reference to something that no
    /// wrong line can provide: its ID stands in none of them.
    fn certain(&self, error: &ApiError) -> bool {
        let missing = error.0.node.as_ref().and_then(|n| n.missing.as_deref());
        let Some((kind, id)) = missing.and_then(|key| key.split_once(':')) else {
            return false;
        };
        let node = matches!(kind, "node" | "component");
        let generated = || {
            let hash = id.rsplit('-').next().unwrap_or_default();
            hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        };
        let copied = || self.copies.iter().any(|prefix| id.starts_with(prefix));
        let known = matches!(kind, "token" | "style" | "font" | "asset");
        (known || node)
            && !self.words.contains(id)
            && !(node && (id == UNKNOWN || generated() || copied()))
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
            let certain = std::iter::once(found).chain(others);
            let certain = certain.filter(|e| partial.certain(e));
            let certain = certain.map(|e| partial.positions.locate(e));
            self.others.extend(certain);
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
