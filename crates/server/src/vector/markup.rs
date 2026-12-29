//! The elements of an SVG file and the attributes they inherit.
//!
//! Whatever would change the picture and has no place in a [`Drawing`] is refused with its element
//! and line, so that a file never becomes another picture without a word.
mod clip;
mod limits;
mod opacity;
mod style;

use super::{shapes, Drawing, Ink, Shape, Stroke};
use clip::Clip;
use fagent_layout::Dash;
use fagent_vector::kurbo::{Affine, PathEl};
use fagent_vector::{limits::MAX_COORDINATE, scan, PathError, ViewBox};
use limits::{check, line, malformed};
use opacity::Fade;
use roxmltree::{Children, Document, Node};
use style::{place, Element, Style, UNSUPPORTED};

const SVG: &str = "http://www.w3.org/2000/svg";
const XHTML: &str = "http://www.w3.org/1999/xhtml";

/// Reads `markup` into what it paints.
pub(super) fn read(markup: &str) -> Result<Drawing, String> {
    let markup = &*check(markup)?;
    let document = Document::parse(markup).map_err(malformed)?;
    let sheet = |node: &Node| node.pi().is_some_and(|pi| pi.target == "xml-stylesheet");
    if let Some(sheet) = document.root().children().find(sheet) {
        let line = line(markup, sheet.range().start);
        return Err(format!("<?xml-stylesheet?> on line {line} {UNSUPPORTED}"));
    }
    let root = document.root_element();
    if name(&root) != Some("svg") {
        return Err(format!(
            "{} is no SVG: write <svg xmlns=\"{SVG}\" viewBox=\"0 0 24 24\">…</svg>",
            place(&root)
        ));
    }
    if let Some(node) = document.descendants().find(acts_from_anywhere) {
        return Err(format!("{} {UNSUPPORTED}", place(&node)));
    }
    let root = Element::new(root)?;
    let (view, size) = view(&root)?;
    let Painted {
        mut shapes,
        fades,
        clips,
    } = painted(&root, &view)?;
    if shapes.is_empty() {
        return Err(format!("{} paints nothing", place(&root.node)));
    }
    clip::check(clips, &shapes, &view)?;
    let opacity = opacity::apply(fades, &mut shapes)?;
    Ok(Drawing {
        view_box: [view.x, view.y, view.width, view.height],
        size,
        opacity,
        shapes,
    })
}

/// The name of an element of SVG, with or without a prefix. Markup in a page may leave the namespace
/// out.
fn name<'a>(node: &Node<'a, '_>) -> Option<&'a str> {
    let name = node.tag_name();
    matches!(name.namespace(), None | Some(SVG)).then(|| name.name())
}

/// Whether browsers leave out `node` and all that is in it: programs keep notes for themselves in
/// elements of their own namespaces. HTML is no note, and `xmlns=""` no namespace: a page draws what a
/// file with it does not.
fn is_foreign(node: &Node) -> bool {
    let other = node.tag_name().namespace();
    other.is_some_and(|other| !["", SVG, XHTML].contains(&other))
}

/// Whether `node` changes other elements, wherever it stands: also in one that is not drawn.
fn acts_from_anywhere(node: &Node) -> bool {
    let name = node.tag_name();
    match name.namespace() {
        None | Some("" | SVG) => matches!(
            name.name(),
            "style" | "script" | "set" | "animate" | "animateMotion" | "animateTransform"
        ),
        Some(XHTML) => matches!(name.name(), "style" | "link" | "script"),
        Some(_) => false,
    }
}

fn view(root: &Element) -> Result<(ViewBox, Option<[f64; 2]>), String> {
    let side = |name| {
        let length = root.property(name).and_then(shapes::length);
        length.filter(|length| *length > 0.0 && *length <= MAX_COORDINATE)
    };
    let size = side("width").zip(side("height")).map(|(w, h)| [w, h]);
    let view = match (root.attribute("viewBox"), size) {
        (Some(text), _) => shapes::numbers(text, "")
            .filter(|numbers| numbers.len() == 4)
            .and_then(|numbers| ViewBox::new(&numbers))
            .ok_or_else(|| {
                let rule = "it takes x, y, width and height, the last two greater than 0";
                root.invalid("viewBox", text, rule)
            })?,
        (None, Some(size)) => ViewBox::new(&size).ok_or_else(|| no_view_box(root))?,
        (None, None) => return Err(no_view_box(root)),
    };
    if let Some([width, height]) = size {
        let stretch = (width / view.width) / (height / view.height);
        if (stretch - 1.0).abs() > 1e-3 && !is_centered(root) {
            let how =
                "a vector is drawn whole and in the middle of its size; give the <svg> a size \
                       in the ratio of its viewBox";
            return Err(root.unfit("preserveAspectRatio", how));
        }
    }
    Ok((view, size))
}

/// Whether the view box is shown whole in the middle of a size in another ratio.
fn is_centered(root: &Element) -> bool {
    let ratio = root.attribute("preserveAspectRatio").unwrap_or_default();
    let words: Vec<&str> = ratio.split_ascii_whitespace().collect();
    matches!(words[..], [] | ["xMidYMid"] | ["xMidYMid", "meet"])
}

fn no_view_box(root: &Element) -> String {
    let place = place(&root.node);
    format!("{place} needs a viewBox, or width and height as numbers")
}

/// An element whose children are being read.
struct Open<'a> {
    node: Node<'a, 'a>,
    children: Children<'a, 'a>,
    style: Style<'a>,
    /// How many shapes there were before it.
    from: usize,
}

/// What is inside an `<svg>`.
#[derive(Default)]
struct Painted<'a> {
    /// Bottom first.
    shapes: Vec<Shape>,
    /// The elements whose opacity is still to be applied.
    fades: Vec<Fade<'a>>,
    /// Those whose clip is still to be checked.
    clips: Vec<Clip<'a>>,
}

impl<'a> Painted<'a> {
    /// Takes note of what `node` does to the shapes inside, which are those `from` there on.
    fn close(&mut self, node: Node<'a, 'a>, style: &Style<'a>, from: usize) {
        let inside = from..self.shapes.len();
        self.clips.extend(Clip::new(node, style, inside.clone()));
        self.fades.extend(Fade::new(node, style.opacity, inside));
    }
}

/// Reads all that is inside `root`.
fn painted<'a>(root: &Element<'a>, view: &ViewBox) -> Result<Painted<'a>, String> {
    let mut painted = Painted::default();
    let style = Style::default().with(root)?;
    if style.clip.is_some() {
        return Err(root.unsupported("clip-path"));
    }
    if style.transform != Affine::IDENTITY {
        // It turns the box of the file around its center, not what is in it.
        return Err(root.unfit("transform", "put it on a <g> around the shapes"));
    }
    if root.is_dropped() {
        return Ok(painted);
    }
    let enter = |node: Node<'a, 'a>, style, from| Open {
        node,
        children: node.children(),
        style,
        from,
    };
    let mut open = vec![enter(root.node, style, 0)];
    while let Some(group) = open.last_mut() {
        let Some(node) = group.children.next() else {
            painted.close(group.node, &group.style, group.from);
            open.pop();
            continue;
        };
        match name(&node).unwrap_or_default() {
            _ if !node.is_element() || is_silent(&node) => {}
            "defs" => {
                if let Some(definition) = content(&node) {
                    // A gradient is wrong anywhere; a path is wrong because it is here.
                    let is_known = name(&definition).is_some_and(is_drawn);
                    let inside = if is_known { " in <defs>" } else { "" };
                    return Err(format!("{}{inside} {UNSUPPORTED}", place(&definition)));
                }
            }
            known if is_drawn(known) => {
                let element = Element::new(node)?;
                if element.is_dropped() {
                    continue;
                }
                let style = group.style.with(&element)?;
                let from = painted.shapes.len();
                if known == "g" {
                    open.push(enter(node, style, from));
                    continue;
                }
                if let Some(inside) = content(&node) {
                    return Err(format!("{} {UNSUPPORTED}", place(&inside)));
                }
                painted.shapes.extend(shape(known, &element, &style, view)?);
                painted.close(node, &style, from);
            }
            _ => return Err(format!("{} {UNSUPPORTED}", place(&node))),
        }
    }
    Ok(painted)
}

fn is_drawn(name: &str) -> bool {
    matches!(
        name,
        "g" | "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon"
    )
}

/// Whether an element paints nothing where it stands, whatever is in it. A `clipPath` only does
/// something where a `clip-path` names it.
fn is_silent(node: &Node) -> bool {
    let described = matches!(name(node), Some("title" | "desc" | "metadata" | "clipPath"));
    described || is_foreign(node)
}

/// The first element in `node` that is not silent.
fn content<'a, 'input>(node: &Node<'a, 'input>) -> Option<Node<'a, 'input>> {
    let mut children = node.children();
    children.find(|child| child.is_element() && !is_silent(child))
}

/// The shape `name`, or `None` when it paints nothing.
fn shape(
    name: &str,
    element: &Element,
    style: &Style,
    view: &ViewBox,
) -> Result<Option<Shape>, String> {
    let (mut fill, stroke) = (style.fill(), style.stroke());
    let by = style.transform;
    let is_shown = style.visible && !style.faded_out && by.determinant() != 0.0;
    if !is_shown || fill.is_none() && stroke.is_none() {
        return Ok(None);
    }

    let here = |error: String| format!("{}: {error}", place(&element.node));
    let Some(d) = shapes::path_data(name, |name| element.geometry(name)).map_err(here)? else {
        return Ok(None);
    };
    let mut path = scan(&d).map_err(|error| here(error.to_string()))?;
    let decimals = shapes::decimals(view.longest());
    let d = shapes::placed(&d, by, decimals);
    if by != Affine::IDENTITY {
        path = scan(&d).map_err(|error| match error {
            // Characters of a text that nobody wrote. Any other mistake would be in `d` as well.
            PathError::Syntax { .. } | PathError::Range { .. } => here(format!(
                "its transform leaves the range of ±{MAX_COORDINATE}"
            )),
            error => here(format!("after its transform, {error}")),
        })?;
    }

    // What the painters would not show either, but what would count as a color of the file.
    let is_move = |element: &PathEl| matches!(element, PathEl::MoveTo(_));
    if path.outline.elements().iter().all(is_move) {
        return Ok(None);
    }
    let subpaths = || path.outline.elements().chunk_by(|_, next| !is_move(next));
    let least = view.longest() / 10_000.0;
    fill = fill.filter(|_| subpaths().any(|subpath| shapes::has_area(subpath, least)));
    if fill.is_none() && stroke.is_none() {
        return Ok(None);
    }

    let stroke = match stroke {
        Some(ink) => {
            let limit = style.miter_limit;
            let is_cut = style.join == "miter"
                && subpaths().any(|subpath| shapes::is_cut_elsewhere(subpath, limit));
            check_stroke(element, style, fill.is_some(), is_cut)?;
            Some(outlined(ink, element, style, decimals)?)
        }
        None => None,
    };
    Ok(Some(Shape {
        d,
        even_odd: style.even_odd && fill.is_some(),
        fill,
        stroke,
        opacity: 1.0,
    }))
}

/// What changes a stroke and has no place in a [`Stroke`]. Without a stroke it changes nothing.
fn check_stroke(
    element: &Element,
    style: &Style,
    is_filled: bool,
    is_cut: bool,
) -> Result<(), String> {
    let is_dashed = style.dash.is_some();
    let effect = element.property("vector-effect");
    let refused = [
        (
            effect.is_some_and(|effect| !effect.eq_ignore_ascii_case("none")),
            "vector-effect",
            "the stroke of a vector grows with it; remove it",
        ),
        (
            is_dashed && style.dash_offset != 0.0,
            "stroke-dashoffset",
            "a dash begins where the path begins; remove it",
        ),
        (
            is_dashed && element.attribute("pathLength").is_some(),
            "pathLength",
            "a dash is measured in units of the viewBox; remove it",
        ),
        (
            is_filled && style.stroke_first,
            "paint-order",
            "a vector paints the stroke over the fill; draw the shape twice",
        ),
        (
            is_cut,
            "stroke-miterlimit",
            "a vector cuts corners at 4, which shows here; use 4, or round joins",
        ),
    ];
    match refused.iter().find(|(is_refused, ..)| *is_refused) {
        Some((_, name, how)) => Err(element.unfit(name, how)),
        None => Ok(()),
    }
}

/// The stroke of `element` with its transform applied.
fn outlined(ink: Ink, element: &Element, style: &Style, decimals: i32) -> Result<Stroke, String> {
    let by = style.transform;
    let scale = shapes::even_scale(by).ok_or_else(|| {
        format!(
            "{} is not supported: its transform makes the stroke wider in one direction than in \
             the other. Scale evenly, or import a PNG instead",
            place(&element.node)
        )
    })?;
    // Never rounded to nothing.
    let scaled = |length: f64| match shapes::rounded(length * scale, decimals) {
        _ if by == Affine::IDENTITY => length,
        0.0 => length * scale,
        rounded => rounded,
    };
    let width = scaled(style.width);
    let dash = style.dash.map(|dash| dash.map(scaled));
    // What a commit would refuse at a property that nobody wrote.
    if width > MAX_COORDINATE {
        let how = format!("a vector takes up to {MAX_COORDINATE} units of the viewBox");
        return Err(element.unfit("stroke-width", &how));
    }
    let is_drawn = |dash: [f64; 2]| {
        let dash = Dash::new(&dash.map(|length| length as f32));
        dash.is_some_and(|dash| dash.valid())
    };
    if !dash.is_none_or(is_drawn) {
        let how = "a vector takes dashes of up to 10000 units of the viewBox";
        return Err(element.unfit("stroke-dasharray", how));
    }
    Ok(Stroke {
        ink,
        width,
        cap: style.cap,
        join: style.join,
        dash,
    })
}

#[cfg(test)]
mod programs_tests;
#[cfg(test)]
#[path = "markup_tests.rs"]
mod tests;
