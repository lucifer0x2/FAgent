//! Vectors: outlines prepared once per scene, in view box units, and filled like glyphs. Equal paths
//! with equal strokes share their outline, and the lines it is drawn with ([`crate::lines`]).
use crate::color;
use crate::lines::{Drawn, Kept};
use crate::lod::{self, Premul};
use crate::painter::Painter;
use fagent_layout::{
    FillRule, Gradient, PaintedPart, SceneNode, SceneVector, StrokeCap, StrokeJoin, VectorFill,
    VectorStroke,
};
use fagent_vector::limits::MAX_PARTS;
use fagent_vector::{
    scan, Budget, Dashes, Outline, StrokeStyle, ViewBox, MAX_LENGTHS, MITER_LIMIT,
};
use std::collections::HashMap;
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::peniko::Color;

mod boolean;
use boolean::Joined;

/// Scene px that a path may reach out of its node's box and still be drawn. Icons stay close to
/// theirs; the curves of what is this large would be cut into millions of lines.
const REACH: f64 = 1_000_000.0;

/// The vectors of one [`crate::Prepared`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Vectors {
    /// Indexed like its nodes; empty when none is a vector. `None` also for one that has nothing
    /// to draw.
    by_node: Vec<Option<Box<Vector>>>,
}

#[derive(Clone, Debug)]
pub(crate) struct Vector {
    /// Bottom first, at least one.
    pieces: Vec<Piece>,
    /// Of the pieces that take the node's fill.
    gradient: Option<(Gradient, Vec<Option<Color>>)>,
    /// View box units to scene px.
    at: Affine,
    /// Everything it covers, scene px.
    pub ink: Rect,
}

/// What a piece covers.
#[derive(Clone, Debug)]
enum Body {
    One {
        drawn: Arc<Drawn>,
        even_odd: bool,
    },
    /// What the parts cover together.
    Joined(Arc<Joined>),
}

impl Body {
    fn drawn(&self) -> impl Iterator<Item = &Arc<Drawn>> {
        let (one, joined) = match self {
            Self::One { drawn, .. } => (Some(drawn), None),
            Self::Joined(joined) => (None, Some(joined)),
        };
        let joined = joined.into_iter().flat_map(|joined| joined.drawn());
        one.into_iter().chain(joined)
    }

    /// Around it, in view box units.
    fn ink(&self) -> Option<Rect> {
        match self {
            Self::One { drawn, .. } => drawn.outline.ink,
            Self::Joined(joined) => Some(joined.ink),
        }
    }

    fn area(&self) -> f64 {
        match self {
            Self::One { drawn, .. } => drawn.outline.area,
            Self::Joined(joined) => joined.area,
        }
    }

    #[cfg(test)]
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::One { drawn, .. }, Self::One { drawn: other, .. }) => Arc::ptr_eq(drawn, other),
            (Self::Joined(joined), Self::Joined(other)) => Arc::ptr_eq(joined, other),
            _ => false,
        }
    }

    fn is_joined(&self) -> bool {
        matches!(self, Self::Joined(_))
    }
}

/// The fill or the stroke of one part, or the fill of all parts when they are one shape.
#[derive(Clone, Debug)]
struct Piece {
    body: Body,
    /// `None` for the gradient.
    color: Option<Color>,
    /// Of the gradient; a color has it already.
    opacity: f32,
    /// How much it covers beside the other pieces of its shape, in view box units.
    area: f64,
}

impl Vectors {
    /// `kept` counts the lines of the scene.
    pub fn new(nodes: &[SceneNode], kept: Kept) -> Self {
        let mut outlines = Outlines {
            kept,
            ..Outlines::default()
        };
        let mut by_node = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let Some(vector) = n.vector.as_deref().filter(|_| !n.hidden) else {
                continue;
            };
            by_node.resize_with(nodes.len(), || None);
            by_node[i] = Vector::new(n, vector, &mut outlines).map(Box::new);
        }
        Self { by_node }
    }

    pub fn get(&self, i: usize) -> Option<&Vector> {
        self.by_node.get(i)?.as_deref()
    }

    /// What vector `i` covers, scene px; `None` for other nodes.
    pub fn ink(&self, i: usize) -> Option<Rect> {
        self.get(i).map(|vector| vector.ink)
    }

    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let mut seen = std::collections::HashSet::new();
        let vectors = self.by_node.iter().flatten().map(|vector| {
            let shared = vector.pieces.iter().flat_map(|piece| piece.body.drawn());
            let outlines = shared.filter(|drawn| seen.insert(Arc::as_ptr(drawn)));
            let paths = outlines.map(|drawn| size_of::<Drawn>() + drawn.heap_bytes());
            size_of::<Vector>()
                + vector.pieces.capacity() * size_of::<Piece>()
                + paths.sum::<usize>()
        });
        self.by_node.capacity() * size_of::<Option<Box<Vector>>>() + vectors.sum::<usize>()
    }
}

impl Vector {
    fn new<'a>(
        n: &SceneNode,
        vector: &'a SceneVector,
        outlines: &mut Outlines<'a>,
    ) -> Option<Self> {
        let bounds = crate::geometry::rect(&n.bounds);
        let view = vector.view()?;
        let at = view.place(bounds)?;
        let mut pieces = Vec::new();
        let mut gradient = None;
        if vector.is_joined() {
            // Each part has the fill of all.
            let all = vector.paints().next()?;
            let body = outlines.joined(vector, &view)?;
            pieces.extend(Piece::fill(&all, || Some(body)));
            if let Some(VectorFill::Gradient(all)) = all.fill {
                gradient = Some(all);
            }
            pieces = Piece::apart(pieces, gradient);
        } else {
            for part in vector.paints().take(MAX_PARTS) {
                let even_odd = part.fill_rule == FillRule::Evenodd;
                let shape = Shape::Fill { even_odd };
                pieces.extend(Piece::fill(&part, || {
                    let drawn = outlines.get(part.d, shape, &view)?;
                    Some(Body::One { drawn, even_odd })
                }));
                if let Some(VectorFill::Gradient(all)) = part.fill {
                    gradient.get_or_insert(all);
                }
                pieces.extend(Piece::stroke(&part, &view, outlines));
            }
        }
        let inks = pieces.iter().filter_map(|piece| piece.body.ink());
        let ink = at.transform_rect_bbox(inks.reduce(|a, b| a.union(b))?);
        let near = bounds.inflate(REACH, REACH);
        if !near.contains_rect(ink) {
            return None;
        }
        let [scale, ..] = at.as_coeffs();
        let drawn = pieces.iter().flat_map(|piece| piece.body.drawn());
        drawn.for_each(|drawn| drawn.add_size(scale));
        Some(Self {
            pieces,
            gradient: gradient.map(|all| (all.clone(), stops(all))),
            at,
            ink,
        })
    }

    /// How many things it paints, one over the other.
    pub fn count(&self) -> usize {
        self.pieces.len()
    }

    /// Whether [`Vector::paint`] pushes layers.
    pub fn has_layers(&self) -> bool {
        self.pieces.iter().any(|piece| piece.body.is_joined())
    }

    /// Paints it into the box `bounds` of its node and returns the number of layers that took. The
    /// transform is `camera` before and after.
    pub fn paint<P: Painter>(&self, p: &mut P, bounds: Rect, alpha: f32, camera: Affine) -> usize {
        let at = camera * self.at;
        let scale = at.determinant().abs().sqrt();
        let mut layers = 0;
        for piece in &self.pieces {
            let Some(own) = piece.color else {
                let paint = self.gradient.as_ref().and_then(|(all, stops)| {
                    color::gradient(all, stops, bounds, alpha * piece.opacity)
                });
                let Some((paint, placed)) = paint else {
                    continue;
                };
                match &piece.body {
                    Body::One { drawn, even_odd } => {
                        p.set_paint(paint);
                        // It spans the box of the node, which is in scene px.
                        p.set_paint_transform(self.at.inverse() * placed);
                        boolean::fill(p, drawn, *even_odd, at, scale);
                        p.reset_paint_transform();
                    }
                    Body::Joined(joined) => {
                        layers += joined.paint(p, scale, (camera, self.at), (paint, placed));
                    }
                }
                continue;
            };
            let Some(own) = color::solid_color(Some(own), alpha) else {
                continue;
            };
            match &piece.body {
                Body::One { drawn, even_odd } => {
                    p.set_paint(own.into());
                    boolean::fill(p, drawn, *even_odd, at, scale);
                }
                Body::Joined(joined) => layers += joined.fill(p, at, scale, camera, own),
            }
        }
        p.set_transform(camera);
        layers
    }

    /// What it looks like from too far away to have a shape: each color with the area in scene
    /// px² that it covers, bottom first.
    pub fn coverage(&self) -> impl Iterator<Item = (Premul, f64)> + '_ {
        let [scale, ..] = self.at.as_coeffs();
        self.pieces.iter().filter_map(move |piece| {
            let covered = piece.area * scale * scale;
            Some((lod::premul(self.color(piece)?), covered))
        })
    }

    /// The color of the topmost piece.
    pub fn top_color(&self) -> Option<Color> {
        self.pieces.iter().rev().find_map(|piece| self.color(piece))
    }

    /// The area and least alpha of each piece, and whether that is the same everywhere.
    pub fn parts(&self) -> impl Iterator<Item = (Rect, f32, bool)> + '_ {
        self.pieces.iter().filter_map(|piece| {
            let area = self.at.transform_rect_bbox(piece.body.ink()?);
            let faintest = |stops: &[Option<Color>]| {
                let alphas = stops.iter().flatten().map(|c| color::alpha(*c));
                alphas.fold(1.0, f32::min) * piece.opacity
            };
            let (alpha, even) = match (piece.color, &self.gradient) {
                (Some(own), _) => (color::alpha(own), true),
                (None, Some((_, stops))) => (faintest(stops), faintest(stops) >= 1.0),
                (None, None) => return None,
            };
            Some((area, alpha, even && !piece.body.is_joined()))
        })
    }

    /// The color of a piece, a gradient as the mean of its stops.
    fn color(&self, piece: &Piece) -> Option<Color> {
        piece.color.or_else(|| {
            let (_, stops) = self.gradient.as_ref()?;
            Some(lod::mean(stops)?.multiply_alpha(piece.opacity))
        })
    }
}

impl Piece {
    #[cfg(test)]
    fn drawn(&self) -> &Arc<Drawn> {
        self.body.drawn().next().unwrap()
    }

    /// The one fill of joined parts as a piece for each of them, where they only add up and the fill hides
    /// what is under it: then no layer is needed.
    fn apart(pieces: Vec<Self>, gradient: Option<&Gradient>) -> Vec<Self> {
        let [Self {
            body,
            color,
            opacity,
            ..
        }] = &pieces[..]
        else {
            return pieces;
        };
        let opaque = |color: Option<Color>| color.is_some_and(|c| color::alpha(c) >= 1.0);
        let hides = match gradient {
            None => opaque(*color),
            Some(all) => stops(all).into_iter().all(opaque),
        };
        let sums = match body {
            Body::Joined(joined) if hides => joined.sums(),
            _ => None,
        };
        let apart = sums.map(|bodies| {
            let piece = |(body, area)| Self {
                body,
                color: *color,
                opacity: *opacity,
                area,
            };
            bodies.map(piece).collect()
        });
        apart.unwrap_or(pieces)
    }

    /// `None` when nothing of it would be seen.
    fn fill(part: &PaintedPart<'_>, body: impl FnOnce() -> Option<Body>) -> Option<Self> {
        let color = match part.fill? {
            VectorFill::Solid(own) => Some(visible(own, part.opacity)?),
            VectorFill::Gradient(_) if part.opacity > 0.0 => None,
            VectorFill::Gradient(_) => return None,
        };
        let body = body()?;
        Some(Self {
            area: body.area(),
            body,
            color,
            opacity: part.opacity,
        })
    }

    fn stroke<'a>(
        part: &PaintedPart<'a>,
        view: &ViewBox,
        outlines: &mut Outlines<'a>,
    ) -> Option<Self> {
        let stroke = part.stroke.as_ref()?;
        let color = visible(&stroke.color, part.opacity)?;
        let drawn = outlines.get(part.d, Shape::stroke(stroke), view)?;
        let color = color.multiply_alpha(drawn.outline.alpha as f32);
        let even_odd = false;
        Some(Self {
            area: drawn.outline.area,
            body: Body::One { drawn, even_odd },
            color: Some(color),
            opacity: 1.0,
        })
    }
}

fn visible(color: &str, opacity: f32) -> Option<Color> {
    color::solid_color(color::parse(color), opacity)
}

fn stops(gradient: &Gradient) -> Vec<Option<Color>> {
    let (Gradient::Linear { stops, .. } | Gradient::Radial { stops, .. }) = gradient;
    stops.iter().map(|(_, c)| color::parse(c)).collect()
}

/// What is made of a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Fill {
        even_odd: bool,
    },
    /// Lengths as bits.
    Stroke {
        width: u32,
        cap: StrokeCap,
        join: StrokeJoin,
        miter_limit: u32,
        /// Lengths, 0 where there are fewer, and the offset.
        dash: Option<([u32; MAX_LENGTHS], u32)>,
        /// Shares of the width at the start and at the end.
        taper: Option<[u32; 2]>,
    },
}

impl Shape {
    fn stroke(stroke: &VectorStroke) -> Self {
        let dash = stroke.dash.map(|dash| {
            let mut lengths = [0; MAX_LENGTHS];
            let own = dash.lengths().iter().map(|length| length.to_bits());
            lengths
                .iter_mut()
                .zip(own)
                .for_each(|(to, bits)| *to = bits);
            (lengths, stroke.dash_offset.to_bits())
        });
        Self::Stroke {
            width: stroke.width.to_bits(),
            cap: stroke.cap,
            join: stroke.join,
            // Those that it says nothing about share an outline.
            miter_limit: match stroke.join {
                StrokeJoin::Miter => stroke.miter_limit.to_bits(),
                _ => (MITER_LIMIT as f32).to_bits(),
            },
            dash,
            taper: stroke.taper.map(|taper| taper.map(f32::to_bits)),
        }
    }

    fn taper(self) -> Option<[f64; 2]> {
        match self {
            Self::Stroke { taper, .. } => taper.map(|v| v.map(|v| f32::from_bits(v).into())),
            Self::Fill { .. } => None,
        }
    }

    fn style(self) -> Option<StrokeStyle> {
        let Self::Stroke {
            width,
            cap,
            join,
            miter_limit,
            dash,
            ..
        } = self
        else {
            return None;
        };
        let length = |bits: u32| f64::from(f32::from_bits(bits));
        Some(StrokeStyle {
            width: length(width),
            cap: cap.into(),
            join: join.into(),
            miter_limit: length(miter_limit),
            dash: dash.and_then(|(lengths, offset)| {
                let count = lengths.iter().take_while(|bits| **bits != 0).count();
                Dashes::new(&lengths.map(length)[..count], length(offset))
            }),
        })
    }
}

/// The outlines of a scene while it is prepared.
#[derive(Default)]
struct Outlines<'a> {
    /// `None` is path data that cannot be read, which validation refuses.
    paths: HashMap<&'a str, Option<BezPath>>,
    /// A stroke is as fine as the longest side of the view box asks for.
    shapes: HashMap<(&'a str, Shape, u64), Arc<Drawn>>,
    joined: HashMap<boolean::Key<'a>, Option<Body>>,
    budget: Budget,
    kept: Kept,
}

impl<'a> Outlines<'a> {
    fn path(&mut self, d: &'a str) -> Option<&BezPath> {
        let path = self.paths.entry(d);
        let path = path.or_insert_with(|| scan(d).ok().map(|path| path.outline));
        path.as_ref()
    }

    /// The shape that the parts of `vector` make; `None` when that covers nothing.
    fn joined(&mut self, vector: &'a SceneVector, view: &ViewBox) -> Option<Body> {
        let key = boolean::key(vector, view);
        if let Some(known) = self.joined.get(&key) {
            return known.clone();
        }
        let body = boolean::body(&key.0, view, self);
        self.joined.entry(key).or_insert(body).clone()
    }

    /// `None` when it covers nothing.
    fn get(&mut self, d: &'a str, shape: Shape, view: &ViewBox) -> Option<Arc<Drawn>> {
        self.path(d)?;
        let path = self.paths.get(d)?.as_ref()?;
        let key = (d, shape, view.longest().to_bits());
        let drawn = self.shapes.entry(key).or_insert_with(|| {
            let budget = &mut self.budget;
            let outline = match (shape.style(), shape.taper()) {
                (Some(style), Some(taper)) => {
                    Outline::tapered_within(path, &style, taper, view, budget)
                }
                (Some(style), None) => Outline::stroke_within(path, &style, view, budget),
                (None, _) => Outline::fill(path, shape == Shape::Fill { even_odd: true }),
            };
            Arc::new(Drawn::new(outline, view.longest(), self.kept.clone()))
        });
        drawn.outline.ink.is_some().then(|| drawn.clone())
    }
}

#[cfg(all(test, feature = "cpu"))]
#[path = "vector_tests.rs"]
pub(crate) mod tests;
