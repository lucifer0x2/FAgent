//! Turns parsed lines into operations in source order: nesting gives `parentId`, nodes
//! (`node`) get their IDs and written defaults, and directives their operations. Each
//! operation keeps the position of the statement that produced it. A line with an error
//! writes no operation, but the lines after it are still read (see `issues`).
use super::directives;
use super::error::{Class, OcdError, Result};
use super::issues::Issues;
use super::lexer::Token;
use super::node::{self, Batch, Open};
use super::parser::{DirectiveStmt, NodeStmt, Part, Read, Stmt};
use super::{value, Compiled, MAX_OPERATIONS};
use serde_json::Value;

struct Expansion<'a> {
    out: Compiled,
    stack: Vec<Open>,
    batch: Batch,
    issues: &'a mut Issues,
    /// `None` before the first line; then the previous directive's name, if it was one
    /// that takes no children.
    previous: Option<Option<String>>,
}

pub fn operations(lines: Vec<Read>, issues: &mut Issues) -> Compiled {
    let mut expansion = Expansion {
        out: Compiled::default(),
        stack: Vec::new(),
        batch: Batch::default(),
        issues,
        previous: None,
    };
    for line in lines {
        if expansion.issues.more || expansion.full() {
            break;
        }
        expansion.line(line);
    }
    expansion.close(0);
    expansion.out.auto_ids = expansion.batch.auto_ids;
    expansion.out
}

/// Runs `check` on a statement until it passes, adding each error and dropping the part it
/// points at. `None` when the statement cannot be compiled as written.
fn settle<S, T>(
    statement: &mut S,
    parts: fn(&mut S) -> &mut Vec<Part>,
    cut: &mut bool,
    issues: &mut Issues,
    check: impl Fn(&S) -> Result<T>,
) -> Option<T> {
    loop {
        let error = match check(statement) {
            Ok(value) => return (!*cut).then_some(value),
            Err(error) => error,
        };
        let parts = parts(statement);
        let wrong = parts.iter().position(|part| part.holds(&error));
        issues.add(error, *cut);
        *cut = true;
        parts.remove(wrong?);
        if issues.more {
            return None;
        }
    }
}

impl Expansion<'_> {
    /// Whether the last line crossed the operation limit.
    fn full(&self) -> bool {
        self.out.operations.len() > MAX_OPERATIONS
    }

    fn line(&mut self, line: Read) {
        let at = (line.line, line.depth * 2 + 1);
        self.nest(line.depth, at, line.statement.is_some());
        let mut cut = line.cut;
        self.previous = Some(None);
        match line.statement {
            None => node::recover(None, line.line, &mut self.stack, &mut self.batch),
            Some(Stmt::Node(node)) => self.node(node, &mut cut, at),
            Some(Stmt::Directive(d)) if d.name.text == "in" => self.within(d, &mut cut),
            Some(Stmt::Directive(d)) => {
                self.previous = Some(Some(d.name.text.clone()));
                self.directive(d, &mut cut, at);
            }
        }
        if self.full() {
            let message = format!(
                "Source compiles to more than {MAX_OPERATIONS} operations; split it into batches"
            );
            self.issues.add(OcdError::new(at.0, at.1, message), false);
        }
    }

    /// Closes the containers at `depth` and deeper, leaving the parent of a line there. A line
    /// that could not be read (`read` is false) has its error already: the rest of a statement
    /// on a line of its own is one mistake, not a second one in its indentation.
    fn nest(&mut self, depth: usize, (line, column): (usize, usize), read: bool) {
        if depth > self.stack.len() && !read {
            self.stack.resize_with(depth, Open::unknown);
        } else if depth > self.stack.len() {
            let message = match &self.previous {
                None => "The first line must not be indented".to_owned(),
                Some(Some(name)) => {
                    format!(
                        "Indented under @{name}, which takes no children; only nodes and @in do"
                    )
                }
                Some(None) => "Indented deeper than one level below the line above".to_owned(),
            };
            let error = OcdError::new(line, column, message).class(Class::Nesting);
            self.issues.add(error, false);
            self.stack.resize_with(depth, Open::unknown);
        }
        self.close(depth);
    }

    fn close(&mut self, depth: usize) {
        for open in self.stack.drain(depth..) {
            if let Some(at) = open.within.filter(|_| open.children == 0) {
                // `at` is the name after `@`; point at the `@`.
                let error = OcdError::new(at.line, at.col - 1, "@in needs indented child nodes");
                self.issues.add(error.class(Class::Placed), false);
            }
        }
    }

    fn emit(&mut self, op: Value, at: (usize, usize)) {
        self.out.operations.push(op);
        self.out.positions.push(at);
    }

    fn directive(&mut self, mut d: DirectiveStmt, cut: &mut bool, at: (usize, usize)) {
        let ops = settle(
            &mut d,
            |d| &mut d.parts,
            cut,
            self.issues,
            |d| {
                // A token's default value is its second positional argument.
                match d.name.text.as_str() {
                    "set" => {}
                    "token" => no_null(&d.parts, &d.positional[1..])?,
                    _ => no_null(&d.parts, &[])?,
                }
                directives::operations(d)
            },
        );
        for op in ops.into_iter().flatten() {
            self.emit(op, at);
        }
    }

    fn within(&mut self, mut d: DirectiveStmt, cut: &mut bool) {
        let open = settle(
            &mut d,
            |d| &mut d.parts,
            cut,
            self.issues,
            |d| {
                no_null(&d.parts, &[])?;
                within(d)
            },
        );
        self.stack.push(match open {
            Some((id, at)) => Open::within(id, at, &self.batch),
            // The masters its children belong to are still known.
            None => Open {
                masters: self.batch.around(&d.positional[0].text),
                ..Open::unknown()
            },
        });
    }

    fn node(&mut self, mut node: NodeStmt, cut: &mut bool, at: (usize, usize)) {
        let (issues, batch) = (&mut *self.issues, &self.batch);
        settle(
            &mut node,
            |n| &mut n.parts,
            cut,
            issues,
            |n| no_null(node::without_text_sizes(n), &[]),
        );
        let placed = node::placement(&node, self.stack.last());
        let placed = placed.map_err(|error| issues.add(error, *cut)).is_ok();
        // Which descendants a master has is unknown once any nesting is wrong.
        let unknown = Batch::default();
        let batch = if issues.nesting { &unknown } else { batch };
        let written = settle(
            &mut node,
            |n| &mut n.parts,
            cut,
            issues,
            |n| node::read(n, batch),
        );
        let unused = node::unused(&node, &self.batch);
        let unused = unused.map_err(|error| issues.add(error, *cut)).is_ok();
        if let Some(written) = written.filter(|_| placed && unused) {
            match node::create(&node, written, &mut self.stack, &mut self.batch) {
                Ok(op) => return self.emit(op, at),
                Err(error) => self.issues.add(error, *cut),
            }
        }
        node::recover(Some(&node), at.0, &mut self.stack, &mut self.batch);
    }
}

/// A bare `null` removes a prop, which only `@set` does; anywhere else it is a mistake for
/// leaving the key out or for the text "null". A text node's `w=null` and `h=null` keep the
/// size unset where a default would be written (`node`).
fn no_null<'a>(parts: impl IntoIterator<Item = &'a Part>, values: &'a [Token]) -> Result<()> {
    let attrs = parts.into_iter().filter_map(|part| match part {
        Part::Attr(_, value) => Some(value),
        _ => None,
    });
    match attrs.chain(values).find(|token| value::is_null(token)) {
        Some(token) => Err(token.error(
            "null only removes a prop on @set (@set <id> key=null); leave the key out here, or write \"null\" for the text",
        )),
        None => Ok(()),
    }
}

/// `@in parentId`: exactly one ID, with the position of the directive; the new nodes go on the
/// indented lines below it.
fn within(d: &DirectiveStmt) -> Result<(String, Token)> {
    if let Some(part) = d.parts.first() {
        let at = directives::token_of(part);
        return Err(at.error("@in takes only a parent ID; write its children on indented lines"));
    }
    Ok((value::id(&d.positional[0])?, d.name.clone()))
}
