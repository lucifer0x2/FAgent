//! OCD v1: a line DSL that `apply_batch` accepts as `source` and compiles into the ordinary
//! JSON `operations` array before schema validation. Nothing here touches storage: the compiled
//! batch is validated and committed exactly like an inline one. Grammar and shorthands are
//! published in `skill://fagent/ocd.md`.
mod apply;
mod auto_id;
mod defaults;
mod directives;
mod error;
mod expand;
mod instance_keys;
mod issues;
mod keys;
mod lexer;
mod node;
mod notes;
mod parser;
pub mod print;
mod props;
mod rejected;
mod set;
mod value;

pub use apply::compile_into;
pub use error::OcdError;
use fagent_storage::MAX_BATCH_BYTES;
use issues::Issues;
pub use rejected::Rejected;
use serde_json::Value;

/// The `operations` limit of `apply_batch`; a longer source fails while parsing, at the line
/// that crosses it, instead of with a generic schema error.
const MAX_OPERATIONS: usize = 500;

/// Compiled operations and, for each, the 1-based `(line, column)` of the statement that
/// produced it, plus each generated node ID with its line. Positions and IDs are reported to
/// the caller; they are not part of the batch.
#[derive(Debug, Default)]
pub struct Compiled {
    pub operations: Vec<Value>,
    pub positions: Vec<(usize, usize)>,
    pub auto_ids: Vec<(usize, String)>,
}

/// A source with errors: the first is what a compiler that stops at once reports.
#[derive(Debug)]
pub struct Failed {
    pub issues: Issues,
    /// The operations of the lines without an error.
    pub partial: Compiled,
}

impl Failed {
    /// An error of the source as a whole.
    fn only(error: OcdError) -> Box<Self> {
        let mut issues = Issues::default();
        issues.add(error, false);
        Box::new(Self {
            issues,
            partial: Compiled::default(),
        })
    }
}

/// Compiles OCD source into operations.
pub fn compile(source: &str) -> Result<Compiled, Box<Failed>> {
    if source.len() > MAX_BATCH_BYTES {
        return Err(Failed::only(too_long(source)));
    }
    let mut issues = Issues::default();
    let lines = lexer::lines(source, &mut issues);
    if lines.is_empty() && issues.none() {
        let error = OcdError::new(1, 1, "Source has no nodes or directives");
        return Err(Failed::only(error));
    }
    let mut read = Vec::with_capacity(lines.len());
    for line in lines {
        read.push(parser::read(line, &mut issues));
    }
    let compiled = expand::operations(read, &mut issues);
    if !issues.none() {
        return Err(Box::new(Failed {
            issues,
            partial: compiled,
        }));
    }
    if compiled.operations.is_empty() {
        let error = OcdError::new(1, 1, "Source compiles to no operations");
        return Err(Failed::only(error));
    }
    Ok(compiled)
}

/// The 2 MiB cap counts UTF-8 bytes; the error points at the character that crosses it.
fn too_long(source: &str) -> OcdError {
    let mut cut = MAX_BATCH_BYTES;
    while !source.is_char_boundary(cut) {
        cut -= 1;
    }
    let before = &source[..cut];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;
    let bytes = source.len();
    OcdError::new(
        line,
        column,
        format!("Source is {bytes} UTF-8 bytes; the limit is {MAX_BATCH_BYTES} (2 MiB): split it into batches"),
    )
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_cost;
#[cfg(test)]
mod tests_edits;
#[cfg(test)]
mod tests_errors;
#[cfg(test)]
mod tests_feedback;
#[cfg(test)]
mod tests_issues;
#[cfg(test)]
mod tests_rules;
#[cfg(test)]
mod tests_set;
#[cfg(test)]
mod tests_shorthands;
