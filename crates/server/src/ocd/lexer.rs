//! Splits source into indented lines of whitespace-separated tokens. A quoted string or a
//! `{json}`/`[json]` value is one token even when it contains spaces; `//` after whitespace
//! starts a comment. Columns count characters, not bytes, from 1.
use super::error::{Class, OcdError, Result};
use super::issues::Issues;
use super::parser::starts_statement;

/// One token and where it starts.
#[derive(Debug, Clone)]
pub struct Token {
    pub text: String,
    pub line: usize,
    pub col: usize,
}

/// The most characters of a token that an error repeats: a path that lost its quotes is one
/// token, or very many.
const QUOTED: usize = 40;

impl Token {
    /// The start of the text, for a message.
    pub fn quoted(&self) -> String {
        match self.text.char_indices().nth(QUOTED) {
            Some((end, _)) => format!("{}…", &self.text[..end]),
            None => self.text.clone(),
        }
    }
    pub fn error(&self, message: impl Into<String>) -> OcdError {
        OcdError::new(self.line, self.col, message)
    }
    /// The part of this token from character `offset`, keeping its true column. It scans from
    /// the start: callers cutting a token into many parts use [`Token::part`] instead.
    pub fn slice(&self, offset: usize, len: Option<usize>) -> Token {
        let chars = self.text.chars().skip(offset);
        let text = match len {
            Some(len) => chars.take(len).collect(),
            None => chars.collect(),
        };
        self.part(text, offset)
    }
    /// A token for `text` found at character `offset` of this one.
    pub fn part(&self, text: String, offset: usize) -> Token {
        Token {
            text,
            line: self.line,
            col: self.col + offset,
        }
    }
}

/// A non-empty line: its nesting depth (2 spaces per level) and tokens.
#[derive(Debug)]
pub struct Line {
    pub number: usize,
    pub depth: usize,
    /// Empty when the line's first token has no end.
    pub tokens: Vec<Token>,
    /// A token that has no end was dropped, with the rest of the line.
    pub cut: bool,
}

pub fn lines(source: &str, issues: &mut Issues) -> Vec<Line> {
    let mut out = Vec::new();
    // A string or JSON value was left open: it may go on over the next lines.
    let mut open = false;
    for (index, raw) in source.lines().enumerate() {
        if issues.more {
            break;
        }
        let line = index + 1;
        if raw.trim_start().is_empty() {
            continue;
        }
        if open && !starts_statement(raw) {
            issues.lines.insert(line);
            issues.unread.insert(line);
            // It may also have been a parent of the lines below.
            issues.nesting = true;
            continue;
        }
        let chars: Vec<char> = raw.chars().collect();
        let indent = chars.iter().take_while(|c| **c == ' ').count();
        let mut tokens = Vec::new();
        let read = read_tokens(&chars, indent, line, &mut tokens);
        let cut = read.is_err();
        open = cut;
        if let Err(error) = read {
            issues.add(error, false);
        } else if tokens.is_empty() {
            continue;
        }
        let message = match chars[indent] {
            '\t' => Some("Indent with spaces, not tabs".to_owned()),
            other if other.is_whitespace() => Some(format!(
                "Indent with ASCII spaces, not U+{:04X}",
                other as u32
            )),
            _ if indent % 2 != 0 => {
                Some(format!("Indent is {indent} spaces; use 2 spaces per level"))
            }
            _ => None,
        };
        if let Some(message) = message {
            let error = OcdError::new(line, indent + 1, message).class(Class::Nesting);
            issues.add(error, false);
        }
        out.push(Line {
            number: line,
            depth: indent / 2,
            tokens,
            cut,
        });
    }
    out
}

fn read_tokens(chars: &[char], start: usize, line: usize, out: &mut Vec<Token>) -> Result<()> {
    let mut i = start;
    loop {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || (chars[i] == '/' && chars.get(i + 1) == Some(&'/')) {
            return Ok(());
        }
        let begin = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i = match chars[i] {
                '"' => skip_string(chars, i, line)?,
                '{' | '[' => skip_json(chars, i, line)?,
                _ => i + 1,
            };
        }
        out.push(Token {
            text: chars[begin..i].iter().collect(),
            line,
            col: begin + 1,
        });
    }
}

/// Index after the closing quote of the string opened at `open`.
fn skip_string(chars: &[char], open: usize, line: usize) -> Result<usize> {
    let mut i = open + 1;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            '"' => return Ok(i + 1),
            _ => i += 1,
        }
    }
    Err(OcdError::new(
        line,
        open + 1,
        "Unterminated string; close it with \" on the same line",
    ))
}

/// Index after the bracket closing the JSON value opened at `open`.
fn skip_json(chars: &[char], open: usize, line: usize) -> Result<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                i = skip_string(chars, i, line)?;
                continue;
            }
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err(OcdError::new(
        line,
        open + 1,
        format!(
            "Unclosed {}; a JSON value must end on its line",
            chars[open]
        ),
    ))
}
