//! Shapes and transforms as path data.
//!
//! An error says what is wrong without its place: `markup` knows element and line.
use fagent_vector::kurbo::{segments, Affine, Arc, PathEl, PathSeg, Point, SvgArc, Vec2};
use fagent_vector::scan;

/// The only one of a vector, and the default of SVG.
pub(super) const MITER_LIMIT: f64 = 4.0;

/// The path data of the shape `element`, before its transform. `None` when it has no size or no
/// points, which draws nothing. Path data is not checked here; what the other shapes give is valid
/// but for its range.
pub(super) fn path_data<'a>(
    element: &str,
    attribute: impl Fn(&str) -> Option<&'a str>,
) -> Result<Option<String>, String> {
    let given = |name: &str| match attribute(name) {
        None | Some("auto") => Ok(None),
        Some(text) => length(text).map(Some).ok_or_else(|| {
            let text = quoted(text);
            format!("{name}={text} is not supported: write a number without a unit")
        }),
    };
    let number = |name: &str| Ok::<f64, String>(given(name)?.unwrap_or(0.0));
    let radii = |x: &str, y: &str| {
        // As in browsers: one that is missing or negative is like the other.
        let [x, y] = [given(x)?, given(y)?].map(|r| r.filter(|r| *r >= 0.0));
        Ok::<_, String>((x.or(y).unwrap_or(0.0), y.or(x).unwrap_or(0.0)))
    };
    Ok(match element {
        "path" => attribute("d").map(spaced).filter(|d| !d.is_empty()),
        "line" => Some(drawn(&[
            ('M', &[number("x1")?, number("y1")?]),
            ('L', &[number("x2")?, number("y2")?]),
        ])),
        "polyline" | "polygon" => {
            let points = attribute("points").map(spaced).unwrap_or_default();
            if points.is_empty() {
                return Ok(None);
            }
            // Pairs after a move are lines.
            let is_number = |b: u8| b.is_ascii_digit() || b" ,.+-eE".contains(&b);
            let d = format!("M{points}");
            if !points.bytes().all(is_number) || scan(&d).is_err() {
                let points = quoted(&points);
                return Err(format!(
                    "points={points} is invalid: it takes pairs of numbers"
                ));
            }
            Some(d + if element == "polygon" { "z" } else { "" })
        }
        "rect" => {
            let (x, y) = (number("x")?, number("y")?);
            let (width, height) = (number("width")?, number("height")?);
            let (rx, ry) = radii("rx", "ry")?;
            (width > 0.0 && height > 0.0).then(|| rect([x, y, width, height], rx, ry))
        }
        "circle" => ellipse(number("cx")?, number("cy")?, number("r")?, number("r")?),
        _ => {
            let (rx, ry) = radii("rx", "ry")?;
            ellipse(number("cx")?, number("cy")?, rx, ry)
        }
    })
}

fn rect([x, y, width, height]: [f64; 4], rx: f64, ry: f64) -> String {
    let (rx, ry) = (rx.min(width / 2.0), ry.min(height / 2.0));
    if rx == 0.0 || ry == 0.0 {
        return drawn(&[
            ('M', &[x, y]),
            ('h', &[width]),
            ('v', &[height]),
            ('H', &[x]),
            ('z', &[]),
        ]);
    }
    let corner = |x: f64, y: f64| [rx, ry, 0.0, 0.0, 1.0, x, y];
    let (across, down) = (width - 2.0 * rx, height - 2.0 * ry);
    drawn(&[
        ('M', &[x + rx, y]),
        ('h', &[across]),
        ('a', &corner(rx, ry)),
        ('v', &[down]),
        ('a', &corner(-rx, ry)),
        ('h', &[-across]),
        ('a', &corner(-rx, -ry)),
        ('v', &[-down]),
        ('a', &corner(rx, -ry)),
        ('z', &[]),
    ])
}

/// Begins on the right and goes down, as the standard has it: a dash shows where.
fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Option<String> {
    let half = |x: f64| [rx, ry, 0.0, 0.0, 1.0, x, 0.0];
    (rx > 0.0 && ry > 0.0).then(|| {
        drawn(&[
            ('M', &[cx + rx, cy]),
            ('a', &half(-2.0 * rx)),
            ('a', &half(2.0 * rx)),
            ('z', &[]),
        ])
    })
}

/// These commands as text, without lines that have no length.
fn drawn(commands: &[(char, &[f64])]) -> String {
    /// Takes off what adding two numbers leaves behind the digits that were written. A coarser one
    /// would show: half a circle whose ends are too close by `e` is off by the root of `e`.
    const DECIMALS: i32 = 9;
    let mut pen = Writer::default();
    for (letter, numbers) in commands {
        if matches!(letter, 'h' | 'v') && rounded(numbers[0], DECIMALS) == 0.0 {
            continue;
        }
        pen.command(*letter as u8);
        for number in *numbers {
            pen.number(rounded(*number, DECIMALS));
        }
    }
    pen.out
}

/// A `transform` list; `None` when it is not one. Lengths may have `px` and angles `deg`, as CSS
/// writes them.
pub(super) fn transform(list: &str) -> Option<Affine> {
    let mut all = Affine::IDENTITY;
    let separator = |c: char| c == ',' || c.is_ascii_whitespace();
    let mut rest = list.trim_matches(separator);
    if rest == "none" {
        return Some(all);
    }
    while !rest.is_empty() {
        let (name, after) = rest.split_once('(')?;
        let (arguments, after) = after.split_once(')')?;
        let name = name.trim_end();
        let unit = match name {
            "translate" => "px",
            "rotate" | "skewX" | "skewY" => "deg",
            _ => "",
        };
        all *= match (name, numbers(arguments, unit)?.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => Affine::new([a, b, c, d, e, f]),
            ("translate", &[x]) => Affine::translate((x, 0.0)),
            ("translate", &[x, y]) => Affine::translate((x, y)),
            ("scale", &[both]) => Affine::scale(both),
            ("scale", &[x, y]) => Affine::scale_non_uniform(x, y),
            ("rotate", &[angle]) => Affine::rotate(angle.to_radians()),
            ("rotate", &[angle, x, y]) => {
                Affine::rotate_about(angle.to_radians(), Point::new(x, y))
            }
            ("skewX", &[angle]) => Affine::skew(angle.to_radians().tan(), 0.0),
            ("skewY", &[angle]) => Affine::skew(0.0, angle.to_radians().tan()),
            _ => return None,
        };
        rest = after.trim_start_matches(separator);
    }
    all.is_finite().then_some(all)
}

/// Finite numbers with space, a comma or a sign between them, each with `unit` or without.
pub(super) fn numbers(text: &str, unit: &str) -> Option<Vec<f64>> {
    let mut numbers = Vec::new();
    let mut rest = text.trim_ascii();
    while !rest.is_empty() {
        let (number, after) = rest.split_at(number_end(rest)?);
        numbers.push(number.parse().ok().filter(|v: &f64| v.is_finite())?);
        let after = after.strip_prefix(unit).unwrap_or(after).trim_ascii_start();
        rest = match after.strip_prefix(',') {
            // Something has to follow it.
            Some(next) => Some(next.trim_ascii_start()).filter(|next| !next.is_empty())?,
            None => after,
        };
    }
    Some(numbers)
}

/// One number, in `px` or without a unit.
pub(super) fn length(text: &str) -> Option<f64> {
    match numbers(text, "px")?.as_slice() {
        &[length] => Some(length),
        _ => None,
    }
}

/// Where the number ends that `text` begins with, by the grammar of path data.
fn number_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        let digits = bytes.get(from..)?.iter().take_while(|b| b.is_ascii_digit());
        Some(from + digits.count()).filter(|end| *end > from)
    };
    let sign = |at: usize| usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
    let start = sign(0);
    let whole = digits(start);
    let end = match bytes.get(whole.unwrap_or(start)) {
        Some(b'.') => digits(whole.unwrap_or(start) + 1)?,
        _ => whole?,
    };
    match bytes.get(end) {
        // "2em" is 2 with a unit, not half an exponent.
        Some(b'e' | b'E') => Some(digits(end + 1 + sign(end + 1)).unwrap_or(end)),
        _ => Some(end),
    }
}

/// Decimals that are at least as fine as 1/10,000 of `longest`, the longest side of the view box.
pub(super) fn decimals(longest: f64) -> i32 {
    (10_000.0 / longest).log10().ceil().clamp(0.0, 12.0) as i32
}

pub(super) fn rounded(value: f64, decimals: i32) -> f64 {
    let scale = 10_f64.powi(decimals);
    // Without a negative 0.
    (value * scale).round() / scale + 0.0
}

/// `d`, which `scan` took, with `by` applied, beginning with an absolute `M`. Coordinates that `by`
/// changes have `decimals`; everything else stays as it is written.
pub(super) fn placed(d: &str, by: Affine, decimals: i32) -> String {
    let [a, b, c, e, ..] = by.as_coeffs();
    let still = by == Affine::IDENTITY;
    let shifts = [a, b, c, e] == [1.0, 0.0, 0.0, 1.0];
    let mut pen = Writer {
        out: String::with_capacity(d.len()),
        ..Writer::default()
    };
    let (mut at, mut start) = (Point::ZERO, Point::ZERO);
    // Whether the command before is an arc that is now written as curves.
    let mut bent = false;
    for command in Commands::new(d) {
        let first = pen.out.is_empty();
        let letter = command.letter.to_ascii_uppercase();
        let relative = command.letter != letter && !first;
        let from = at;
        let base = if relative { from.to_vec2() } else { Vec2::ZERO };
        let n = command.numbers;
        let point = |i: usize| (base + Vec2::new(n[i], n[i + 1])).to_point();
        at = match letter {
            b'H' => Point::new(base.x + n[0], from.y),
            b'V' => Point::new(from.x, base.y + n[0]),
            b'Z' => start,
            b'A' => point(5),
            b'C' => point(4),
            b'S' | b'Q' => point(2),
            _ => point(0),
        };
        if letter == b'M' {
            start = at;
        }
        let after_bent = std::mem::take(&mut bent);
        if still && first {
            pen.command(b'M');
            pen.out.push_str(&command.written[1..]);
            continue;
        }
        // The mirrored control point is that of the arc's last curve, which has none in `d`.
        let mirrors = after_bent && letter == b'S';
        if still || letter == b'Z' || relative && shifts && !mirrors {
            pen.copy(&command);
            continue;
        }
        let mut write = |letter: u8, points: &[Point]| {
            pen.command(letter);
            for point in points {
                let point = by * *point;
                pen.number(rounded(point.x, decimals));
                pen.number(rounded(point.y, decimals));
            }
        };
        match letter {
            b'H' if b == 0.0 => {
                pen.command(b'H');
                pen.number(rounded((by * at).x, decimals));
            }
            b'V' if c == 0.0 => {
                pen.command(b'V');
                pen.number(rounded((by * at).y, decimals));
            }
            b'H' | b'V' => write(b'L', &[at]),
            b'S' if mirrors => write(b'C', &[from, point(0), at]),
            b'C' => write(b'C', &[point(0), point(2), at]),
            b'S' | b'Q' => write(letter, &[point(0), at]),
            b'A' => match arc(from, at, &n) {
                // Rounded ends would move the center of half a circle by far more than that.
                Some(arc) => {
                    arc.to_cubic_beziers(ARC_TOLERANCE, |a, b, c| write(b'C', &[a, b, c]));
                    bent = true;
                }
                None => write(b'L', &[at]),
            },
            _ => write(letter, &[at]),
        }
    }
    pen.out
}

/// That of `fagent_vector::scan`, so that an arc is drawn alike with and without a transform.
const ARC_TOLERANCE: f64 = 0.1;

/// The arc with the arguments `n`; `None` for one that is a line.
fn arc(from: Point, to: Point, n: &[f64; 7]) -> Option<Arc> {
    /// Closer ends have no direction, as in `scan`.
    const APART: f64 = 1e-9;
    let arc = SvgArc {
        from,
        to,
        radii: Vec2::new(n[0], n[1]),
        x_rotation: n[2].to_radians(),
        large_arc: n[3] != 0.0,
        sweep: n[4] != 0.0,
    };
    ((to - from).hypot() > APART).then(|| Arc::from_svg_arc(&arc))?
}

/// Path data as it is written, with as few characters as the grammar allows.
#[derive(Default)]
struct Writer {
    out: String,
    /// The command that numbers without a letter would be now.
    implied: u8,
}

impl Writer {
    fn command(&mut self, letter: u8) {
        if letter != self.implied {
            self.out.push(letter as char);
        }
        self.implied = next_letter(letter);
    }

    fn number(&mut self, value: f64) {
        let text = value.to_string();
        if !text.starts_with('-') && self.out.ends_with(|c: char| c.is_ascii_digit()) {
            self.out.push(' ');
        }
        self.out.push_str(&text);
    }

    /// As in the source, but for a letter where it is no longer implied.
    fn copy(&mut self, command: &Command) {
        let mut written = command.written;
        if !command.has_letter && command.letter != self.implied {
            self.out.push(command.letter as char);
            written = written.trim_start_matches([' ', ',']);
        }
        self.out.push_str(written);
        self.implied = next_letter(command.letter);
    }
}

/// The command that numbers after one with `letter` are.
fn next_letter(letter: u8) -> u8 {
    match letter {
        b'M' => b'L',
        b'm' => b'l',
        b'Z' | b'z' => 0,
        other => other,
    }
}

/// One set of arguments with the command they belong to.
struct Command<'a> {
    letter: u8,
    /// Whether the letter is there, or that of the command before counts.
    has_letter: bool,
    /// With letter and what separates it from the command before.
    written: &'a str,
    numbers: [f64; 7],
}

/// The commands of path data that `scan` took and [`spaced`] cleaned; it ends at anything else.
struct Commands<'a> {
    rest: &'a str,
    letter: u8,
}

impl<'a> Commands<'a> {
    fn new(d: &'a str) -> Self {
        Self { rest: d, letter: 0 }
    }
}

impl<'a> Iterator for Commands<'a> {
    type Item = Command<'a>;

    fn next(&mut self) -> Option<Command<'a>> {
        let skipped = |text: &'a str| text.trim_start_matches([' ', ',']);
        let mut text = skipped(self.rest);
        let first = *text.as_bytes().first()?;
        let has_letter = first.is_ascii_alphabetic();
        self.letter = if has_letter {
            text = &text[1..];
            first
        } else {
            next_letter(self.letter)
        };
        let letter = self.letter.to_ascii_uppercase();
        let count = match letter {
            b'Z' => 0,
            b'H' | b'V' => 1,
            b'M' | b'L' | b'T' => 2,
            b'S' | b'Q' => 4,
            b'C' => 6,
            b'A' => 7,
            _ => return None,
        };
        let mut numbers = [0.0; 7];
        for (index, number) in numbers[..count].iter_mut().enumerate() {
            text = skipped(text);
            // Flags need nothing between them and what follows.
            let is_flag = letter == b'A' && matches!(index, 3 | 4);
            let end = if is_flag { 1 } else { number_end(text)? };
            *number = text.get(..end)?.parse().ok()?;
            text = &text[end..];
        }
        let written = &self.rest[..self.rest.len() - text.len()];
        self.rest = text;
        Some(Command {
            letter: self.letter,
            has_letter,
            written,
            numbers,
        })
    }
}

/// By how much `by` makes everything larger; `None` when that depends on the direction.
pub(super) fn even_scale(by: Affine) -> Option<f64> {
    /// Matrices in files are rounded.
    const NOISE: f64 = 1e-3;
    let [a, b, c, d, ..] = by.as_coeffs();
    let scale = by.determinant().abs().sqrt();
    let is_near = |x: f64, y: f64| (x - y).abs() <= NOISE * scale;
    let is_even = is_near(a, d) && is_near(b, -c) || is_near(a, -d) && is_near(b, c);
    is_even.then_some(scale)
}

/// Whether anything of `subpath` is further than `least` from one straight line.
pub(super) fn has_area(subpath: &[PathEl], least: f64) -> bool {
    let curves = segments(subpath.iter().copied()).map(|segment| segment.to_cubic());
    let points: Vec<_> = curves.flat_map(|c| [c.p0, c.p1, c.p2, c.p3]).collect();
    let Some(first) = points.first() else {
        return false;
    };
    let away = points.iter().map(|point| *point - *first);
    let Some(furthest) = away.max_by(|a, b| a.hypot2().total_cmp(&b.hypot2())) else {
        return false;
    };
    let length = furthest.hypot();
    let off = |point: Vec2| (furthest.cross(point) / length).abs() > least;
    length > 0.0 && points.iter().any(|point| off(*point - *first))
}

/// Whether a corner of `subpath` is pointed with a miter limit of `limit` and cut off with that of a
/// vector, or the other way round.
pub(super) fn is_cut_elsewhere(subpath: &[PathEl], limit: f64) -> bool {
    if limit == MITER_LIMIT {
        return false;
    }
    let directions: Vec<[Vec2; 2]> = segments(subpath.iter().copied())
        .filter_map(directions)
        .collect();
    let is_closed = matches!(subpath.last(), Some(PathEl::ClosePath));
    let next = directions.iter().skip(1);
    let next = next.chain(directions.first().filter(|_| is_closed));
    directions.iter().zip(next).any(|([_, end], [start, _])| {
        // The square of the length of the miter in widths. A corner that turns back has none.
        let miter = 2.0 / (1.0 + end.dot(*start)).max(1e-12);
        (miter <= limit * limit) != (miter <= MITER_LIMIT * MITER_LIMIT)
    })
}

/// Where a segment begins and ends to go, one long; `None` for one without a length.
pub(super) fn directions(segment: PathSeg) -> Option<[Vec2; 2]> {
    let c = segment.to_cubic();
    let away = |from: Vec2, to: [Vec2; 3]| {
        let mut all = to.into_iter().map(|to| to - from);
        all.find(|way| way.hypot2() > 1e-12).map(Vec2::normalize)
    };
    let [a, b, c, d] = [c.p0, c.p1, c.p2, c.p3].map(|point| point.to_vec2());
    Some([away(a, [b, c, d])?, -away(d, [c, b, a])?])
}

/// `text` with one space wherever it has any: files break long path data into lines.
fn spaced(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// The start of `text` in quotes, for a message.
pub(super) fn quoted(text: &str) -> String {
    let start = clipped(text);
    let more = if start.len() < text.len() { "…" } else { "" };
    format!("\"{}{more}\"", start.escape_debug())
}

/// What a message quotes of `text` at most; no message quotes more than two.
pub(super) fn clipped(text: &str) -> &str {
    const QUOTED: usize = 20;
    match text.char_indices().nth(QUOTED) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

#[cfg(test)]
#[path = "shapes_tests.rs"]
mod tests;
