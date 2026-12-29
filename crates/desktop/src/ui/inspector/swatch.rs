//! The color or gradient beside a paint's name.
use super::value::{Rgba, Swatch};
use egui::{pos2, Color32, Painter, Rect, Stroke, StrokeKind};

/// The width of a stroke around a fill.
const STROKE: f32 = 4.0;
const BORDER: Color32 = Color32::from_rgb(0xd7, 0xdb, 0xdf);

/// A small square with the paint in it, on `frame`.
pub(super) fn swatch(painter: &Painter, frame: Rect, swatch: &Swatch) {
    // Under the middle of the border, so that its outer edge stays clean.
    let rect = frame.shrink(0.5);
    const RADIUS: f32 = 4.5;
    let color = |[r, g, b, a]: Rgba| Color32::from_rgba_unmultiplied(r, g, b, a);
    match swatch {
        Swatch::Solid(rgba) => {
            painter.rect_filled(rect, RADIUS, color(*rgba));
        }
        Swatch::Shape { fill, stroke } => {
            if let Some(fill) = fill {
                painter.rect_filled(rect, RADIUS, color(*fill));
            }
            if let Some(stroke) = stroke {
                let ring = Stroke::new(STROKE, color(*stroke));
                painter.rect_stroke(rect, RADIUS, ring, StrokeKind::Inside);
            }
        }
        Swatch::Gradient(stops) => {
            // Bands of half a point, shorter where the corners are round.
            let bands = (rect.height() * 2.0) as usize;
            for band in 0..bands {
                let y = (band as f32 + 0.5) / 2.0;
                let edge = y.min(rect.height() - y);
                let from_center = (RADIUS - edge).max(0.0);
                let inset = RADIUS - (RADIUS * RADIUS - from_center * from_center).sqrt();
                let band = Rect::from_min_max(
                    pos2(rect.left() + inset, rect.top() + y - 0.25),
                    pos2(rect.right() - inset, rect.top() + y + 0.25),
                );
                painter.rect_filled(band, 0.0, color(at(stops, y / rect.height())));
            }
        }
    }
    let border = Stroke::new(1.0, BORDER);
    painter.rect_stroke(frame, 5.0, border, StrokeKind::Inside);
}

/// The color of a gradient at `t`, 0–1.
fn at(stops: &[(f32, Rgba)], t: f32) -> Rgba {
    let after = stops.iter().position(|(stop, _)| *stop >= t);
    match after {
        Some(0) => stops[0].1,
        Some(index) => {
            let ((from, a), (to, b)) = (stops[index - 1], stops[index]);
            let share = ((t - from) / (to - from).max(f32::EPSILON)).clamp(0.0, 1.0);
            std::array::from_fn(|channel| {
                egui::lerp(f32::from(a[channel])..=f32::from(b[channel]), share).round() as u8
            })
        }
        None => stops.last().map_or([0; 4], |(_, color)| *color),
    }
}

#[cfg(test)]
mod tests {
    use super::at;

    #[test]
    fn a_gradient_blends_between_its_stops() {
        let stops = [(0.2, [0, 0, 0, 255]), (0.6, [200, 100, 0, 55])];
        assert_eq!(at(&stops, 0.0), [0, 0, 0, 255]);
        assert_eq!(at(&stops, 0.4), [100, 50, 0, 155]);
        assert_eq!(at(&stops, 1.0), [200, 100, 0, 55]);
        assert_eq!(at(&[], 0.5), [0; 4]);
    }
}
