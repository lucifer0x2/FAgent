//! What is behind a box as a pane of glass shows it: flat in the middle, with a round edge that bends the
//! light, a little more of the blue than of the red, and on which a light falls.
//!
//! The edge is a lens: what is seen there comes from further inside the box, the more so the nearer to the
//! outline. Nothing comes from beside the box, so its picture needs no more than what is behind it.
use super::make::Canvas;
use super::sampled::Sampled;
use crate::effects::bent;
use crate::geometry::Corners;
use fagent_layout::Glass;
use vello_common::kurbo::{PathEl, Point, Rect};

/// Of the lit line along the outline, px: it fades in the inner half.
const LINE: f64 = 1.5;

/// How dark it is where no light falls on it.
const SHADE: f64 = 0.2;

/// The light on the side that it does not come from: it has gone through the glass and meets its edge
/// from inside.
const OPPOSITE: f64 = 0.6;

/// Directions from an edge to the next one that a smoothed corner is looked at from.
const DIRECTIONS: usize = 33;

/// A corner that is no part of a circle: how far the lines that touch it are from the corner of the box,
/// by direction.
type Smoothed = [f64; DIRECTIONS];

/// The outline of the box and distances from it.
struct Outline {
    area: Rect,
    /// Radii clockwise from the top left, and how far from that corner of the box the outline is no straight
    /// line any more.
    radii: [f64; 4],
    reaches: [f64; 4],
    smoothed: Option<Box<Smooth>>,
}

struct Smooth {
    corners: [Smoothed; 4],
    directions: [[f64; 2]; DIRECTIONS],
}

/// The nearest point of an outline: how far away it is, and the direction out of the box there.
#[derive(Clone, Copy)]
struct Edge {
    distance: f64,
    out: [f64; 2],
}

/// The direction of a corner's line number `i`: 0 is that of a side, and the last one that of the top or
/// the bottom. There are more of them near those, where a smoothed corner hardly turns.
fn direction(i: f64) -> [f64; 2] {
    use std::f64::consts::{FRAC_PI_4, PI};
    let angle = FRAC_PI_4 * (1.0 - (PI * i / (DIRECTIONS - 1) as f64).cos());
    let (sin, cos) = angle.sin_cos();
    [cos, sin]
}

impl Outline {
    fn new(area: Rect, corners: Corners) -> Self {
        let smoothed = corners.is_smooth().then(|| {
            // Points of the whole outline, each counted from all four corners.
            let mut points: Vec<Point> = Vec::new();
            vello_common::kurbo::flatten(corners.path(area), 0.01, |el| {
                if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el {
                    points.push(p);
                }
            });
            let directions = std::array::from_fn(|i| direction(i as f64));
            let corner = |k: usize| -> Smoothed {
                directions.map(|[x, y]| {
                    let from = points.iter().map(|p| {
                        let [a, b] = folded(area, k, [p.x, p.y]);
                        a * x + b * y
                    });
                    from.fold(f64::MAX, f64::min)
                })
            };
            Box::new(Smooth {
                corners: std::array::from_fn(corner),
                directions,
            })
        });
        let radii = corners.radii().map(|[r, _]| r);
        let smoothing = corners.smoothing();
        Self {
            area,
            radii,
            reaches: std::array::from_fn(|k| radii[k] * (1.0 + smoothing[k])),
            smoothed,
        }
    }

    /// The outline with round corners, rounder where a radius is less than `least` and there is room.
    fn at_least(&self, least: f64) -> Self {
        let (width, height) = (self.area.width(), self.area.height());
        let radii = std::array::from_fn(|k| {
            // The corners at the other ends of its edges: across, and up or down.
            let room = (width - self.radii[k ^ 1]).min(height - self.radii[3 - k]);
            self.radii[k].max(least.min(room))
        });
        Self {
            area: self.area,
            radii,
            reaches: radii,
            smoothed: None,
        }
    }

    /// For a place in the box.
    #[inline]
    fn edge(&self, at: [f64; 2]) -> Edge {
        let mut nearest = Edge {
            distance: f64::MAX,
            out: [0.0; 2],
        };
        for k in 0..4 {
            let [a, b] = folded(self.area, k, at);
            let near = |distance: f64, [x, y]: [f64; 2]| Edge {
                distance,
                out: [
                    if k == 1 || k == 2 { x } else { -x },
                    if k >= 2 { y } else { -y },
                ],
            };
            if a < self.reaches[k] && b < self.reaches[k] {
                let (distance, out) = self.corner(k, [a, b]);
                return near(distance, out);
            }
            if a < nearest.distance {
                nearest = near(a, [1.0, 0.0]);
            }
            if b < nearest.distance {
                nearest = near(b, [0.0, 1.0]);
            }
        }
        nearest
    }

    /// For a place that is `a` and `b` from the edges that meet in corner `k`, whose part of the outline is
    /// the nearest one, and out towards that corner.
    #[inline]
    fn corner(&self, k: usize, [a, b]: [f64; 2]) -> (f64, [f64; 2]) {
        if let Some(smooth) = &self.smoothed {
            let lines = &smooth.corners[k];
            let from = |i: usize| {
                let [x, y] = smooth.directions[i];
                a * x + b * y - lines[i]
            };
            let all: [f64; DIRECTIONS] = std::array::from_fn(from);
            let least = (0..DIRECTIONS).fold(0, |m, i| if all[i] < all[m] { i } else { m });
            let i = least.clamp(1, DIRECTIONS - 2);
            // The least of the parabola through it and those beside it.
            let (before, here, after) = (all[i - 1], all[i], all[i + 1]);
            let bend = before - 2.0 * here + after;
            let by = if bend > 1e-9 {
                (before - after) / (2.0 * bend)
            } else {
                0.0
            };
            let by = by.clamp(-1.0, 1.0);
            let distance = here - 0.25 * (before - after) * by;
            return (distance, direction(i as f64 + by));
        }
        let r = self.radii[k];
        let (x, y) = (r - a, r - b);
        let length = (x * x + y * y).sqrt().max(1e-9);
        (r - length, [x / length, y / length])
    }
}

/// How far `at` is from the two edges of the box that meet in its corner `k`.
#[inline]
fn folded(area: Rect, k: usize, [x, y]: [f64; 2]) -> [f64; 2] {
    [
        if k == 1 || k == 2 {
            area.x1 - x
        } else {
            x - area.x0
        },
        if k >= 2 { area.y1 - y } else { y - area.y0 },
    ]
}

/// How much light the edge gives a pixel: what falls on the round edge, as [`Edge`] says how far in that is, and
/// what the line along the outline adds to that and takes away.
struct Shares {
    part: f64,
    line: f64,
    /// Of the line, beyond `glow` times the part.
    over: f64,
}

/// The mean over a pixel that reaches `half` as far in both directions from `distance`, of an edge that is `depth`
/// wide and glows by `glow`. A pixel that is wider than the line has a part of it, wherever its middle is.
fn shares(distance: f64, half: f64, depth: f64, glow: f64) -> Shares {
    let mean =
        |sum: &dyn Fn(f64) -> f64| (sum(distance + half) - sum(distance - half)) / (2.0 * half);
    // Each is the area below a curve up to there: outside of the box they go on as they are at the outline.
    let part = mean(&|to| match to.clamp(0.0, depth) {
        _ if depth <= 0.0 => 0.0,
        inside => to.min(0.0) + depth / 4.0 * (1.0 - (1.0 - inside / depth).powi(4)),
    });
    // It is whole in the outer half of the line, and `least` is left out of it.
    let above = |least: f64| {
        let ends = LINE * (1.0 - least / 2.0);
        mean(&move |to| {
            let slope = (to.min(ends) - LINE / 2.0).max(0.0);
            (1.0 - least) * to.min(LINE / 2.0) + slope * (1.0 - least - slope / LINE)
        })
    };
    Shares {
        part,
        line: above(0.0),
        over: above(glow),
    }
}

/// The pixels of `canvas` with a box as a pane of `glass`. `behind` is what is there, blurred already;
/// without it only the light is seen. Where the glass changes nothing, the pixels are empty: that is seen
/// itself, as sharp as it is. If they are `coarse`, each has the mean of the light that falls on it.
pub(super) fn seen(
    canvas: &Canvas,
    (area, corners): (Rect, Corners),
    glass: &Glass,
    behind: Option<&Sampled>,
    is_coarse: bool,
) -> Vec<u8> {
    let (grid, (width, height)) = (canvas.grid(Point::ORIGIN), canvas.pixels_of());
    let depth = f64::from(glass.depth).min(area.width().min(area.height()) / 2.0);
    let outline = Outline::new(area, corners);
    // An edge that is wider than a corner is round would have a crease from there on.
    let lens = outline.at_least(depth);
    let shrunk = if glass.depth > 0.0 {
        depth / f64::from(glass.depth)
    } else {
        0.0
    };
    let bent = bent(glass).map(|by| by * shrunk);
    let frosted = glass.radius > 0.0;
    let light = Light::new(glass);
    // The outline is within this of that of the lens, or further out.
    let near = LINE + corners.from_round();
    let half = |out: [f64; 2]| {
        let [x, y] = grid.pixel;
        (out[0].abs() * x + out[1].abs() * y) / 2.0
    };
    let reach = if is_coarse { half([1.0, 1.0]) } else { 0.0 };
    let (width, height) = (width as usize, height as usize);
    let mut rows = behind.map(|behind| behind.rows(grid, width));
    let mut out = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        if let Some(rows) = rows.as_mut().filter(|_| frosted) {
            rows.go(grid.at(0, row)[1]);
        }
        for column in 0..width {
            let at = grid.at(column, row);
            let edge = lens.edge(at);
            // How much is bent here, and lit: from the outline to where the glass is flat.
            let part = match edge.distance.max(0.0) < depth {
                true => (1.0 - edge.distance.max(0.0) / depth).powi(3),
                false => 0.0,
            };
            let mut color = match (behind, &rows) {
                (Some(behind), _) if bent[1] * part > 0.0 => {
                    let from = |by: f64| {
                        let by = by * part;
                        behind.at([at[0] - edge.out[0] * by, at[1] - edge.out[1] * by])
                    };
                    let color = match (bent[2] - bent[0]) * part < STILL {
                        true => from(bent[1]),
                        false => dispersed(
                            bent.map(from),
                            [0, 1].map(|k| from((bent[k] + bent[k + 1]) / 2.0)),
                        ),
                    };
                    let through = if frosted {
                        1.0
                    } else {
                        (bent[1] * part).min(1.0) as f32
                    };
                    color.map(|v| v * through)
                }
                (_, Some(rows)) if frosted => rows.at(column),
                _ => [0.0; 4],
            };
            let mut lit = light.glow(edge) * part;
            if edge.distance < near + reach {
                let edge = outline.edge(at);
                let (line, bright, dark);
                if is_coarse {
                    let shares = shares(edge.distance, half(edge.out), depth, light.glow);
                    line = shares.line;
                    (_, dark) = light.line(edge);
                    bright =
                        light.strength * light.on(edge) * (light.glow * shares.part + shares.over);
                } else {
                    line = (2.0 * (1.0 - edge.distance / LINE)).clamp(0.0, 1.0);
                    let lines = light.line(edge);
                    (bright, dark) = (lines.0 * line, lines.1);
                }
                if line > 0.0 {
                    color = color.map(|v| v * (1.0 - (dark * line) as f32));
                    color[3] = (color[3] + (255.0 - color[3]) * (dark * line) as f32).min(255.0);
                    lit = lit.max(bright);
                }
            }
            let lit = lit as f32;
            out.extend_from_slice(&color.map(|v| (v + (255.0 - v) * lit + 0.5) as u8));
        }
    }
    out
}

/// Colors that are less than this apart are one, px.
const STILL: f64 = 0.25;

/// The colors of a spectrum from red to blue, from where each of them comes: `ends` are those of the
/// three channels, and `between` halfway from one to the next. Three pictures alone would be seen as three.
fn dispersed([red, green, blue]: [[f32; 4]; 3], [orange, cyan]: [[f32; 4]; 2]) -> [f32; 4] {
    let mean = |k: usize| (red[k] + orange[k] + green[k] + cyan[k] + blue[k]) / 5.0;
    let r = (2.0 * red[0] + orange[0]) / 3.0;
    let g = (orange[1] + 2.0 * green[1] + cyan[1]) / 4.0;
    let b = (cyan[2] + 2.0 * blue[2]) / 3.0;
    // No channel is more than the alpha.
    [r, g, b, mean(3).max(r).max(g).max(b)]
}

struct Light {
    strength: f64,
    /// Where it comes from.
    from: [f64; 2],
    /// How much of it comes from all around, and how much of that goes into the box.
    splay: f64,
    glow: f64,
}

impl Light {
    fn new(glass: &Glass) -> Self {
        let (sin, cos) = f64::from(glass.light_angle).to_radians().sin_cos();
        let splay = f64::from(glass.splay);
        Self {
            strength: glass.light_intensity.into(),
            from: [sin, -cos],
            splay,
            glow: 0.4 * splay,
        }
    }

    /// How much falls on an edge that faces that way.
    fn on(&self, edge: Edge) -> f64 {
        let towards = edge.out[0] * self.from[0] + edge.out[1] * self.from[1];
        let side = if towards < 0.0 { OPPOSITE } else { 1.0 };
        let straight = side * towards.abs().powi(3);
        let around = (1.0 + OPPOSITE) / 2.0 + (1.0 - OPPOSITE) / 2.0 * towards;
        straight + (around - straight) * self.splay
    }

    /// Of white at the outline, away from which it fades.
    fn glow(&self, edge: Edge) -> f64 {
        self.strength * self.glow * self.on(edge)
    }

    /// Of white and of black on the line along the outline: what is not lit is a little darker, or a pane on
    /// a white ground would have no outline.
    fn line(&self, edge: Edge) -> (f64, f64) {
        let on = self.on(edge);
        (self.strength * on, self.strength * SHADE * (1.0 - on))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello_common::kurbo::{ParamCurve, ParamCurveNearest, Shape, Size};

    /// Against the nearest point of the path itself.
    #[test]
    fn an_edge_is_as_far_as_the_outline_and_faces_it() {
        let area = Rect::new(10.0, 20.0, 210.0, 140.0);
        for (radii, smoothing) in [
            ([0.0; 4], 0.0),
            ([30.0; 4], 0.0),
            ([60.0, 0.0, 12.0, 30.0], 0.0),
            ([30.0; 4], 0.6),
            ([50.0, 5.0, 20.0, 0.0], 1.0),
        ] {
            let corners = Corners::new(Size::new(200.0, 120.0), radii, smoothing);
            let outline = Outline::new(area, corners);
            let path = corners.path(area);
            for (x, y) in (0..40).flat_map(|y| (0..67).map(move |x| (x, y))) {
                let at = Point::new(11.0 + 3.0 * f64::from(x), 21.0 + 3.0 * f64::from(y));
                let edge = outline.edge([at.x, at.y]);
                if path.winding(at) == 0 || edge.distance > 12.0 {
                    continue;
                }
                let nearest = path.segments().map(|part| {
                    let found = part.nearest(at, 1e-6);
                    (found.distance_sq, part.eval(found.t))
                });
                let (far, point) = nearest.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                let far = far.sqrt();
                let case = format!("{radii:?}, {smoothing}, {at:?}: {far}, {}", edge.distance);
                assert!((edge.distance - far).abs() < 0.05, "{case}");
                // Close to the middle between two edges it may be either.
                let out = (point - at) / far.max(1e-9);
                let along = out.x * edge.out[0] + out.y * edge.out[1];
                let rival = path.segments().filter(|part| {
                    let other = part.nearest(at, 1e-6);
                    let apart = part.eval(other.t).distance(point);
                    other.distance_sq.sqrt() < far + 0.2 && apart > 0.5
                });
                assert!(
                    far < 0.5 || along > 0.99 || rival.count() > 0,
                    "{case}: {along}"
                );
            }
        }
    }
}
