//! A strict parser for SVG path data: the grammar of SVG 2, and an error with its place for
//! everything else. `kurbo::BezPath::from_svg` stops at what it does not know and returns what it
//! has so far, and takes numbers that are infinite.
use crate::limits::{MAX_COMMANDS, MAX_COORDINATE, MAX_PARTS, MAX_PATH_BYTES};
use crate::outline::points;
use kurbo::{Arc, BezPath, PathEl, Point, SvgArc, Vec2};
use std::fmt;

/// Path data that was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// Absolute; arcs are cubics. Every point is finite and within [`MAX_COORDINATE`].
    pub outline: BezPath,
    /// See [`MAX_COMMANDS`].
    pub commands: usize,
}

/// What could have been where something else was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expected {
    Number,
    /// `0` or `1` in an arc.
    Flag,
    NumberOrCommand,
    Command,
}

/// Why path data is refused. The message (`Display`) quotes one character of it at most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathError {
    /// It is empty, or does not begin with `M` or `m`.
    Start,
    /// `at` counts characters from 1; `found` is `None` at the end.
    Syntax {
        at: usize,
        found: Option<char>,
        expected: Expected,
    },
    /// The number or the arguments at `at` lead further than [`MAX_COORDINATE`] from 0.
    Range { at: usize },
    /// This many bytes in all entries.
    Bytes(usize),
    /// More than [`MAX_COMMANDS`] in all entries.
    Commands,
    /// This many entries.
    Parts(usize),
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const COMMANDS: &str = "a command (M L H V C S Q T A Z)";
        match self {
            Self::Start => write!(f, "Path data must start with M or m"),
            Self::Syntax {
                at,
                found,
                expected,
            } => {
                match found {
                    Some(found) => {
                        write!(f, "Path data is invalid at character {at} ({found:?}): ")?;
                    }
                    None => write!(f, "Path data ends too early: ")?,
                }
                match expected {
                    Expected::Number => write!(f, "expected a number"),
                    Expected::Flag => write!(f, "expected an arc flag, 0 or 1"),
                    Expected::NumberOrCommand => write!(f, "expected a number or {COMMANDS}"),
                    Expected::Command => write!(f, "expected {COMMANDS}"),
                }
            }
            Self::Range { at } => write!(
                f,
                "Path data at character {at} leaves the range of ±{MAX_COORDINATE}"
            ),
            Self::Bytes(bytes) => write!(
                f,
                "Path data has {bytes} bytes; a vector takes {MAX_PATH_BYTES}. Simplify it, or \
                 import the picture as a PNG"
            ),
            Self::Commands => write!(
                f,
                "Path data has more than {MAX_COMMANDS} commands, the most a vector takes. \
                 Simplify it, or import the picture as a PNG"
            ),
            Self::Parts(parts) => {
                write!(f, "path takes 1 to {MAX_PARTS} entries, this has {parts}")
            }
        }
    }
}

impl std::error::Error for PathError {}

/// A [`PathError`] in the `path` of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeError {
    /// The entry it is about; `None` when it is about all of them.
    pub part: Option<usize>,
    pub error: PathError,
}

/// Reads the path data of one node: its entries, bottom first, within the limits of all together.
pub fn scan_node(parts: &[&str]) -> Result<Vec<Path>, NodeError> {
    let whole = |error| NodeError { part: None, error };
    if !(1..=MAX_PARTS).contains(&parts.len()) {
        return Err(whole(PathError::Parts(parts.len())));
    }
    let bytes = parts.iter().map(|d| d.len()).sum();
    if bytes > MAX_PATH_BYTES {
        return Err(whole(PathError::Bytes(bytes)));
    }
    let mut commands = 0;
    let mut paths = Vec::with_capacity(parts.len());
    for (part, d) in parts.iter().enumerate() {
        let path = scan(d).map_err(|error| NodeError {
            part: Some(part),
            error,
        })?;
        commands += path.commands;
        if commands > MAX_COMMANDS {
            return Err(whole(PathError::Commands));
        }
        paths.push(path);
    }
    Ok(paths)
}

/// Reads one path. It is refused as a whole when any of it is wrong.
pub fn scan(d: &str) -> Result<Path, PathError> {
    if d.len() > MAX_PATH_BYTES {
        return Err(PathError::Bytes(d.len()));
    }
    let mut text = Text { all: d, at: 0 };
    text.skip_space();
    if !matches!(text.peek(), Some(b'M' | b'm')) {
        return Err(PathError::Start);
    }
    let mut pen = Pen::default();
    let mut expected = Expected::NumberOrCommand;
    loop {
        text.skip_space();
        let Some(letter) = text.peek() else {
            return Ok(Path {
                outline: pen.path,
                commands: pen.commands,
            });
        };
        let at = text.at;
        if !b"MmLlHhVvCcSsQqTtAaZz".contains(&letter) {
            return Err(text.unexpected(at, expected));
        }
        text.at += 1;
        if matches!(letter, b'Z' | b'z') {
            pen.count()?;
            pen.close();
            expected = Expected::Command;
            continue;
        }
        expected = Expected::NumberOrCommand;
        let mut command = letter;
        loop {
            text.skip_space();
            let from = text.at;
            let arguments = Arguments::read(&mut text, command)?;
            pen.count()?;
            if !pen.draw(command, &arguments) {
                return Err(PathError::Range {
                    at: text.characters(from),
                });
            }
            // More pairs after a move are lines.
            command = match command {
                b'M' => b'L',
                b'm' => b'l',
                other => other,
            };
            let comma = text.separator();
            if !text.at_number() {
                if comma {
                    return Err(text.unexpected(text.at, Expected::Number));
                }
                break;
            }
        }
    }
}

/// The text and how far it was read. Only ASCII is ever read, so `at` stays between characters.
struct Text<'a> {
    all: &'a str,
    at: usize,
}

impl Text<'_> {
    fn peek(&self) -> Option<u8> {
        self.all.as_bytes().get(self.at).copied()
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\x0c' | b'\r')) {
            self.at += 1;
        }
    }

    /// Space with at most one comma in it; whether there was one.
    fn separator(&mut self) -> bool {
        self.skip_space();
        let comma = self.peek() == Some(b',');
        if comma {
            self.at += 1;
            self.skip_space();
        }
        comma
    }

    fn at_number(&self) -> bool {
        matches!(self.peek(), Some(b'0'..=b'9' | b'+' | b'-' | b'.'))
    }

    fn digits(&mut self) -> bool {
        let from = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at > from
    }

    fn number(&mut self) -> Result<f64, PathError> {
        let from = self.at;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let whole = self.digits();
        // "5." is no number, here as in browsers.
        if self.peek() == Some(b'.') {
            self.at += 1;
            if !self.digits() {
                return Err(self.unexpected(self.at, Expected::Number));
            }
        } else if !whole {
            return Err(self.unexpected(self.at, Expected::Number));
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.digits() {
                return Err(self.unexpected(self.at, Expected::Number));
            }
        }
        let value: f64 = self.all[from..self.at].parse().unwrap_or(f64::NAN);
        if value.is_finite() && value.abs() <= MAX_COORDINATE {
            Ok(value)
        } else {
            Err(PathError::Range {
                at: self.characters(from),
            })
        }
    }

    fn flag(&mut self) -> Result<bool, PathError> {
        let flag = match self.peek() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(self.unexpected(self.at, Expected::Flag)),
        };
        self.at += 1;
        Ok(flag)
    }

    /// The character at byte `at`, counted from 1.
    fn characters(&self, at: usize) -> usize {
        self.all[..at].chars().count() + 1
    }

    fn unexpected(&self, at: usize, expected: Expected) -> PathError {
        PathError::Syntax {
            at: self.characters(at),
            found: self.all[at..].chars().next(),
            expected,
        }
    }
}

/// One set of arguments, as written.
#[derive(Default)]
struct Arguments {
    /// Pairs, or a single coordinate in `x` or `y`.
    points: [Vec2; 3],
    radii: Vec2,
    /// Degrees.
    rotation: f64,
    large: bool,
    sweep: bool,
}

impl Arguments {
    /// Those of `command`, from the first number on.
    fn read(text: &mut Text<'_>, command: u8) -> Result<Self, PathError> {
        let mut read = Self::default();
        let pairs = match command.to_ascii_uppercase() {
            b'H' => {
                read.points[0].x = text.number()?;
                return Ok(read);
            }
            b'V' => {
                read.points[0].y = text.number()?;
                return Ok(read);
            }
            b'A' => {
                read.radii = Self::pair(text)?;
                text.separator();
                read.rotation = text.number()?;
                text.separator();
                read.large = text.flag()?;
                text.separator();
                read.sweep = text.flag()?;
                text.separator();
                1
            }
            b'C' => 3,
            b'S' | b'Q' => 2,
            _ => 1,
        };
        for (index, point) in read.points[..pairs].iter_mut().enumerate() {
            if index > 0 {
                text.separator();
            }
            *point = Self::pair(text)?;
        }
        Ok(read)
    }

    fn pair(text: &mut Text<'_>) -> Result<Vec2, PathError> {
        let x = text.number()?;
        text.separator();
        Ok(Vec2::new(x, text.number()?))
    }
}

/// The last control point, for the curves that mirror it.
#[derive(Clone, Copy, Default)]
enum Control {
    #[default]
    None,
    Cubic(Point),
    Quad(Point),
}

#[derive(Default)]
struct Pen {
    path: BezPath,
    commands: usize,
    at: Point,
    /// Where the subpath began.
    start: Point,
    control: Control,
    /// A subpath was closed: what is drawn next begins a new one at the same point.
    closed: bool,
}

impl Pen {
    fn count(&mut self) -> Result<(), PathError> {
        self.commands += 1;
        if self.commands > MAX_COMMANDS {
            return Err(PathError::Commands);
        }
        Ok(())
    }

    fn close(&mut self) {
        self.path.close_path();
        self.at = self.start;
        self.control = Control::None;
        self.closed = true;
    }

    /// Whether all points are in range. What was drawn is of no use when not.
    #[must_use]
    fn draw(&mut self, command: u8, arguments: &Arguments) -> bool {
        let relative = command.is_ascii_lowercase();
        let from = self.at;
        let origin = if relative { from.to_vec2() } else { Vec2::ZERO };
        let [a, b, c] = arguments.points.map(|p| (origin + p).to_point());
        let letter = command.to_ascii_uppercase();
        let drawn = self.path.elements().len();
        if letter == b'M' {
            self.path.move_to(a);
            (self.at, self.start) = (a, a);
            (self.control, self.closed) = (Control::None, false);
            return near(a);
        }
        if std::mem::take(&mut self.closed) {
            self.path.move_to(from);
        }
        let mirrored = |control: Point| from + (from - control);
        let mut control = Control::None;
        self.at = match letter {
            b'H' => Point::new(a.x, from.y),
            b'V' => Point::new(from.x, a.y),
            b'S' | b'Q' => b,
            b'C' => c,
            _ => a,
        };
        match letter {
            b'C' => {
                self.path.curve_to(a, b, c);
                control = Control::Cubic(b);
            }
            b'S' => {
                let first = match self.control {
                    Control::Cubic(last) => mirrored(last),
                    _ => from,
                };
                self.path.curve_to(first, a, b);
                control = Control::Cubic(a);
            }
            b'Q' => {
                self.path.quad_to(a, b);
                control = Control::Quad(a);
            }
            b'T' => {
                let first = match self.control {
                    Control::Quad(last) => mirrored(last),
                    _ => from,
                };
                self.path.quad_to(first, a);
                control = Control::Quad(first);
            }
            b'A' => self.arc(from, a, arguments),
            _ => self.path.line_to(self.at),
        }
        self.control = control;
        let new = &self.path.elements()[drawn..];
        new.iter().flat_map(points).all(near)
    }

    /// An arc as `from_svg` converts it. On a circle of 400 px it is off by 0.04 px at most.
    fn arc(&mut self, from: Point, to: Point, arguments: &Arguments) {
        const TOLERANCE: f64 = 0.1;
        /// Closer ends have no direction that the conversion could rely on.
        const APART: f64 = 1e-9;
        let arc = SvgArc {
            from,
            to,
            radii: arguments.radii,
            x_rotation: arguments.rotation.to_radians(),
            large_arc: arguments.large,
            sweep: arguments.sweep,
        };
        let arc = ((to - from).hypot() > APART).then_some(arc);
        let Some(arc) = arc.and_then(|arc| Arc::from_svg_arc(&arc)) else {
            self.path.line_to(to);
            return;
        };
        let first = self.path.elements().len();
        arc.to_cubic_beziers(TOLERANCE, |a, b, c| self.path.curve_to(a, b, c));
        // It ends exactly where the text says: the rest would be a segment of its own.
        match self.path.elements_mut()[first..].last_mut() {
            Some(PathEl::CurveTo(_, _, end)) => *end = to,
            _ => self.path.line_to(to),
        }
    }
}

fn near(p: Point) -> bool {
    p.x.abs() <= MAX_COORDINATE && p.y.abs() <= MAX_COORDINATE
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
