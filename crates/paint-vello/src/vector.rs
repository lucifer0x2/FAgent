//! Vectors: outlines prepared once per scene, in view box units, and filled like glyphs. Equal paths
//! with equal strokes share their outline, and the lines it is drawn with ([`crate::lines`]).
use crate::blend::Own;
use crate::color;
use crate::lines::{Drawn, Kept};
use crate::lod::{self, Premul};
use crate::paint::{self, Images, Parsed};
use crate::painter::Painter;
use crate::shadow::{cast, Filled, How};
use fagent_layout::{
    BlendMode, FillRule, MadePaint, Paint, PaintedPart, SceneNode, SceneVector, StrokeCap,
    StrokeJoin, VectorFill, VectorStroke,
};
use fagent_vector::limits::MAX_PARTS;
use fagent_vector::{
    scan, Budget, Dashes, Outline, StrokeStyle, ViewBox, MAX_LENGTHS, MITER_LIMIT,
};
use std::collections::HashMap;
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect, Vec2};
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
    /// What is in those pieces that take a paint of the node which is no solid, with its
    /// [`paint::colors`].
    paints: Vec<(Paint, Vec<Option<Color>>)>,
    /// View box units to scene px.
    at: Affine,
    /// Everything it covers, scene px.
    pub ink: Rect,
}

/// A fill or the stroke of one part.
#[derive(Clone, Debug)]
struct Piece {
    drawn: Arc<Drawn>,
    even_odd: bool,
    ink: Ink,
    /// How it is put on what is there.
    mode: BlendMode,
}

#[derive(Clone, Copy, Debug)]
enum Ink {
    Color(Color),
    /// One of [`Vector::paints`], with this opacity.
    Paint(usize, f32),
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

    /// Puts the mean color of every pattern, as `mean` has it, where its color is.
    pub fn set_means(&mut self, mean: &dyn Fn(&MadePaint) -> Option<Color>) {
        let paints = self.by_node.iter_mut().flatten();
        for (paint, colors) in paints.flat_map(|vector| &mut vector.paints) {
            if let Paint::Made(paint @ MadePaint::Pattern { .. }) = paint {
                *colors = vec![mean(paint)];
            }
        }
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
        let mut paints = Vec::new();
        let own = vector.stroke.as_ref().map(|stroke| &stroke.color);
        for part in vector.paints().take(MAX_PARTS) {
            pieces.extend(Piece::fills(&part, &view, outlines, &mut paints));
            pieces.extend(Piece::stroke(&part, own, &view, outlines, &mut paints));
        }
        let colors = |paint: &'a Paint| (paint.clone(), paint::colors(paint).collect());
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
            paints: paints.into_iter().map(colors).collect(),
            at,
            ink,
        })
    }

    /// How many things it paints, one over the other.
    pub fn count(&self) -> usize {
        self.pieces.len()
    }

    fn fills(&self) -> impl Iterator<Item = Parsed<'_>> {
        (0..self.paints.len()).map(|at| self.fill(at))
    }

    fn fill(&self, at: usize) -> Parsed<'_> {
        let (paint, colors) = &self.paints[at];
        Parsed::split(paint, colors).0
    }

    /// Whether [`Vector::paint_piece`] pushes layers.
    pub fn has_layers(&self) -> bool {
        self.fills().any(|fill| fill.has_layers())
    }

    /// Whether an image it is filled with is not there.
    pub fn is_missing(&self, images: &Images) -> bool {
        self.fills().any(|fill| fill.is_missing(images))
    }

    /// How piece `k` is put on what is there.
    pub fn mode(&self, k: usize) -> BlendMode {
        self.pieces[k].mode
    }

    /// Whether any piece blends, and if those that do have a fill below them, in the same shape, that
    /// hides everything else.
    pub fn own(&self) -> Own {
        let pieces = self.pieces.iter().enumerate();
        let mut blending = pieces
            .filter(|(_, piece)| !piece.mode.is_normal())
            .peekable();
        if blending.peek().is_none() {
            return Own::Plain;
        }
        let hidden = |(k, piece): (usize, &Piece)| {
            let mut below = self.pieces[..k].iter();
            below.any(|other| Arc::ptr_eq(&other.drawn, &piece.drawn) && self.hides(other))
        };
        match blending.all(hidden) {
            true => Own::Within,
            false => Own::Through,
        }
    }

    fn hides(&self, piece: &Piece) -> bool {
        let hides = match piece.ink {
            Ink::Color(own) => color::alpha(own) >= 1.0,
            Ink::Paint(at, opacity) => opacity >= 1.0 && self.fill(at).hides(),
        };
        hides && piece.mode.is_normal()
    }

    /// Paints it into the box `bounds` of its node and returns the number of layers that took. The
    /// transform is `camera` before and after. Nothing in it may blend.
    pub fn paint<P: Painter>(
        &self,
        p: &mut P,
        bounds: Rect,
        alpha: f32,
        camera: Affine,
        images: &Images,
    ) -> usize {
        let pieces = 0..self.pieces.len();
        pieces
            .map(|k| self.paint_piece(p, k, bounds, alpha, camera, images))
            .sum()
    }

    /// [`Vector::paint`] for piece `k` alone, without its [`Vector::mode`].
    pub fn paint_piece<P: Painter>(
        &self,
        p: &mut P,
        k: usize,
        bounds: Rect,
        alpha: f32,
        camera: Affine,
        images: &Images,
    ) -> usize {
        let piece = &self.pieces[k];
        let at = camera * self.at;
        let scale = at.determinant().abs().sqrt();
        let lines = |p: &mut P| {
            piece.fill(p, at, scale);
            p.set_transform(camera);
        };
        match piece.ink {
            Ink::Color(own) => {
                if let Some(own) = color::solid_color(Some(own), alpha) {
                    p.set_paint(own.into());
                    lines(p);
                }
                0
            }
            Ink::Paint(paint, opacity) => {
                let brushes = self.fill(paint).brushes(bounds, alpha * opacity, images);
                brushes.paint(p, |p, placed| {
                    // It is placed in the box of the node, which is in scene px.
                    p.set_paint_transform(self.at.inverse() * placed);
                    lines(p);
                })
            }
        }
    }

    /// Paints the shadows of `n`, the node it belongs to, in their parsed `colors` ([`cast`]).
    /// Returns the number of layers pushed. `view` is all that is seen, in scene px.
    pub fn shadows<P: Painter>(
        &self,
        p: &mut P,
        n: &SceneNode,
        colors: &[Option<Color>],
        alpha: f32,
        how: How,
        view: Option<Rect>,
    ) -> usize {
        let shadows = (n.cast_shadows(), colors);
        cast::paint(p, shadows, alpha, how, view, || Some(self))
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

    /// The area and least alpha of each piece, and whether that is the same everywhere.
    pub fn parts(&self) -> impl Iterator<Item = (Rect, f64, bool)> + '_ {
        self.pieces.iter().filter_map(|piece| {
            let area = self.at.transform_rect_bbox(piece.drawn.outline.ink?);
            let (alpha, even) = match piece.ink {
                Ink::Color(own) => (color::alpha(own).into(), true),
                Ink::Paint(paint, opacity) => {
                    let (alpha, even) = self.fill(paint).strength();
                    (alpha * f64::from(opacity), even && opacity >= 1.0)
                }
            };
            Some((area, alpha, even && piece.mode.is_normal()))
        })
    }

    /// The color of a piece, the mean of a paint that has several.
    fn color(&self, piece: &Piece) -> Option<Color> {
        match piece.ink {
            Ink::Color(own) => Some(own),
            Ink::Paint(paint, opacity) => Some(self.fill(paint).mean()?.multiply_alpha(opacity)),
        }
    }
}

/// Casts what it paints, as strongly where that lets something through.
impl cast::Cast for &Vector {
    fn fill<P: Painter>(&mut self, p: &mut P, camera: Affine, color: Color) {
        let at = camera * self.at;
        let scale = at.determinant().abs().sqrt();
        p.set_paint(color.into());
        let pieces = self.pieces.iter();
        pieces.for_each(|piece| piece.fill(p, at, scale));
        p.set_transform(camera);
    }

    fn overlaps(&self) -> bool {
        self.pieces.len() > 1
    }

    fn lines(&self, by: Vec2) -> Vec<Filled> {
        let at = Affine::translate(by) * self.at;
        let filled = |piece: &Piece| {
            let path = piece.drawn.outline.path.iter();
            Filled::new(path.map(|el| at * el), piece.even_odd)
        };
        self.pieces.iter().filter_map(filled).collect()
    }
}

impl Piece {
    /// Fills it with the paint that is set. `at` maps view box units to device px, `scale` of them for
    /// one unit. Which transform is set afterwards is up to the painter.
    fn fill<P: Painter>(&self, p: &mut P, at: Affine, scale: f64) {
        if self.even_odd {
            p.set_fill_rule(Fill::EvenOdd);
        }
        p.fill_lines(&self.drawn.lines(scale), at);
        // Everything else is drawn with it as it was.
        if self.even_odd {
            p.set_fill_rule(Fill::NonZero);
        }
    }

    /// The fills of `part`, bottom first, without those of which nothing would be seen. Paints that are no
    /// color are put into `paints`.
    fn fills<'a>(
        part: &PaintedPart<'a>,
        view: &ViewBox,
        outlines: &mut Outlines<'a>,
        paints: &mut Vec<&'a Paint>,
    ) -> Vec<Self> {
        let even_odd = part.fill_rule == FillRule::Evenodd;
        let extra = part.extra_fills.iter().map(|fill| match &fill.paint {
            Paint::Solid(own) => (VectorFill::Solid(own), fill.blend_mode),
            all => (VectorFill::Paint(all), fill.blend_mode),
        });
        let own = part.fill.map(|fill| (fill, BlendMode::Normal));
        let mut pieces = Vec::new();
        for (fill, mode) in own.into_iter().chain(extra) {
            let ink = match fill {
                VectorFill::Solid(own) => visible(own, part.opacity).map(Ink::Color),
                VectorFill::Paint(all) if part.opacity > 0.0 => {
                    Some(Ink::Paint(shared(paints, all), part.opacity))
                }
                VectorFill::Paint(_) => None,
            };
            let Some(ink) = ink else { continue };
            let Some(drawn) = outlines.get(part.d, Shape::Fill { even_odd }, view) else {
                break;
            };
            pieces.push(Self {
                drawn,
                even_odd,
                ink,
                mode,
            });
        }
        pieces
    }

    /// Its stroke, when something of it is seen. `own` is the paint of the vector's: a part has solids
    /// alone.
    fn stroke<'a>(
        part: &PaintedPart<'a>,
        own: Option<&'a Paint>,
        view: &ViewBox,
        outlines: &mut Outlines<'a>,
        paints: &mut Vec<&'a Paint>,
    ) -> Option<Self> {
        let stroke = part.stroke.as_ref()?;
        let color = match &stroke.color {
            Paint::Solid(color) => Some(visible(color, part.opacity)?),
            _ if part.opacity > 0.0 => None,
            _ => return None,
        };
        let drawn = outlines.get(part.d, Shape::stroke(stroke), view)?;
        let alpha = drawn.outline.alpha as f32;
        let ink = match color {
            Some(color) => Ink::Color(color.multiply_alpha(alpha)),
            None => Ink::Paint(shared(paints, own?), part.opacity * alpha),
        };
        Some(Self {
            drawn,
            even_odd: false,
            ink,
            mode: BlendMode::Normal,
        })
    }
}

/// Where `paint` is in `paints`, which has each once.
fn shared<'a>(paints: &mut Vec<&'a Paint>, paint: &'a Paint) -> usize {
    let known = paints.iter().position(|known| std::ptr::eq(*known, paint));
    known.unwrap_or_else(|| {
        paints.push(paint);
        paints.len() - 1
    })
}

fn visible(color: &str, opacity: f32) -> Option<Color> {
    color::solid_color(color::parse(color), opacity)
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
