//! `clip-path`, where it cuts nothing off.
//!
//! A vector cannot cut, not even at its view box: ink outside of it is painted. But drawing programs
//! put a clip as large as the picture around everything. That one is left out when all ink inside,
//! strokes with their width included, lies in its rectangle; any other is refused.
use super::super::reach::{Reach, Side};
use super::super::{shapes, Shape};
use super::style::{place, Element, Style};
use super::{content, is_silent, name};
use fagent_vector::kurbo::{Affine, BezPath, PathEl, Point, Vec2};
use fagent_vector::{scan, ViewBox};
use roxmltree::{Document, Node, NodeId};
use std::{collections::HashMap, ops::Range};

/// How far ink may go over the edge, in longest sides of the view box: files round their numbers. At
/// 24 px that is 0.024 px, or 6 of 255 levels on a pixel at the edge. A comparison with the picture
/// of the file counts more than 8.
const OVER: f64 = 1e-3;
/// Segments beside an edge that are looked at closely, for a whole file: as many as a vector has
/// commands.
const MAX_LOOKS: usize = 4096;

const CUT: &str = "a vector cannot cut, and shapes inside reach over the edge of this one; cut \
                   the shapes themselves, or import a PNG instead";
const TOO_MUCH: &str = "too much inside is near its edge to see that it cuts nothing off; remove \
                        it if it does not";

/// An element with a `clip-path`.
pub(super) struct Clip<'a> {
    node: Node<'a, 'a>,
    /// `url(#…)`, or something else that is refused.
    value: &'a str,
    /// From the units of the element, its own transform included, to those of the drawing.
    transform: Affine,
    /// The shapes inside: neighbors, as they are painted in the order of the file.
    shapes: Range<usize>,
}

impl<'a> Clip<'a> {
    pub fn new(node: Node<'a, 'a>, style: &Style<'a>, shapes: Range<usize>) -> Option<Self> {
        Some(Self {
            node,
            value: style.clip?,
            transform: style.transform,
            shapes,
        })
    }

    fn unfit(&self, how: &str) -> String {
        let place = place(&self.node);
        format!("clip-path on {place} is not supported: {how}")
    }
}

/// Refuses every clip but a rectangle that cuts nothing off. The error names the first element with
/// another one.
pub(super) fn check(mut clips: Vec<Clip>, shapes: &[Shape], view: &ViewBox) -> Result<(), String> {
    let Some(first) = clips.first() else {
        return Ok(());
    };
    let mut definitions = Definitions::of(first.node.document());
    clips.sort_by_key(|clip| clip.node.range().start);
    let mut inks: Vec<Option<Reach>> = shapes.iter().map(|_| None).collect();
    let mut looks = MAX_LOOKS;
    for clip in &clips {
        let rectangle = clip.transform * definitions.rectangle(clip)?;
        let inside = clip.shapes.clone();
        if inside.is_empty() {
            continue;
        }
        let sides = sides(rectangle, OVER * view.longest()).ok_or_else(|| clip.unfit(CUT))?;
        for (ink, shape) in inks[inside.clone()].iter_mut().zip(&shapes[inside]) {
            let ink = match ink {
                Some(ink) => ink,
                None => ink.insert(Reach::new(shape)?),
            };
            for side in &sides {
                match ink.is_within(side, &mut looks) {
                    Some(true) => {}
                    Some(false) => return Err(clip.unfit(CUT)),
                    None => return Err(clip.unfit(TOO_MUCH)),
                }
            }
        }
    }
    Ok(())
}

/// The sides of what `rectangle` makes of the unit square, `over` further out. Turned and skewed ones
/// are as exact as others. `None` when nothing is left of it.
fn sides(rectangle: Affine, over: f64) -> Option<[Side; 4]> {
    let [a, b, c, d, e, f] = rectangle.as_coeffs();
    let (corner, across, down) = (Vec2::new(e, f), Vec2::new(a, b), Vec2::new(c, d));
    let pair = |along: Vec2, other: Vec2| {
        let out = other.turn_90().normalize();
        let out = if out.dot(along) < 0.0 { -out } else { out };
        let side = |to: Vec2, corner: Vec2| Side {
            to,
            most: corner.dot(to) + over,
        };
        [side(out, corner + along), side(-out, corner)]
    };
    let ([right, left], [bottom, top]) = (pair(across, down), pair(down, across));
    let sides = [right, left, bottom, top];
    let is_known = |side: &Side| side.to.is_finite() && side.most.is_finite();
    (across.cross(down) != 0.0 && sides.iter().all(is_known)).then_some(sides)
}

/// What a `clip-path` can name, each read once.
struct Definitions<'a> {
    /// The first element with an id has it, as in browsers.
    named: HashMap<&'a str, Node<'a, 'a>>,
    /// See [`Definitions::rectangle`].
    rectangles: HashMap<NodeId, Affine>,
    /// Whether an element shows what is in it.
    visible: HashMap<NodeId, bool>,
}

impl<'a> Definitions<'a> {
    fn of(document: &'a Document<'a>) -> Self {
        let mut named = HashMap::new();
        for node in document.descendants() {
            if let Some(id) = node.attribute("id") {
                named.entry(id).or_insert(node);
            }
        }
        Self {
            named,
            rectangles: HashMap::new(),
            visible: HashMap::new(),
        }
    }

    /// What makes the unit square the rectangle that `clip` names, in the units of its element.
    fn rectangle(&mut self, clip: &Clip<'a>) -> Result<Affine, String> {
        let node = id(clip.value).and_then(|id| self.named.get(id).copied());
        let Some(node) = node.filter(|node| name(node) == Some("clipPath")) else {
            let value = shapes::quoted(clip.value);
            return Err(format!(
                "clip-path={value} on {} is not supported: it takes url(#…) with the id of a \
                 <clipPath> in the file",
                place(&clip.node)
            ));
        };
        if let Some(known) = self.rectangles.get(&node.id()) {
            return Ok(*known);
        }
        let rectangle = self.read(node)?.ok_or_else(|| {
            clip.unfit(&format!(
                "a vector takes only one plain rectangle that cuts nothing off, and {} is \
                 something else; remove it, or import a PNG instead",
                place(&node)
            ))
        })?;
        self.rectangles.insert(node.id(), rectangle);
        Ok(rectangle)
    }

    /// `None` when the `clipPath` is no rectangle.
    fn read(&mut self, node: Node<'a, 'a>) -> Result<Option<Affine>, String> {
        let is_drawn = |node: &Node| node.is_element() && !is_silent(node);
        let mut children = node.children().filter(is_drawn);
        let (Some(child), None) = (children.next(), children.next()) else {
            return Ok(None);
        };
        let kind = match name(&child) {
            Some(kind @ ("rect" | "path" | "polygon")) if content(&child).is_none() => kind,
            _ => return Ok(None),
        };
        let (clip, shape) = (Element::new(node)?, Element::new(child)?);
        // The other unit is the box of the element that is clipped.
        let units = clip.attribute("clipPathUnits");
        let is_hidden = shape.is_dropped() || !self.is_visible(child)?;
        if is_hidden || units.is_some_and(|units| units != "userSpaceOnUse") {
            return Ok(None);
        }
        let mut transform = Affine::IDENTITY;
        for element in [&clip, &shape] {
            element.check()?;
            if element.clip_path().is_some() {
                return Ok(None);
            }
            transform *= element.transform()?;
        }
        let here = |error: String| format!("{}: {error}", place(&child));
        let d = shapes::path_data(kind, |name| shape.geometry(name)).map_err(here)?;
        let Some(d) = d else { return Ok(None) };
        let path = scan(&d).map_err(|error| here(error.to_string()))?.outline;
        Ok(rectangle(&path).map(|rectangle| transform * rectangle))
    }

    /// By the nearest element that says it, `node` or one around it: a clip inherits that from where
    /// it stands, and a hidden one shows nothing.
    fn is_visible(&mut self, node: Node<'a, 'a>) -> Result<bool, String> {
        let mut silent = Vec::new();
        let mut is_visible = true;
        for around in node.ancestors().filter(Node::is_element) {
            if let Some(known) = self.visible.get(&around.id()) {
                is_visible = *known;
                break;
            }
            silent.push(around.id());
            if let Some(visibility) = Element::new(around)?.given("visibility") {
                is_visible = visibility.eq_ignore_ascii_case("visible");
                break;
            }
        }
        let known = silent.into_iter().map(|id| (id, is_visible));
        self.visible.extend(known);
        Ok(is_visible)
    }
}

/// The id in `url(#id)`, with or without quotes.
fn id(value: &str) -> Option<&str> {
    let (function, rest) = value.split_once('(')?;
    let url = rest.strip_suffix(')')?.trim();
    let quoted = |quote: char| url.strip_prefix(quote)?.strip_suffix(quote);
    let url = quoted('"').or_else(|| quoted('\'')).unwrap_or(url);
    // CSS and URLs write some characters otherwise than an id has them.
    let is_plain = |c: char| !c.is_whitespace() && !"%\\()'\"".contains(c);
    let id = url.strip_prefix('#')?;
    (function.eq_ignore_ascii_case("url") && id.chars().all(is_plain)).then_some(id)
}

/// What makes the unit square the rectangle that `path` is; `None` when it is anything else.
fn rectangle(path: &BezPath) -> Option<Affine> {
    /// Relative commands add up with an error of the machine.
    const NOISE: f64 = 1e-6;
    let (first, rest) = path.elements().split_first()?;
    let rest = match rest {
        [lines @ .., PathEl::ClosePath] => lines,
        lines => lines,
    };
    let mut corners = vec![first.end_point()?];
    for element in rest {
        let PathEl::LineTo(corner) = element else {
            return None;
        };
        corners.push(*corner);
    }
    let is_near = |a: Point, b: Point| (a - b).hypot() <= NOISE;
    // Many files also write the line that closes it.
    if corners.len() > 1 && is_near(corners[0], *corners.last()?) {
        corners.pop();
    }
    let &[a, b, c, d] = &corners[..] else {
        return None;
    };
    let (across, down) = (b - a, d - a);
    let (width, height) = (across.hypot(), down.hypot());
    let is_square = across.dot(down).abs() <= NOISE * width * height && is_near(c, b + down);
    let has_size = width > NOISE && height > NOISE;
    (is_square && has_size).then(|| Affine::new([across.x, across.y, down.x, down.y, a.x, a.y]))
}

#[cfg(test)]
#[path = "clip_tests.rs"]
mod tests;
