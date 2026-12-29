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
use vello_common::peniko::{Color, Fill};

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

/// The fill or the stroke of one part.
#[derive(Clone, Debug)]
struct Piece {
    drawn: Arc<Drawn>,
    even_odd: bool,
    /// `None` for the gradient.
    color: Option<Color>,
    /// Of the gradient; a color has it already.
    opacity: f32,
}

impl Vectors {
    pub fn new(nodes: &[SceneNode]) -> Self {
        let mut outlines = Outlines::default();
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
            let shared = vector.pieces.iter().map(|piece| &piece.drawn);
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
        for part in vector.paints().take(MAX_PARTS) {
            pieces.extend(Piece::fill(&part, &view, outlines));
            if let Some(VectorFill::Gradient(all)) = part.fill {
                gradient.get_or_insert(all);
            }
            pieces.extend(Piece::stroke(&part, &view, outlines));
        }
        let inks = pieces.iter().filter_map(|piece| piece.drawn.outline.ink);
        let ink = at.transform_rect_bbox(inks.reduce(|a, b| a.union(b))?);
        let near = bounds.inflate(REACH, REACH);
        if !near.contains_rect(ink) {
            return None;
        }
        let [scale, ..] = at.as_coeffs();
        pieces.iter().for_each(|piece| piece.drawn.add_size(scale));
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

    /// Paints it into the box `bounds` of its node. The transform is `camera` before and after.
    pub fn paint<P: Painter>(&self, p: &mut P, bounds: Rect, alpha: f32, camera: Affine) {
        let at = camera * self.at;
        let scale = at.determinant().abs().sqrt();
        for piece in &self.pieces {
            let gradient = match piece.color {
                Some(own) => {
                    let Some(own) = color::solid_color(Some(own), alpha) else {
                        continue;
                    };
                    p.set_paint(own.into());
                    false
                }
                None => {
                    let paint = self.gradient.as_ref().and_then(|(all, stops)| {
                        color::gradient(all, stops, bounds, alpha * piece.opacity)
                    });
                    let Some((paint, placed)) = paint else {
                        continue;
                    };
                    p.set_paint(paint);
                    // It spans the box of the node, which is in scene px.
                    p.set_paint_transform(self.at.inverse() * placed);
                    true
                }
            };
            if piece.even_odd {
                p.set_fill_rule(Fill::EvenOdd);
            }
            p.fill_lines(&piece.drawn.lines(scale), at);
            // Everything else is drawn with these as they were.
            if piece.even_odd {
                p.set_fill_rule(Fill::NonZero);
            }
            if gradient {
                p.reset_paint_transform();
            }
        }
        p.set_transform(camera);
    }

    /// What it looks like from too far away to have a shape: each color with the area in scene
    /// px² that it covers, bottom first.
    pub fn coverage(&self) -> impl Iterator<Item = (Premul, f64)> + '_ {
        let [scale, ..] = self.at.as_coeffs();
        self.pieces.iter().filter_map(move |piece| {
            let covered = piece.drawn.outline.area * scale * scale;
            Some((lod::premul(self.color(piece)?), covered))
        })
    }

    /// The color of the topmost piece.
    pub fn top_color(&self) -> Option<Color> {
        self.pieces.iter().rev().find_map(|piece| self.color(piece))
    }

    /// The area and alpha of each piece, and whether that is the same everywhere.
    pub fn parts(&self) -> impl Iterator<Item = (Rect, f32, bool)> + '_ {
        self.pieces.iter().filter_map(|piece| {
            let area = self.at.transform_rect_bbox(piece.drawn.outline.ink?);
            let faintest = |stops: &[Option<Color>]| {
                let alphas = stops.iter().flatten().map(|c| color::alpha(*c));
                alphas.fold(1.0, f32::min) * piece.opacity
            };
            Some(match (piece.color, &self.gradient) {
                (Some(own), _) => (area, color::alpha(own), true),
                (None, Some((_, stops))) => (area, faintest(stops), false),
                (None, None) => return None,
            })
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
    /// `None` when nothing of it would be seen.
    fn fill<'a>(
        part: &PaintedPart<'a>,
        view: &ViewBox,
        outlines: &mut Outlines<'a>,
    ) -> Option<Self> {
        let color = match part.fill? {
            VectorFill::Solid(own) => Some(visible(own, part.opacity)?),
            VectorFill::Gradient(_) if part.opacity > 0.0 => None,
            VectorFill::Gradient(_) => return None,
        };
        let even_odd = part.fill_rule == FillRule::Evenodd;
        let drawn = outlines.get(part.d, Shape::Fill { even_odd }, view)?;
        Some(Self {
            drawn,
            even_odd,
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
        Some(Self {
            drawn,
            even_odd: false,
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
        }
    }

    fn style(self) -> Option<StrokeStyle> {
        let Self::Stroke {
            width,
            cap,
            join,
            miter_limit,
            dash,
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
    budget: Budget,
    kept: Kept,
}

impl<'a> Outlines<'a> {
    /// `None` when it covers nothing.
    fn get(&mut self, d: &'a str, shape: Shape, view: &ViewBox) -> Option<Arc<Drawn>> {
        let path = self.paths.entry(d);
        let path = path.or_insert_with(|| scan(d).ok().map(|path| path.outline));
        let path = path.as_ref()?;
        let key = (d, shape, view.longest().to_bits());
        let drawn = self.shapes.entry(key).or_insert_with(|| {
            let outline = match (shape, shape.style()) {
                (_, Some(style)) => Outline::stroke_within(path, &style, view, &mut self.budget),
                (shape, None) => Outline::fill(path, shape == Shape::Fill { even_odd: true }),
            };
            Arc::new(Drawn::new(outline, view.longest(), self.kept.clone()))
        });
        drawn.outline.ink.is_some().then(|| drawn.clone())
    }
}

#[cfg(all(test, feature = "cpu"))]
#[path = "vector_tests.rs"]
pub(crate) mod tests;
