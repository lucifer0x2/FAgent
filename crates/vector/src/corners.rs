//! The corners of boxes, round and smoothed, for everything that draws or cuts along them.
//!
//! A smoothed corner is Figma's: an arc of the corner's circle is left in the middle, 90° ×
//! (1 - smoothing) of it, and a cubic leads into it from each edge. With a radius of 1, the corner
//! at the origin and the edge along x, the arc starts at the angle a = 45° × smoothing, at
//! (1 - sin a, 1 - cos a). Its tangent there meets the edge at 1 - tan(a / 2). A cubic with that as
//! its last control, and the one before on the edge too, leaves the edge without curvature and
//! runs into the arc without a kink. It starts at 1 + smoothing; its other control is a third of
//! the way from the last one to there.
//!
//! The outline at a distance (the edges of a stroke, a shadow with spread) has the same arc with
//! another radius and starts as far beyond it as before: [`Corners::with_radii`].
use kurbo::{BezPath, CubicBez, ParamCurve, Point, Rect, Size};

/// `[rx, ry]` of each corner, clockwise from the top left.
pub type Radii = [[f64; 2]; 4];

/// The control of a cubic that stands for a quarter of a circle.
const K: f64 = 0.552_284_8;

/// Less smoothing than this moves nothing by a hundredth of a pixel at any radius.
const LEAST: f64 = 1e-3;

/// Shorter lines between two corners come from rounding.
const NO_LINE: f64 = 1e-6;

/// How the corners of a box are cut, clockwise from the top left.
///
/// Painters ask for every box of every frame: what round corners need is inlined there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    radii: Radii,
    smooth: [Smooth; 4],
}

/// The smoothing of one corner, all 0 for a round or a square one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Smooth {
    /// 0..1, what is left of the authored one where an edge is too short.
    amount: f64,
    /// How far beyond its radius the corner starts, on both edges.
    ease: f64,
}

/// What a smoothed corner lacks of a round one beside one of its edges; there is the same beside the
/// other one. That is small and thin: a blur shows no more of it than this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sliver {
    pub area: f64,
    /// The distance of its middle from the corner of the box, along the edge.
    pub along: f64,
    /// The distance of its middle from the edge.
    pub inside: f64,
    /// The variance of its area along the edge.
    pub variance: f64,
}

impl Sliver {
    /// Of a corner whose arc has the radius `r`, with [`Corners::curve`].
    fn of(r: f64, curve: [[f64; 2]; 10]) -> Self {
        /// Parts of the cubic from the edge to the arc.
        const STEPS: usize = 24;
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| Point::from((curve[i][0], curve[i][1])));
        let cubic = CubicBez::new(a, b, c, d);
        let points: [Point; STEPS + 1] =
            std::array::from_fn(|i| cubic.eval(i as f64 / STEPS as f64));
        // Strips across the edge: their area, where they are, and their middle.
        let strips = points.windows(2).map(|ends| {
            let middle = ends[0].midpoint(ends[1]);
            let short = (r - middle.x).max(0.0);
            let round = r - (r * r - short * short).max(0.0).sqrt();
            let area = (middle.y - round) * (ends[0].x - ends[1].x);
            (area.max(0.0), middle.x, (middle.y + round) / 2.0)
        });
        let sum = |of: &dyn Fn((f64, f64, f64)) -> f64| strips.clone().map(of).sum::<f64>();
        let area = sum(&|(area, ..)| area).max(f64::MIN_POSITIVE);
        let along = sum(&|(area, x, _)| area * x) / area;
        Self {
            area,
            along,
            inside: sum(&|(area, _, y)| area * y) / area,
            variance: sum(&|(area, x, _)| area * (x - along).powi(2)) / area,
        }
    }
}

/// The edges of a box: the corners at their ends, and which of `[width, height]` they are.
const EDGES: [([usize; 2], usize); 4] = [([0, 1], 0), ([2, 3], 0), ([0, 3], 1), ([1, 2], 1)];

impl Corners {
    /// Of a box of `size`. Radii that overlap shrink by one factor, as in CSS. What an edge then
    /// has no room for is taken off the smoothing, from both of its corners alike; what one of
    /// them cannot use, because its other edge is shorter still, the other one gets.
    #[inline]
    pub fn new(size: Size, radii: [f64; 4], smoothing: f64) -> Self {
        let round = Self::round(radii.map(|r| [r; 2]));
        let f = round.overlap(size);
        let radii = radii.map(|r| [r * f.max(0.0); 2]);
        let round = Self::round(radii);
        if smoothing >= LEAST {
            return round.smoothed(size, smoothing.min(1.0));
        }
        round
    }

    fn smoothed(self, size: Size, smoothing: f64) -> Self {
        let amounts = self.shares(size, smoothing);
        let smooth = |i: usize| match amounts[i] >= LEAST {
            true => Smooth {
                amount: amounts[i],
                ease: amounts[i] * self.radii[i][0],
            },
            false => Smooth::default(),
        };
        Self {
            radii: self.radii,
            smooth: std::array::from_fn(smooth),
        }
    }

    /// Without smoothing.
    #[inline]
    pub fn round(radii: Radii) -> Self {
        Self {
            radii,
            smooth: [Smooth::default(); 4],
        }
    }

    #[inline]
    pub fn radii(&self) -> Radii {
        self.radii
    }

    /// The same corners on an outline at a distance, where they have `radii`. One without a radius
    /// is square.
    #[inline]
    pub fn with_radii(&self, radii: Radii) -> Self {
        let smooth = |i: usize| match radii[i][0] > 0.0 && radii[i][1] > 0.0 {
            true => self.smooth[i],
            false => Smooth::default(),
        };
        Self {
            radii,
            smooth: std::array::from_fn(smooth),
        }
    }

    /// The same corners, with a plain arc where `is` says so of one.
    pub fn round_where(&self, is: impl Fn([f64; 2]) -> bool) -> Self {
        let mut smooth = self.smooth;
        for (smooth, radii) in smooth.iter_mut().zip(self.radii) {
            if is(radii) {
                *smooth = Smooth::default();
            }
        }
        Self { smooth, ..*self }
    }

    /// Whether any corner is more than round or square.
    #[inline]
    pub fn is_smooth(&self) -> bool {
        self.smooth.iter().any(|smooth| smooth.amount > 0.0)
    }

    /// What is left of the smoothing at each corner.
    pub fn smoothing(&self) -> [f64; 4] {
        self.smooth.map(|smooth| smooth.amount)
    }

    /// The largest radius.
    pub fn largest(&self) -> f64 {
        self.radii.iter().flatten().fold(0.0, |m, &v| v.max(m))
    }

    /// The most that a corner takes of an edge. A box with round corners of this radius lies within
    /// the outline.
    pub fn reach(&self) -> f64 {
        let each = self.radii.iter().zip(&self.smooth);
        each.fold(0.0, |most, (r, smooth)| {
            most.max(r[0].max(r[1]) + smooth.ease)
        })
    }

    /// How far the outline is, at the most, from the one with round corners of the same radii. It is
    /// off only near the ends of the arcs, and always inside.
    pub fn from_round(&self) -> f64 {
        let widest = |smooth: &Smooth| 0.036 * smooth.amount * smooth.ease;
        self.smooth.iter().map(widest).fold(0.0, f64::max)
    }

    /// What lies between the corner that starts furthest from its arc and that arc, along one of its
    /// edges. `None` when there is nothing.
    pub fn sliver(&self) -> Option<Sliver> {
        let furthest = |a: usize, b: usize| {
            if self.smooth[b].ease > self.smooth[a].ease {
                b
            } else {
                a
            }
        };
        let i = (0..4).fold(0, furthest);
        let (is_smooth, r) = (self.smooth[i].amount > 0.0, self.radii[i][0]);
        (is_smooth && r > 0.0).then(|| Sliver::of(r, self.curve(i)))
    }

    /// How far a filled outline and the one with round corners of the same radii are apart at the most,
    /// as a part of full strength, when both are blurred with the standard deviation `sigma`: slivers as
    /// wide as [`Corners::from_round`] and about as long as the corners' easing.
    pub fn from_round_blurred(&self, sigma: f64) -> f64 {
        let ease = self.ease();
        let line = self.from_round() / (sigma * std::f64::consts::TAU.sqrt());
        line.min(1.0) * ease / (ease + 1.2 * sigma)
    }

    /// What is left of [`Corners::from_round_blurred`] when the area, middle and variance of
    /// [`Corners::sliver`] are taken into account, for each corner as large as its radius is.
    pub fn from_slivers_blurred(&self, sigma: f64) -> f64 {
        let largest = self.largest();
        let ease = self.ease();
        // The others are the same shape, unless their edges have no room for that.
        let same = |(r, smooth): (&[f64; 2], &Smooth)| {
            (smooth.ease * largest - ease * r[0]).abs() <= 0.05 * ease * largest
        };
        let left = match self.radii.iter().zip(&self.smooth).all(same) {
            true => (0.022 * ease / sigma).min(1.0),
            false => 1.0,
        };
        left * self.from_round_blurred(sigma)
    }

    fn ease(&self) -> f64 {
        self.smooth.iter().fold(0.0, |most, s| most.max(s.ease))
    }

    /// Corners for a box of `size` that they may be too large for.
    #[inline]
    pub fn reduced(&self, size: Size) -> Self {
        let f = self.overlap(size).max(0.0);
        let radii = self.radii.map(|r| [r[0] * f, r[1] * f]);
        if self.is_smooth() {
            return self.reduced_smooth(size, f, radii);
        }
        Self::round(radii)
    }

    fn reduced_smooth(&self, size: Size, f: f64, radii: Radii) -> Self {
        let mut left = [f; 4];
        for (ends, axis) in EDGES {
            let room = length(size, axis) - ends.map(|i| radii[i][axis]).iter().sum::<f64>();
            let need: f64 = ends.map(|i| self.smooth[i].ease * f).iter().sum();
            if need > room {
                let share = f * (room / need).max(0.0);
                for i in ends {
                    left[i] = left[i].min(share);
                }
            }
        }
        let smooth = std::array::from_fn(|i| {
            // The arc of a corner that only gets smaller stays as it is.
            let Smooth { amount, ease } = self.smooth[i];
            let amount = amount * if f > 0.0 { left[i] / f } else { 0.0 };
            match amount >= LEAST {
                true => Smooth {
                    amount,
                    ease: ease * left[i],
                },
                false => Smooth::default(),
            }
        });
        Self { radii, smooth }.with_radii(radii)
    }

    /// The factor by which CSS shrinks all radii, so that no two overlap.
    #[inline]
    fn overlap(&self, size: Size) -> f64 {
        let mut f = 1.0_f64;
        for ([a, b], axis) in EDGES {
            let sum = self.radii[a][axis] + self.radii[b][axis];
            if sum > 0.0 {
                f = f.min(length(size, axis) / sum);
            }
        }
        f
    }

    /// How much of `smoothing` each corner can have: the edge with the least room decides for its
    /// two corners first.
    fn shares(&self, size: Size, smoothing: f64) -> [f64; 4] {
        let mut shares = self.radii.map(|r| (r[0] <= 0.0).then_some(0.0));
        for _ in 0..EDGES.len() {
            let mut least = (smoothing, None);
            for (ends, axis) in EDGES {
                let (mut room, mut need) = (length(size, axis), 0.0);
                for i in ends {
                    let radius = self.radii[i][axis];
                    match shares[i] {
                        Some(share) => room -= (1.0 + share) * radius,
                        None => need += radius,
                    }
                }
                let share = (room / need - 1.0).max(0.0);
                if need > 0.0 && share < least.0 {
                    least = (share, Some(ends));
                }
            }
            let (share, Some(ends)) = least else { break };
            for i in ends {
                shares[i].get_or_insert(share);
            }
        }
        shares.map(|share| share.unwrap_or(smoothing))
    }

    /// Appends the closed outline of `b`, clockwise; nothing for an empty rect.
    #[inline]
    pub fn append(&self, p: &mut BezPath, b: Rect) {
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return;
        }
        if self.is_smooth() {
            self.append_smooth(p, b);
            return;
        }
        let [a, c, d, e] = self.radii;
        let (x, y, right, bottom) = (b.x0, b.y0, b.x1, b.y1);
        p.move_to((x + a[0], y));
        p.line_to((right - c[0], y));
        p.curve_to(
            (right - c[0] + c[0] * K, y),
            (right, y + c[1] - c[1] * K),
            (right, y + c[1]),
        );
        p.line_to((right, bottom - d[1]));
        p.curve_to(
            (right, bottom - d[1] + d[1] * K),
            (right - d[0] + d[0] * K, bottom),
            (right - d[0], bottom),
        );
        p.line_to((x + e[0], bottom));
        p.curve_to(
            (x + e[0] - e[0] * K, bottom),
            (x, bottom - e[1] + e[1] * K),
            (x, bottom - e[1]),
        );
        p.line_to((x, y + a[1]));
        p.curve_to(
            (x, y + a[1] - a[1] * K),
            (x + a[0] - a[0] * K, y),
            (x + a[0], y),
        );
        p.close_path();
    }

    fn append_smooth(&self, p: &mut BezPath, b: Rect) {
        // Where each corner is and which way is into the box. A path clockwise comes to the top
        // left and the bottom right along y, and to the others along x.
        let places = [
            (Point::new(b.x0, b.y0), [1.0, 1.0]),
            (Point::new(b.x1, b.y0), [-1.0, 1.0]),
            (Point::new(b.x1, b.y1), [-1.0, -1.0]),
            (Point::new(b.x0, b.y1), [1.0, -1.0]),
        ];
        // A border that is wider than the radius on one side leaves the other one, and nothing to
        // draw between them.
        let is_square = |i: usize| self.radii[i].iter().any(|r| *r <= 0.0);
        let points = |i: usize| {
            let (corner, inward) = places[i];
            let place =
                |[u, v]: [f64; 2]| Point::new(corner.x + inward[0] * u, corner.y + inward[1] * v);
            match is_square(i) {
                true => [corner; 10],
                false => self.curve(i).map(place),
            }
        };
        let mut at = points(0)[0];
        p.move_to(at);
        for i in [1, 2, 3, 0] {
            let mut points = points(i);
            if i % 2 == 0 {
                points.reverse();
            }
            if at.distance(points[0]) > NO_LINE {
                p.line_to(points[0]);
            }
            at = points[9];
            // A square corner is one point, a round one only has the arc.
            let parts = if is_square(i) {
                0..0
            } else if self.smooth[i].amount > 0.0 {
                0..3
            } else {
                1..2
            };
            for part in parts.map(|part| 3 * part) {
                let [from, c, d, to] = [0, 1, 2, 3].map(|k| points[part + k]);
                // The arc of a fully smoothed corner.
                if from.distance(to) > NO_LINE {
                    p.curve_to(c, d, to);
                }
            }
        }
        p.close_path();
    }

    /// Corner `i` from its edge along x to the one along y: the 10 points of three cubics, as
    /// distances from the edges.
    fn curve(&self, i: usize) -> [[f64; 2]; 10] {
        let ([rx, ry], Smooth { amount, ease }) = (self.radii[i], self.smooth[i]);
        let angle = std::f64::consts::FRAC_PI_4 * amount;
        let (sin, cos) = angle.sin_cos();
        // tan(angle / 2)
        let tangent = sin / (1.0 + cos);
        // From an edge to the arc, as distances along that edge.
        let lead = |r: f64| {
            let (start, end) = (r + ease, r * (1.0 - tangent));
            [start, start + (end - start) * 2.0 / 3.0, end]
        };
        let ([x0, x1, x2], [y0, y1, y2]) = (lead(rx), lead(ry));
        // The arc, and the controls of a cubic for it.
        let part = 4.0 / 3.0 * ((std::f64::consts::FRAC_PI_2 - 2.0 * angle) / 4.0).tan();
        let from = [rx * (1.0 - sin), ry * (1.0 - cos)];
        let to = [rx * (1.0 - cos), ry * (1.0 - sin)];
        [
            [x0, 0.0],
            [x1, 0.0],
            [x2, 0.0],
            from,
            [from[0] - part * rx * cos, from[1] + part * ry * sin],
            [to[0] + part * rx * sin, to[1] - part * ry * cos],
            to,
            [0.0, y2],
            [0.0, y1],
            [0.0, y0],
        ]
    }

    /// How many path elements [`Corners::append`] adds at most.
    #[inline]
    pub fn elements(&self) -> usize {
        if self.is_smooth() {
            18
        } else {
            10
        }
    }

    /// The outline of `b`.
    #[inline]
    pub fn path(&self, b: Rect) -> BezPath {
        let mut p = BezPath::with_capacity(self.elements());
        self.append(&mut p, b);
        p
    }
}

fn length(size: Size, axis: usize) -> f64 {
    [size.width, size.height][axis]
}

#[cfg(test)]
#[path = "corners_tests.rs"]
mod tests;
