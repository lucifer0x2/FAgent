//! What is behind a box as a pane of glass shows it: flat in the middle, with a round edge that bends the
//! light, a little more of the blue than of the red, and on which a light falls.
//!
//! The edge is a lens: what is seen there comes from further inside the box, the more so the nearer to the
//! outline. Nothing comes from beside the box, so its picture needs no more than what is behind it.
use super::make::Canvas;
use super::sampled::Sampled;
use crate::effects::bent;
use crate::geometry::Radii;
use fagent_layout::Glass;
use vello_common::kurbo::{Point, Rect};

/// Of the lit line along the outline, px: it fades in the inner half.
const LINE: f64 = 1.5;

/// How dark it is where no light falls on it.
const SHADE: f64 = 0.2;

/// The light on the side that it does not come from: it has gone through the glass and meets its edge
/// from inside.
const OPPOSITE: f64 = 0.6;

/// The outline of the box and distances from it.
struct Outline {
    area: Rect,
    /// Clockwise from the top left.
    radii: [f64; 4],
}

/// The nearest point of an outline: how far away it is, and the direction out of the box there.
#[derive(Clone, Copy)]
struct Edge {
    distance: f64,
    out: [f64; 2],
}

impl Outline {
    fn new(area: Rect, corners: Radii) -> Self {
        let radii = corners.map(|[r, _]| r);
        Self { area, radii }
    }

    /// The outline, rounder where a radius is less than `least` and there is room.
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
            if a < self.radii[k] && b < self.radii[k] {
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

/// The pixels of `canvas` with `area` as a pane of `glass`. `behind` is what is there, blurred already;
/// without it only the light is seen. Where the glass changes nothing, the pixels are empty: that is seen
/// itself, as sharp as it is.
pub(super) fn seen(
    canvas: &Canvas,
    area: Rect,
    corners: Radii,
    glass: &Glass,
    behind: Option<&Sampled>,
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
            // The outline is that of the lens, or further out.
            if edge.distance < LINE {
                let edge = outline.edge(at);
                let line = (2.0 * (1.0 - edge.distance / LINE)).clamp(0.0, 1.0);
                if line > 0.0 {
                    let (bright, dark) = light.line(edge);
                    color = color.map(|v| v * (1.0 - (dark * line) as f32));
                    color[3] = (color[3] + (255.0 - color[3]) * (dark * line) as f32).min(255.0);
                    lit = lit.max(bright * line);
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
    use crate::geometry;
    use vello_common::kurbo::{ParamCurve, ParamCurveNearest, Shape};

    /// Against the nearest point of the path itself.
    #[test]
    fn an_edge_is_as_far_as_the_outline_and_faces_it() {
        let area = Rect::new(10.0, 20.0, 210.0, 140.0);
        for radii in [[0.0; 4], [30.0; 4], [60.0, 0.0, 12.0, 30.0]] {
            let corners = radii.map(|r| [r, r]);
            let outline = Outline::new(area, corners);
            let path = geometry::rounded(area, corners);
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
                let case = format!("{radii:?}, {at:?}: {far}, {}", edge.distance);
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
