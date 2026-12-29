//! Syntax of one line: a node (`kind[#id][.style] parts… ["text"]`) or a directive
//! (`@name positional… parts…`). Meaning (IDs, shorthands, defaults) is applied in `expand`.
use super::error::{Class, OcdError, Result};
use super::issues::Issues;
use super::keys::effective_key;
use super::lexer::{Line, Token};

/// Node kinds as written in source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Page,
    Frame,
    Group,
    Rect,
    Text,
    Image,
    /// A frame that is a component.
    Comp,
    /// A vector that is a component.
    Icon,
    Use,
    Vector,
}

impl Kind {
    /// Whether the line makes a component master.
    pub fn master(self) -> bool {
        matches!(self, Self::Comp | Self::Icon)
    }
}

const KINDS: [(&str, Kind); 11] = [
    ("page", Kind::Page),
    ("frame", Kind::Frame),
    ("group", Kind::Group),
    ("rect", Kind::Rect),
    ("rectangle", Kind::Rect),
    ("text", Kind::Text),
    ("image", Kind::Image),
    ("comp", Kind::Comp),
    ("icon", Kind::Icon),
    ("use", Kind::Use),
    ("vector", Kind::Vector),
];

/// What follows the head, in source order (later parts win).
#[derive(Debug, Clone)]
pub enum Part {
    /// `.styleId`
    Style(Token),
    /// `400x44`: the width and height tokens.
    Size(Token, Token),
    /// `row`, `col`, `free`, `wrap`
    Flag(Token),
    /// `key=value`; a bare `clip` is `clip=true`.
    Attr(Token, Token),
    /// A trailing quoted string.
    Text(Token),
}

#[derive(Debug)]
pub struct NodeStmt {
    pub head: Token,
    pub kind: Kind,
    pub id: Option<Token>,
    /// `use <componentId>`
    pub component: Option<Token>,
    pub parts: Vec<Part>,
}

#[derive(Debug)]
pub struct DirectiveStmt {
    pub name: Token,
    pub positional: Vec<Token>,
    pub parts: Vec<Part>,
}

impl Part {
    /// Whether an error at `(line, column)` points into this part.
    pub fn holds(&self, error: &OcdError) -> bool {
        let (first, last) = match self {
            Part::Style(t) | Part::Flag(t) | Part::Text(t) => (t, t),
            Part::Size(first, last) | Part::Attr(first, last) => (first, last),
        };
        let end = last.col + last.text.chars().count();
        // An empty value (`gap=`) is reported right after its `=`.
        error.line == first.line && (first.col..=end).contains(&error.column)
    }
}

#[derive(Debug)]
pub enum Stmt {
    Node(NodeStmt),
    Directive(DirectiveStmt),
}

/// Positional arguments each directive takes (min, max) before its parts, and its usage.
const DIRECTIVES: [(&str, usize, usize, &str); 13] = [
    ("token", 2, 2, "@token id value, e.g. @token ink #111827"),
    ("style", 1, 1, "@style id key=value…"),
    ("set", 1, 1, "@set id key=value…"),
    ("del", 1, 1, "@del id"),
    ("move", 2, 3, "@move id parentId [index]"),
    ("order", 2, 2, "@order id index"),
    ("dup", 2, 4, "@dup id prefix [parentId] [index]"),
    ("note", 1, 1, "@note nodeId \"text\" [id=] [author=]"),
    ("reply", 1, 1, "@reply noteId \"text\""),
    (
        "note-set",
        1,
        1,
        "@note-set noteId [\"text\"] [resolved=] [node=]",
    ),
    ("resolve", 1, 1, "@resolve noteId"),
    ("note-del", 1, 1, "@note-del noteId"),
    ("in", 1, 1, "@in parentId"),
];

/// A line as far as its errors let it be read.
#[derive(Debug)]
pub struct Read {
    pub line: usize,
    pub depth: usize,
    /// `None` when its first words say too little: what the line creates is unknown.
    pub statement: Option<Stmt>,
    /// An error dropped some of its parts.
    pub cut: bool,
}

/// Parses `line`, adding its errors to `issues`.
pub fn read(line: Line, issues: &mut Issues) -> Read {
    let mut read = Read {
        line: line.number,
        depth: line.depth,
        statement: None,
        cut: line.cut,
    };
    let mut tokens = line.tokens.into_iter();
    // A line whose first token has no end was reported with it.
    if let Some(head) = tokens.next() {
        let statement = match head.text.starts_with('@') {
            true => directive(&head, tokens.collect(), issues, &mut read.cut),
            false => node(&head, tokens, issues, &mut read.cut),
        };
        match statement {
            Ok(statement) => read.statement = Some(statement),
            Err(error) => issues.add(error, read.cut),
        }
    }
    if read.statement.is_none() {
        issues.unread.insert(read.line);
    }
    read
}

fn directive(
    head: &Token,
    mut rest: Vec<Token>,
    issues: &mut Issues,
    cut: &mut bool,
) -> Result<Stmt> {
    let name = &head.text[1..];
    let Some(&(_, min, max, usage)) = DIRECTIVES.iter().find(|d| d.0 == name) else {
        return Err(head.error(format!(
            "Unknown directive `{}`; use @token, @style, @set, @del, @move, @order, @dup, @in or a note directive (@note, @reply, @note-set, @resolve, @note-del)",
            head.text
        )));
    };
    // A quoted string is a part (note text), except as a token's value: `@token ink "#111"`.
    let positional = |(i, t): &(usize, &Token)| match t.text.starts_with('"') {
        true => name == "token" && *i == 1,
        false => !t.text.contains('='),
    };
    let count = rest
        .iter()
        .enumerate()
        .take(max)
        .take_while(positional)
        .count();
    if count < min {
        let message = format!("@{name} needs {min} argument(s): {usage}");
        return Err(match rest.get(count) {
            Some(wrong) => wrong.error(message),
            None => head.error(message).class(Class::Lacking),
        });
    }
    let mut tail = rest.split_off(count);
    // A bare `clip` is a node prop; on @token it would become a theme named `clip`.
    let clip = tail
        .iter()
        .position(|t| name == "token" && t.text == "clip");
    if let Some(at) = clip {
        let error = tail
            .remove(at)
            .error("@token takes theme=value, type= and name=");
        issues.add(error, *cut);
        *cut = true;
    }
    let parts = parts(tail, true, issues, cut);
    Ok(Stmt::Directive(DirectiveStmt {
        name: head.slice(1, None),
        positional: rest,
        parts,
    }))
}

fn node(
    head: &Token,
    mut tokens: impl Iterator<Item = Token>,
    issues: &mut Issues,
    cut: &mut bool,
) -> Result<Stmt> {
    let (kind, id, style) = split_head(head)?;
    let component = if kind == Kind::Use {
        let bare = |t: &Token| !t.text.contains('=') && !t.text.starts_with(['"', '.']);
        let token = tokens.next().filter(bare);
        Some(token.ok_or_else(|| {
            let error = head.error("use needs a component ID: use#id <componentId>");
            error.class(Class::Lacking)
        })?)
    } else {
        None
    };
    let mut parts = parts(tokens.collect(), false, issues, cut);
    if let Some(style) = style {
        parts.insert(0, Part::Style(style));
    }
    Ok(Stmt::Node(NodeStmt {
        head: head.clone(),
        kind,
        id,
        component,
        parts,
    }))
}

/// Whether a line surely is a statement of its own, not the rest of a text that was left open
/// above it: prose may well begin with `use` or `text`.
pub fn starts_statement(line: &str) -> bool {
    let first = line.split_whitespace().next().unwrap_or_default();
    if let Some(name) = first.strip_prefix('@') {
        return DIRECTIVES.iter().any(|d| d.0 == name);
    }
    let kind = first.split(['#', '.']).next().unwrap_or_default();
    let syntax = |t: &str| t.starts_with('.') || t.contains('=') || worded_size(t).is_some();
    KINDS.iter().any(|(name, _)| *name == kind)
        && (kind.len() < first.len() || line.split_whitespace().nth(1).is_some_and(syntax))
}

/// `kind[#id][.style]`
fn split_head(head: &Token) -> Result<(Kind, Option<Token>, Option<Token>)> {
    let text = &head.text;
    let kind_len = text.chars().take_while(|c| c.is_ascii_alphabetic()).count();
    let word = &text[..kind_len];
    let kind = KINDS
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, k)| *k);
    let kind = kind.ok_or_else(|| {
        head.error(format!(
            "Unknown node kind `{word}`; use page, frame, group, rect, text, image, vector, comp, icon or use"
        ))
    })?;
    let rest = &text[kind_len..];
    let rest_len = rest.chars().count();
    let style_at = rest.chars().position(|c| c == '.').unwrap_or(rest_len);
    let id = match rest.strip_prefix('#') {
        Some(_) => Some(head.slice(kind_len + 1, Some(style_at - 1))),
        None if style_at == 0 => None,
        None => return Err(head.error(format!("Expected #id or .style after `{word}`"))),
    };
    let style = (style_at < rest_len).then(|| head.slice(kind_len + style_at, None));
    Ok((kind, id, style))
}

/// `text_anywhere`: a directive's quoted text may sit among its attributes; a node's is last.
/// A wrong token is dropped, and `cut` set; a word that fits nowhere ends the line, since the
/// words after it may belong to it (`gap = 8`, `text Sign in`).
fn parts(
    tokens: Vec<Token>,
    text_anywhere: bool,
    issues: &mut Issues,
    cut: &mut bool,
) -> Vec<Part> {
    let last = tokens.len().saturating_sub(1);
    let mut out = Vec::new();
    for (index, token) in tokens.into_iter().enumerate() {
        match part(token, text_anywhere || index == last) {
            Ok(part) => out.push(part),
            Err(error) => {
                let plain = error.suggestion.is_some() || error.message == MISPLACED_TEXT;
                issues.add(error, *cut);
                *cut = true;
                if !plain {
                    break;
                }
            }
        }
    }
    out
}

const MISPLACED_TEXT: &str = "A quoted text must be the last item on its line";

fn part(token: Token, text_here: bool) -> Result<Part> {
    let text = token.text.as_str();
    // A complete `.5x10` is a size; any other `.x` is a style with an ordinary ID (`.123`).
    let dotted = text.starts_with('.');
    let dotted_size = if dotted { size(&token) } else { None };
    Ok(if let Some(size) = dotted_size {
        size
    } else if dotted {
        Part::Style(token)
    } else if text.starts_with('"') {
        if !text_here {
            return Err(token.error(MISPLACED_TEXT));
        }
        Part::Text(token)
    } else if let Some(eq) = text.find('=') {
        let eq = text[..eq].chars().count();
        if eq == 0 {
            return Err(token.error("Missing key before ="));
        }
        Part::Attr(token.slice(0, Some(eq)), token.slice(eq + 1, None))
    } else if matches!(text, "row" | "col" | "free" | "wrap") {
        Part::Flag(token)
    } else if text == "clip" {
        // A bare `clip` is `clip=true`; the value points at the key.
        let on = token.part("true".into(), 0);
        Part::Attr(token, on)
    } else if let Some(size) = size(&token) {
        size
    } else {
        return Err(unexpected(&token));
    })
}

/// `WxH` with plain numbers on both sides (`.5x10` included).
fn size(token: &Token) -> Option<Part> {
    let (w, h) = token.text.split_once('x')?;
    let numeric = |s: &str| !s.is_empty() && s.parse::<f64>().is_ok_and(f64::is_finite);
    let first = w
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_digit() || *b == b'.');
    (numeric(w) && numeric(h) && first).then(|| {
        let w_len = w.chars().count();
        Part::Size(token.slice(0, Some(w_len)), token.slice(w_len + 1, None))
    })
}

/// The attributes for a size `WxH` does not take: `fillx44` is `w=fill h=44`.
fn worded_size(text: &str) -> Option<String> {
    let side = |s: &str| {
        let number = s.strip_suffix('%').unwrap_or(s);
        matches!(s, "fill" | "hug") || number.parse::<f64>().is_ok_and(f64::is_finite)
    };
    // No side holds an `x`, so the first one parts them.
    let (w, h) = text.split_once('x')?;
    (side(w) && side(h)).then(|| format!("w={w} h={h}"))
}

fn unexpected(token: &Token) -> OcdError {
    let key = token.text.as_str();
    if let Some(attributes) = worded_size(key) {
        let message = format!("`{key}` is no size: WxH takes two numbers; write {attributes}");
        return token.error(message).suggest(Some(&attributes));
    }
    if effective_key(key).is_some() {
        return token.error(format!(
            "`{key}` needs a value: write {key}=<value>; only clip, row, col, free and wrap stand alone"
        ));
    }
    let flag = match key {
        "column" | "vertical" | "stack" => Some("col"),
        "horizontal" => Some("row"),
        "absolute" => Some("free"),
        _ => None,
    };
    token
        .error(format!(
            "Unexpected `{}`; expected key=value, a flag (row, col, free, wrap, clip), WxH, .style or a final \"text\"",
            token.quoted()
        ))
        .suggest(flag)
}
