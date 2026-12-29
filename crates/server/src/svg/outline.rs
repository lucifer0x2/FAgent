//! What SVG has no word for and is written as path data: entries of a vector that are one shape, and
//! strokes that taper.
use super::{
    markup::{attr, exact, opaque},
    Writer,
};
use fagent_layout::{FillRule, Gradient, Paint, PathOp, SceneVector, VectorPart, VectorStroke};
use fagent_vector::{
    join::{around, steps, Joined, Step},
    kurbo::{BezPath, PathEl, Point},
    scan, Budget, Op, Outline, ViewBox,
};
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// Numbers have so many steps along the longest side of what they are in.
const STEPS: f64 = 1e5;

/// `path` as path data, for something `longest` units long.
fn data(path: &BezPath, longest: f64) -> String {
    let step = 10.0_f64.powf((longest / STEPS).log10().floor());
    let mut out = String::new();
    let mut add = |letter: char, points: &[Point]| {
        out.push(letter);
        let numbers = points.iter().flat_map(|p| [p.x, p.y]);
        for (i, number) in numbers.enumerate() {
            let number = exact((number / step).round() * step);
            if i > 0 && !number.starts_with('-') {
                out.push(' ');
            }
            out.push_str(&number);
        }
    };
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(a) => add('M', &[a]),
            PathEl::LineTo(a) => add('L', &[a]),
            PathEl::QuadTo(a, b) => add('Q', &[a, b]),
            PathEl::CurveTo(a, b, c) => add('C', &[a, b, c]),
            PathEl::ClosePath => add('Z', &[]),
        }
    }
    out
}

/// The outline of a `stroke` along `d` whose width changes; `None` for one that SVG knows and for one of
/// which nothing is seen.
fn tapered(d: &str, stroke: &VectorStroke, view: &ViewBox, budget: &mut Budget) -> Option<String> {
    let shares = stroke.taper?.map(f64::from);
    let path = scan(d).ok()?.outline;
    let outline = Outline::tapered_within(&path, &stroke.into(), shares, view, budget);
    outline.ink?;
    Some(data(&outline.path, view.longest()))
}

/// By the parts of `vector`, the outlines of the strokes that taper; `None` when none does. `budget` is
/// that of a scene, as for its painter.
pub(crate) fn tapers(vector: &SceneVector, budget: &mut Budget) -> Option<Vec<Option<String>>> {
    let view = vector.view()?;
    let parts = vector.paints();
    let parts = parts.map(|part| tapered(part.d, part.stroke.as_ref()?, &view, budget));
    let parts: Vec<_> = parts.collect();
    parts.iter().any(Option::is_some).then_some(parts)
}

/// A shape made of the entries of a vector, as entries that are painted one by one.
pub(super) struct Shape {
    pub vector: SceneVector,
    /// The mask they are seen through.
    pub mask: Option<String>,
}

impl Writer<'_> {
    /// What takes the place of `vector`, whose entries are one shape. Writes a `<mask>` where neither a
    /// fill rule nor several paths look the same.
    pub(super) fn joined(&mut self, out: &mut String, vector: &SceneVector) -> Option<Shape> {
        let view = vector.view()?;
        let parts = &vector.parts;
        let paths: Vec<BezPath> = parts
            .iter()
            .map(|part| scan(&part.d).ok().map(|path| path.outline))
            .collect::<Option<_>>()?;
        let shapes = parts.iter().zip(&paths).map(|(part, path)| Joined {
            path,
            even_odd: part.fill_rule == Some(FillRule::Evenodd),
            op: part.op.unwrap_or(PathOp::Union).into(),
        });
        let shapes: Vec<_> = shapes.collect();
        let steps = steps(&shapes);
        let entry = |step: &Step| {
            // A path that begins with `m` begins where the one before it ends.
            let own =
                |(i, part): (usize, &usize)| match parts[*part].d.trim_start().starts_with('m') {
                    true if i > 0 => data(&paths[*part], view.longest()),
                    _ => parts[*part].d.clone(),
                };
            VectorPart {
                d: step.parts.iter().enumerate().map(own).collect(),
                fill_rule: step.even_odd.then_some(FillRule::Evenodd),
                ..VectorPart::default()
            }
        };
        let entries: Vec<_> = steps.iter().map(entry).collect();
        let sums = steps.iter().all(|step| step.op == Op::Union);
        if steps.len() < 2 || sums && vector.fill.as_ref().is_none_or(hides) {
            return Some(Shape {
                vector: with(vector, entries),
                mask: None,
            });
        }
        let ink = around(&shapes)?;
        let more = view.longest() / 50.0;
        let ink = ink.inflate(more, more);
        let [x, y, w, h] = [ink.x0, ink.y0, ink.width(), ink.height()].map(exact);
        let area = format!("x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"");
        let mut content = String::new();
        for (step, entry) in steps.iter().zip(&entries) {
            let path = |look: &str| {
                let rule = match entry.fill_rule {
                    Some(FillRule::Evenodd) => " fill-rule=\"evenodd\"",
                    _ => "",
                };
                format!("<path d=\"{}\"{rule}{look}/>", attr(&entry.d))
            };
            const WHITE: &str = " fill=\"#fff\"";
            match step.op {
                Op::Union => content.push_str(&path(WHITE)),
                Op::Subtract => content.push_str(&path("")),
                Op::Intersect => {
                    let id = self.shape_mask(out, &area, &content);
                    content = path(&format!("{WHITE} mask=\"url(#{id})\""));
                }
                // White on white leaves black.
                Op::Exclude => {
                    let look = format!("{WHITE} style=\"mix-blend-mode:difference\"");
                    content.push_str(&path(&look));
                }
            }
        }
        let mask = self.shape_mask(out, &area, &content);
        let whole = VectorPart {
            d: format!("M{x} {y}h{w}v{h}h-{w}z"),
            ..VectorPart::default()
        };
        Some(Shape {
            vector: with(vector, vec![whole]),
            mask: Some(mask),
        })
    }

    /// A mask that shows what is white in `content`, on black. Its ID is made of what is in it: in a page
    /// with several files each has its own, and one that is there twice is the same.
    fn shape_mask(&mut self, out: &mut String, area: &str, content: &str) -> String {
        let digest = Sha256::digest(format!("{area}>{content}"));
        let id = digest[..8]
            .iter()
            .fold("oc-mask-".to_owned(), |id, byte| format!("{id}{byte:02x}"));
        if self.masks.insert(id.clone()) {
            let _ = write!(
                out,
                "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" {area}><rect {area}/>{content}</mask>"
            );
        }
        id
    }
}

/// Whether nothing shows through `fill`.
fn hides(fill: &Paint) -> bool {
    match fill {
        Paint::Solid(color) => opaque(color),
        Paint::Gradient(Gradient::Linear { stops, .. } | Gradient::Radial { stops, .. }) => {
            stops.iter().all(|(_, color)| opaque(color))
        }
    }
}

fn with(vector: &SceneVector, parts: Vec<VectorPart>) -> SceneVector {
    SceneVector {
        parts,
        ..vector.clone()
    }
}
