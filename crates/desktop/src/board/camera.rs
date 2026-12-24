//! A camera maps scene px to logical points of the canvas; the device view multiplies by the
//! window's pixels per point.
use fagent_engine_wasm::View;
use serde::{Deserialize, Serialize};

const MIN_ZOOM: f64 = 0.005;
const MAX_ZOOM: f64 = 64.0;
/// Free logical points around the content after Fit.
const FIT_MARGIN: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Logical points per scene px (1.0 = 100%).
    pub zoom: f64,
    /// Canvas position of the scene origin, logical points from the canvas top-left.
    pub x: f64,
    pub y: f64,
}

/// A rectangle of the canvas in logical points, from the canvas top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// A whole canvas.
    pub fn of((width, height): (f64, f64)) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            x: 0.0,
            y: 0.0,
        }
    }
}

impl Camera {
    /// The scene rectangle `[x, y, width, height]` centered in `area`, at 100% at most.
    pub fn fit([x, y, width, height]: [f64; 4], area: Area) -> Self {
        let room = |side: f64| (side - 2.0 * FIT_MARGIN).max(1.0);
        let zoom = (room(area.width) / width.max(1.0))
            .min(room(area.height) / height.max(1.0))
            .clamp(MIN_ZOOM, 1.0);
        Self {
            zoom,
            x: area.x + (area.width - width * zoom) / 2.0 - x * zoom,
            y: area.y + (area.height - height * zoom) / 2.0 - y * zoom,
        }
    }

    /// 100% around the canvas center.
    pub fn hundred(self, canvas: (f64, f64)) -> Self {
        let mut camera = self;
        camera.zoom_at(1.0 / self.zoom, canvas.0 / 2.0, canvas.1 / 2.0);
        camera
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }

    /// Multiplies the zoom by `factor`, keeping canvas point `(px, py)` fixed.
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64) {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let k = zoom / self.zoom;
        self.x = px - (px - self.x) * k;
        self.y = py - (py - self.y) * k;
        self.zoom = zoom;
    }

    /// The scene point under canvas point `(px, py)`.
    pub fn scene(&self, px: f64, py: f64) -> (f64, f64) {
        ((px - self.x) / self.zoom, (py - self.y) / self.zoom)
    }

    /// Canvas position of a scene point.
    pub fn canvas(&self, x: f64, y: f64) -> (f64, f64) {
        (self.x + x * self.zoom, self.y + y * self.zoom)
    }

    /// The device view for a target of `device` px at `ppp` pixels per point, with the level
    /// of detail threshold of `crate::lod`.
    pub fn view(&self, ppp: f64, device: (u32, u32), collapse_below_px: f64) -> View {
        View {
            scale: self.zoom * ppp,
            tx: self.x * ppp,
            ty: self.y * ppp,
            width: f64::from(device.0),
            height: f64::from(device.1),
            collapse_below_px,
            ..View::default()
        }
    }

    /// A saved camera that can be drawn with.
    pub fn is_valid(&self) -> bool {
        (MIN_ZOOM..=MAX_ZOOM).contains(&self.zoom) && self.x.is_finite() && self.y.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_pointer_fixed() {
        let mut camera = Camera {
            zoom: 0.5,
            x: 10.0,
            y: 20.0,
        };
        let before = camera.scene(300.0, 200.0);
        camera.zoom_at(2.0, 300.0, 200.0);
        let after = camera.scene(300.0, 200.0);
        assert!((after.0 - before.0).abs() < 1e-9 && (after.1 - before.1).abs() < 1e-9);
        assert_eq!(camera.zoom, 1.0);
        let hundred = Camera {
            zoom: 0.25,
            ..camera
        }
        .hundred((800.0, 600.0));
        assert_eq!(hundred.zoom, 1.0);
    }

    #[test]
    fn fit_centers_a_rectangle_and_never_enlarges_it() {
        let canvas = Area::of((1000.0, 1000.0));
        let camera = Camera::fit([100.0, 50.0, 4000.0, 1000.0], canvas);
        let (left, top) = camera.canvas(100.0, 50.0);
        let (right, bottom) = camera.canvas(4100.0, 1050.0);
        assert!((left - FIT_MARGIN).abs() < 1e-9 && (right - 976.0).abs() < 1e-9);
        assert!((top - (1000.0 - bottom)).abs() < 1e-9);
        assert_eq!(Camera::fit([0.0, 0.0, 10.0, 10.0], canvas).zoom, 1.0);
    }
}
