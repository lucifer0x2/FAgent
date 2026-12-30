//! Paints in frame-local user space; shape geometry is shared with clipping. SVG has linear and
//! radial gradients. Whatever else a paint is becomes a `<pattern>` whose one cell is as large as
//! what is painted, so that every kind is one `fill` value, for any shape.
use super::{
    elements::placed,
    geometry::shape,
    markup::num,
    stops::{self, mean},
    Bounds, Node, Writer,
};
use crate::error::{ApiError, Result};
use fagent_layout::{Gradient, ImagePaint, Paint, PaintFit, Run, Stop};
use std::f64::consts::TAU;
use std::fmt::Write;

/// A turn of a conic gradient, which SVG does not have, is this many wedges of one color, and more
/// where stops lie between them.
const WEDGES: usize = 64;

impl Writer<'_> {
    /// The box of `node` painted with `fill`, one of its fills.
    pub(super) fn paint(
        &mut self,
        out: &mut String,
        node: &Node,
        fill: &Paint,
        opacity: f64,
    ) -> Result<()> {
        if let Some(fill) = self.fill(out, fill, node.bounds, node.bounds, None)? {
            let paint = Some((fill.as_str(), opacity));
            out.push_str(&shape(node.bounds, node.radius, paint));
        }
        Ok(())
    }

    /// The `fill` attribute for `paint` in the box `b`: a color, or a reference to what is
    /// written to `out` for it. `area` holds everything that will be filled; a paint shows
    /// nothing outside it. `units` is the transform from scene px to the coordinates of what it
    /// fills, when they are others. `None` when nothing is painted.
    pub(super) fn fill(
        &mut self,
        out: &mut String,
        paint: &Paint,
        b: Bounds,
        area: Bounds,
        units: Option<&str>,
    ) -> Result<Option<String>> {
        let gradient = match paint {
            Paint::Solid(color) => return Ok(Some(color.clone())),
            Paint::Image(image) => return self.image_fill(out, image, b, area, units).map(Some),
            Paint::Made(made) => return self.made_fill(out, made, b, area, units),
            Paint::Gradient(gradient) => gradient,
        };
        let stops = gradient.stops();
        let Some(run) = gradient.run([b.width, b.height]) else {
            // Without a length there is its last stop.
            return Ok(stops.last().map(|(_, color)| color.clone()));
        };
        Ok(Some(match (gradient, run) {
            (Gradient::Diamond { .. }, _) => {
                let content = self.diamond(b, area, run, stops);
                self.pattern(out, area, units, &content)
            }
            (_, Run::Turn { center, angle }) => {
                let center = [b.x + center[0], b.y + center[1]];
                let content = conic(area, center, angle, stops);
                self.pattern(out, area, units, &content)
            }
            _ => {
                let stops: Vec<_> = stops.iter().map(as_f64).collect();
                let (kind, place) = gradient_place(b, run, units);
                self.gradient(out, kind, &place, &stops)
            }
        }))
    }

    fn gradient(
        &mut self,
        out: &mut String,
        kind: &str,
        place: &str,
        stops: &[(f64, &str)],
    ) -> String {
        let rest = format!(
            " gradientUnits=\"userSpaceOnUse\" {place} color-interpolation=\"sRGB\">{}",
            stops::markup(stops)
        );
        self.define_paint(out, "gradient", kind, &rest)
    }

    /// `content`, in frame-local px, over the cell `cell` and again beside it.
    pub(super) fn pattern(
        &mut self,
        out: &mut String,
        cell: Bounds,
        units: Option<&str>,
        content: &str,
    ) -> String {
        let placed = transform("pattern", units);
        let [x, y, width, height] = [cell.x, cell.y, cell.width, cell.height].map(num);
        // Without the view box the content would start at the corner of the cell.
        let rest = format!(
            " patternUnits=\"userSpaceOnUse\"{placed} x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" viewBox=\"{x} {y} {width} {height}\">{content}"
        );
        self.define_paint(out, "pattern", "pattern", &rest)
    }

    fn image_fill(
        &mut self,
        out: &mut String,
        paint: &ImagePaint,
        b: Bounds,
        area: Bounds,
        units: Option<&str>,
    ) -> Result<String> {
        let image = (self.images.get(&paint.asset_id))
            .ok_or_else(|| ApiError::new("RESOURCE_NOT_READY", "Image asset is not loaded"))?;
        let crop = paint.crop.as_ref().map(|c| Bounds {
            x: c.x.into(),
            y: c.y.into(),
            width: c.width.into(),
            height: c.height.into(),
        });
        let faded = |content: String| match paint.opacity {
            1.0 => content,
            opacity => format!("<g opacity=\"{}\">{content}</g>", num(opacity.into())),
        };
        let filter = self.adjust_filter(out, paint.adjust.as_deref());
        if paint.fit != PaintFit::Tile {
            let content = faded(placed(image, b, paint.fit.as_str(), crop, &filter));
            return Ok(self.pattern(out, area, units, &content));
        }
        let tile = Bounds {
            width: f64::from(image.width) * f64::from(paint.scale),
            height: f64::from(image.height) * f64::from(paint.scale),
            ..b
        };
        let content = faded(placed(image, tile, "fit", None, &filter));
        Ok(self.pattern(out, tile, units, &content))
    }

    /// In two opposite quarters the color runs along one line, so a linear gradient with its stops
    /// mirrored about the center paints both. Without antialiasing no line shows between them.
    fn diamond(&mut self, b: Bounds, area: Bounds, run: Run, stops: &[Stop]) -> String {
        let Run::Rings {
            center: [x, y],
            radii: [rx, ry],
            angle,
            ..
        } = run
        else {
            unreachable!("a diamond runs in rings")
        };
        let (cx, cy) = (b.x + x, b.y + y);
        let stops = stops.iter().map(as_f64);
        let before = stops.clone().rev().map(|(at, c)| (0.5 - at / 2.0, c));
        let mirrored: Vec<_> = before
            .chain(stops.map(|(at, c)| (0.5 + at / 2.0, c)))
            .collect();
        let far = reach([cx, cy], area) * 2.0;
        let (sin, cos) = angle.sin_cos();
        let point = |x: f64, y: f64| {
            let (x, y) = (x * cos - y * sin, x * sin + y * cos);
            format!("{} {}", num(cx + x), num(cy + y))
        };
        let place = |side: f64| {
            format!(
                "x1=\"-0.5\" y1=\"{}\" x2=\"0.5\" y2=\"{}\" gradientTransform=\"translate({} {}) rotate({}) scale({} {})\"",
                num(-0.5 * side), num(0.5 * side), num(cx), num(cy),
                num(angle.to_degrees()), num(rx), num(ry)
            )
        };
        let mut content = String::new();
        for side in [1.0, -1.0] {
            let fill = self.gradient(&mut content, "linearGradient", &place(side), &mirrored);
            let _ = write!(content, "<path shape-rendering=\"crispEdges\" d=\"");
            for far in [far, -far] {
                let _ = write!(
                    content,
                    "M{}L{}L{}L{}Z",
                    point(0.0, 0.0),
                    point(far, 0.0),
                    point(far, far * side),
                    point(0.0, far * side)
                );
            }
            let _ = write!(content, "\" fill=\"{fill}\"/>");
        }
        content
    }
}

/// The box to place `paint` in for a stroke that goes `reach` px out of the box `b` ([`Paint::is_stretched`]).
pub(super) fn over_stroke(paint: &Paint, b: Bounds, reach: f64) -> Bounds {
    match paint.is_stretched() {
        true => Bounds {
            x: b.x - reach,
            y: b.y - reach,
            width: b.width + 2.0 * reach,
            height: b.height + 2.0 * reach,
        },
        false => b,
    }
}

fn conic(area: Bounds, [cx, cy]: [f64; 2], start: f64, stops: &[Stop]) -> String {
    let stops: Vec<_> = stops.iter().map(as_f64).collect();
    let even = (0..=WEDGES).map(|i| i as f64 / WEDGES as f64);
    let mut ends: Vec<f64> = even.chain(stops.iter().map(|(at, _)| *at)).collect();
    ends.sort_by(f64::total_cmp);
    ends.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    // The chord of a wedge is nearer than its corners.
    let far = reach([cx, cy], area) * 1.01;
    let point = |at: f64| {
        let (sin, cos) = (start + at * TAU).sin_cos();
        format!("{} {}", num(cx + far * sin), num(cy - far * cos))
    };
    let mut content = String::from("<g shape-rendering=\"crispEdges\">");
    for ends in ends.windows(2) {
        let color = mean(&stops, ends[0], ends[1]);
        let _ = write!(
            content,
            "<path d=\"M{} {}L{}L{}Z\"{color}/>",
            num(cx),
            num(cy),
            point(ends[0]),
            point(ends[1])
        );
    }
    content.push_str("</g>");
    content
}

/// The attribute that places a gradient or a pattern (`of`) in other `units`.
fn transform(of: &str, units: Option<&str>) -> String {
    units.map_or(String::new(), |units| format!(" {of}Transform=\"{units}\""))
}

fn as_f64((at, color): &Stop) -> (f64, &str) {
    (f64::from(*at), color)
}

/// The distance from `center` to the farthest corner of `area`.
fn reach([x, y]: [f64; 2], area: Bounds) -> f64 {
    let far = |at: f64, from: f64, side: f64| (at - from).abs().max((from + side - at).abs());
    far(x, area.x, area.width).hypot(far(y, area.y, area.height))
}

/// The element for one of SVG's own gradients, and where it runs in the box `b`.
fn gradient_place(b: Bounds, run: Run, units: Option<&str>) -> (&'static str, String) {
    match run {
        Run::Line {
            from: [x1, y1],
            to: [x2, y2],
        } => (
            "linearGradient",
            format!(
                "x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"{}",
                num(b.x + x1),
                num(b.y + y1),
                num(b.x + x2),
                num(b.y + y2),
                transform("gradient", units)
            ),
        ),
        Run::Rings {
            center: [x, y],
            radii: [rx, ry],
            angle,
            ..
        } => {
            let turn = match angle {
                0.0 => String::new(),
                _ => format!(" rotate({})", num(angle.to_degrees())),
            };
            let placed = units.map_or(String::new(), |units| format!("{units} "));
            (
                "radialGradient",
                format!(
                    "cx=\"0\" cy=\"0\" r=\"{}\" gradientTransform=\"{placed}translate({} {}){turn} scale({} 1)\"",
                    num(ry),
                    num(b.x + x),
                    num(b.y + y),
                    num(rx / ry)
                ),
            )
        }
        Run::Turn { .. } => unreachable!("a turn is no gradient in SVG"),
    }
}
