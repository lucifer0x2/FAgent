//! What is refused before and while the markup is parsed.
use super::super::shapes::{clipped, quoted};
use fagent_storage::MAX_SVG_BYTES;
use roxmltree::Error;
use std::{borrow::Cow, ops::Range};

const MAX_ELEMENTS: usize = 1024;
/// The `<svg>` is the first.
const MAX_LEVELS: usize = 32;
/// Of one element. `roxmltree` compares each with all others.
const MAX_ATTRIBUTES: usize = 64;
/// `xmlns:…` in the whole file. `roxmltree` compares them for every element that declares one.
const MAX_PREFIXES: usize = 32;

const SMALLER: &str = "Simplify it, or import the picture as a PNG";

/// The limits, before anything is parsed: `roxmltree` calls itself for every level, and no option of
/// it bounds that. This follows its grammar and stops where it stops, so it sees every level that the
/// parser would enter.
///
/// Returns what to parse: `markup` with spaces for its `<!DOCTYPE>`, so that the parser never reads one
/// and every line and place stays as it is.
pub(super) fn check(markup: &str) -> Result<Cow<'_, str>, String> {
    if markup.len() > MAX_SVG_BYTES {
        let bytes = markup.len();
        return Err(format!(
            "The SVG has {bytes} bytes; a vector takes {MAX_SVG_BYTES}. {SMALLER}"
        ));
    }
    let (mut at, mut elements, mut levels, mut prefixes) = (0, 0, 0_usize, 0);
    let mut doctype = None;
    while let Some(next) = markup[at..].find('<') {
        let from = at + next;
        let rest = &markup[from..];
        let end = |begin: &str, end: &str| {
            let length = rest[begin.len()..].find(end)?;
            Some(begin.len() + length + end.len())
        };
        let end = if rest.starts_with("<!--") {
            end("<!--", "-->")
        } else if rest.starts_with("<![CDATA[") {
            end("<![CDATA[", "]]>")
        } else if rest.starts_with("<!") {
            let word = rest.get(2..9).unwrap_or_default();
            let is_doctype = word.eq_ignore_ascii_case("DOCTYPE");
            let is_first = elements == 0 && doctype.is_none();
            let end = plain_doctype(rest).filter(|_| is_first);
            if is_doctype && end.is_none() {
                let line = line(markup, from);
                return Err(format!(
                    "<!DOCTYPE> on line {line} is not supported: a vector takes one <!DOCTYPE svg> \
                     before the <svg>, without declarations of its own; remove it"
                ));
            }
            doctype = doctype.or(end.map(|end| from..from + end));
            end
        } else if rest.starts_with("<?") {
            end("<?", "?>")
        } else if rest.starts_with("</") {
            levels = levels.saturating_sub(1);
            end("</", ">")
        } else {
            let tag = Tag::read(rest);
            elements += 1;
            levels += 1;
            prefixes += tag.prefixes;
            let too = |what: String| {
                let (name, line) = (clipped(tag.name), line(markup, from));
                Err(format!("<{name}> on line {line} {what}. {SMALLER}"))
            };
            if elements > MAX_ELEMENTS {
                return too(format!(
                    "is one too many: a vector takes {MAX_ELEMENTS} elements"
                ));
            }
            if levels > MAX_LEVELS {
                return too(format!("is too deep: a vector takes {MAX_LEVELS} levels"));
            }
            if tag.attributes > MAX_ATTRIBUTES {
                return too(format!("has more than {MAX_ATTRIBUTES} attributes"));
            }
            if prefixes > MAX_PREFIXES {
                return too(format!("declares more than {MAX_PREFIXES} namespaces"));
            }
            levels -= usize::from(tag.empty);
            tag.end
        };
        // Without an end the parser goes no further either, and says why.
        let Some(end) = end else { break };
        at = from + end;
    }
    Ok(match doctype {
        Some(doctype) => blanked(markup, doctype).into(),
        None => markup.into(),
    })
}

/// Where the `<!DOCTYPE svg …>` ends that `text` begins with; `None` for one that declares something by
/// itself, such as entities, or is for another kind of document. It may name a file, which nobody
/// loads.
fn plain_doctype(text: &str) -> Option<usize> {
    const SPACE: [char; 4] = [' ', '\t', '\r', '\n'];
    let spaced = |text| Some(str::trim_start_matches(text, SPACE)).filter(|rest| *rest != text);
    let literal = |text: &'_ str| {
        let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        text[1..].find(quote).map(|end| end + 2)
    };
    let mut rest = spaced(text.strip_prefix("<!DOCTYPE")?)?.strip_prefix("svg")?;
    let literals = match spaced(rest).and_then(|rest| rest.get(..6)) {
        Some("PUBLIC") => 2,
        Some("SYSTEM") => 1,
        _ => 0,
    };
    if literals > 0 {
        rest = &spaced(rest)?[6..];
    }
    for _ in 0..literals {
        rest = spaced(rest)?;
        rest = &rest[literal(rest)?..];
    }
    let rest = rest.trim_start_matches(SPACE).strip_prefix('>')?;
    Some(text.len() - rest.len())
}

/// `markup` with spaces in place of `range`, and its line breaks.
fn blanked(markup: &str, range: Range<usize>) -> String {
    let blank = |byte| if byte == b'\n' { '\n' } else { ' ' };
    let mut out = String::with_capacity(markup.len());
    out.push_str(&markup[..range.start]);
    out.extend(markup[range.clone()].bytes().map(blank));
    out.push_str(&markup[range.end..]);
    out
}

/// A start tag as [`check`] sees it.
pub(super) struct Tag<'a> {
    pub name: &'a str,
    attributes: usize,
    prefixes: usize,
    /// It ends with `/>`.
    empty: bool,
    /// Behind its `>`.
    end: Option<usize>,
}

impl<'a> Tag<'a> {
    pub fn read(text: &'a str) -> Self {
        let is_end = |c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>');
        let mut tag = Self {
            name: text[1..].split(is_end).next().unwrap_or_default(),
            attributes: 0,
            prefixes: 0,
            empty: false,
            end: None,
        };
        let (mut quote, mut from) = (None, 1);
        for (at, byte) in text.bytes().enumerate().skip(1) {
            match (quote, byte) {
                // Not allowed anywhere in a tag.
                (_, b'<') => break,
                (Some(open), _) => {
                    if byte == open {
                        (quote, from) = (None, at + 1);
                    }
                }
                (None, b'"' | b'\'') => {
                    tag.attributes += 1;
                    tag.prefixes += usize::from(text[from..at].contains("xmlns:"));
                    quote = Some(byte);
                }
                (None, b'>') => {
                    tag.empty = text.as_bytes()[at - 1] == b'/';
                    tag.end = Some(at + 1);
                    break;
                }
                _ => {}
            }
        }
        tag
    }
}

/// What the parser refuses. Its own messages quote names of any length.
pub(super) fn malformed(error: Error) -> String {
    let line = error.pos().row;
    let what = match &error {
        Error::UnexpectedCloseTag(open, close, _) => format!(
            "</{}> on line {line} closes <{}>",
            clipped(close),
            clipped(open)
        ),
        Error::UnknownNamespace(prefix, _) => {
            format!(
                "the prefix {} on line {line} is not declared",
                quoted(prefix)
            )
        }
        Error::DuplicatedNamespace(name, _) | Error::DuplicatedAttribute(name, _) => {
            format!("{} on line {line} is there twice", quoted(name))
        }
        Error::UnknownEntityReference(name, _) => format!(
            "the entity {} on line {line} is unknown; write the character",
            quoted(name)
        ),
        other => other.to_string(),
    };
    format!("The SVG is not valid XML: {what}")
}

pub(super) fn line(markup: &str, at: usize) -> usize {
    1 + markup.as_bytes()[..at]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
