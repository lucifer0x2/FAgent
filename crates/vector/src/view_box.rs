//! The part of the plane that a vector shows, and where it goes in the node's box.
use crate::limits::MAX_COORDINATE;
use kurbo::{Affine, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBox {
    pub x: f64,
    pub y: f64,
    /// Greater than 0, also as `f32`.
    pub width: f64,
    pub height: f64,
}

impl ViewBox {
    /// Most icon sets draw on 24×24.
    pub const DEFAULT: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 24.0,
        height: 24.0,
    };

    /// Why [`ViewBox::new`] refuses something.
    pub const RULE: &'static str =
        "viewBox takes [width, height] or [x, y, width, height]; width and height must be greater than 0";

    /// `[width, height]` or `[x, y, width, height]`.
    pub fn new(values: &[f64]) -> Option<Self> {
        let (x, y, width, height) = match *values {
            [width, height] => (0.0, 0.0, width, height),
            [x, y, width, height] => (x, y, width, height),
            _ => return None,
        };
        let near = |v: f64| v.is_finite() && v.abs() <= MAX_COORDINATE;
        // Scenes keep it as `f32`, where a tiny side would be 0.
        let side = |v: f64| near(v) && v as f32 > 0.0;
        (near(x) && near(y) && side(width) && side(height)).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.x + self.width, self.y + self.height)
    }

    pub fn longest(&self) -> f64 {
        self.width.max(self.height)
    }

    /// From view box units into `bounds`: whole, as large as fits, centered, never stretched.
    /// `None` when nothing of it could be seen.
    pub fn place(&self, bounds: Rect) -> Option<Affine> {
        let scale = (bounds.width() / self.width).min(bounds.height() / self.height);
        if !scale.is_finite() || scale <= 0.0 || !bounds.is_finite() {
            return None;
        }
        let x = bounds.x0 + (bounds.width() - self.width * scale) / 2.0 - self.x * scale;
        let y = bounds.y0 + (bounds.height() - self.height * scale) / 2.0 - self.y * scale;
        Some(Affine::new([scale, 0.0, 0.0, scale, x, y]))
    }

    /// Whether `ink` reaches further out than icons do on purpose: mostly the view box is not the
    /// one the path was drawn for.
    pub fn is_left_by(&self, ink: Rect) -> bool {
        const ROOM: f64 = 0.05;
        let room = ROOM * self.longest();
        let around = self.rect().inflate(room, room);
        ink.x0 < around.x0 || ink.y0 < around.y0 || ink.x1 > around.x1 || ink.y1 > around.y1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Point;

    #[test]
    fn takes_two_or_four_numbers_with_a_size() {
        assert_eq!(ViewBox::new(&[24.0, 24.0]), Some(ViewBox::DEFAULT));
        let material = ViewBox::new(&[0.0, -960.0, 960.0, 960.0]).unwrap();
        assert_eq!(material.rect(), Rect::new(0.0, -960.0, 960.0, 0.0));
        for bad in [
            &[] as &[f64],
            &[24.0],
            &[0.0, 0.0, 24.0],
            &[0.0, 24.0],
            &[24.0, -1.0],
            &[24.0, 100_001.0],
            &[100_001.0, 0.0, 24.0, 24.0],
            &[f64::NAN, 24.0],
            &[f64::INFINITY, 24.0],
            // 0 as `f32`.
            &[1e-60, 24.0],
        ] {
            assert_eq!(ViewBox::new(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn is_shown_whole_and_centered() {
        let wide = ViewBox::new(&[120.0, 24.0]).unwrap();
        let at = wide.place(Rect::new(10.0, 20.0, 40.0, 50.0)).unwrap();
        // A quarter of the size: 30×6, in the middle of 30×30.
        assert_eq!(at * Point::ORIGIN, Point::new(10.0, 32.0));
        assert_eq!(at * Point::new(120.0, 24.0), Point::new(40.0, 38.0));
        let moved = ViewBox::new(&[0.0, -960.0, 960.0, 960.0]).unwrap();
        let at = moved.place(Rect::new(0.0, 0.0, 48.0, 24.0)).unwrap();
        let corner = at * Point::new(0.0, -960.0);
        assert!((corner - Point::new(12.0, 0.0)).hypot() < 1e-9, "{corner}");
        assert!(wide.place(Rect::new(0.0, 0.0, 30.0, 0.0)).is_none());
        assert!(wide.place(Rect::new(0.0, 0.0, f64::NAN, 9.0)).is_none());
    }

    #[test]
    fn leaving_it_by_a_twentieth_is_fine() {
        let icon = ViewBox::DEFAULT;
        assert!(!icon.is_left_by(Rect::new(-1.0, 0.0, 25.0, 24.0)));
        assert!(icon.is_left_by(Rect::new(-1.3, 0.0, 24.0, 24.0)));
        assert!(icon.is_left_by(Rect::new(0.0, -960.0, 960.0, 0.0)));
    }
}
