//! Tabs and cameras: each tab owns one engine `Model` and its own camera; background
//! tabs keep both and are not drawn. A camera maps scene px to logical points; the
//! device `View` multiplies by the window's pixels per point.
use fagent_engine_wasm::{Model, View};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Logical points per scene px (1.0 = 100%).
    pub zoom: f64,
    /// Screen position of scene origin, logical points from the canvas top-left.
    pub x: f64,
    pub y: f64,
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
    /// The whole `extent` (scene px) centered in a `canvas` of logical points.
    pub fn fit(extent: (f64, f64), canvas: (f64, f64)) -> Self {
        let (w, h) = (extent.0.max(1.0), extent.1.max(1.0));
        let zoom = (canvas.0 / w).min(canvas.1 / h);
        Self {
            zoom,
            x: (canvas.0 - w * zoom) / 2.0,
            y: (canvas.1 - h * zoom) / 2.0,
        }
    }

    /// 100% with scene point `at` in the canvas top-left corner.
    pub fn hundred(at: (f64, f64)) -> Self {
        Self {
            zoom: 1.0,
            x: -at.0,
            y: -at.1,
        }
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }

    /// Multiplies the zoom by `factor`, keeping canvas point `(px, py)` fixed.
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64) {
        let zoom = (self.zoom * factor).clamp(0.005, 64.0);
        let k = zoom / self.zoom;
        self.x = px - (px - self.x) * k;
        self.y = py - (py - self.y) * k;
        self.zoom = zoom;
    }

    /// Device view for a canvas of `device` px at `ppp` pixels per point. Built with
    /// `..Default::default()` so engine fields added later (Task 52 LOD) keep defaults.
    pub fn view(&self, ppp: f64, device: (u32, u32)) -> View {
        View {
            scale: self.zoom * ppp,
            tx: self.x * ppp,
            ty: self.y * ppp,
            width: f64::from(device.0),
            height: f64::from(device.1),
            ..Default::default()
        }
    }
}

pub struct Tab {
    pub title: String,
    pub model: Model,
    pub camera: Camera,
    /// Board extent in scene px and the first frame's corner (Fit / 100% buttons).
    pub extent: (f64, f64),
    pub first_frame: (f64, f64),
    pub frames: usize,
    /// Fixture screens (the CPU reference rebuilds the same board).
    pub screens: usize,
    /// Set once the first Fit was applied (needs the canvas size).
    pub placed: bool,
}

#[derive(Default)]
pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
}

impl Tabs {
    pub fn active(&self) -> Option<&Tab> {
        self.list.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.list.get_mut(self.active)
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index < self.list.len() && index != self.active {
            self.active = index;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::Camera;

    #[test]
    fn zoom_keeps_the_pointer_fixed() {
        let mut c = Camera {
            zoom: 0.5,
            x: 10.0,
            y: 20.0,
        };
        let scene = |c: &Camera, px: f64| (px - c.x) / c.zoom;
        let before = scene(&c, 300.0);
        c.zoom_at(2.0, 300.0, 200.0);
        assert!((scene(&c, 300.0) - before).abs() < 1e-9);
        assert_eq!(c.zoom, 1.0);
    }

    #[test]
    fn fit_centers_the_board() {
        let c = Camera::fit((2000.0, 1000.0), (1000.0, 1000.0));
        assert_eq!(c.zoom, 0.5);
        assert_eq!((c.x, c.y), (0.0, 250.0));
    }
}
