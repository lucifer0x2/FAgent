//! A camera maps scene px to logical points of the canvas; the device view multiplies by the
//! window's pixels per point.
use fagent_engine_wasm::{Backdrop, View};
use serde::{Deserialize, Serialize};

const MIN_ZOOM: f64 = 0.005;
const MAX_ZOOM: f64 = 64.0;
/// Free logical points around the content after Fit.
const FIT_MARGIN: f64 = 24.0;
/// A node this long on screen can be made out; a shorter one is zoomed in on.
const CLEAR_SIDE: f64 = 60.0;
/// Moving to a node never zooms in past this.
const REVEAL_ZOOM: f64 = 2.0;
/// What the zoom buttons and keys multiply by.
const ZOOM_STEP: f64 = 1.25;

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
    /// The area without its top `points`.
    pub fn below(self, points: f64) -> Self {
        Self {
            y: self.y + points,
            height: (self.height - points).max(1.0),
            ..self
        }
    }

    fn center(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The largest zoom at which `width` × `height` scene px keep the margin free.
    fn fitting(self, width: f64, height: f64) -> f64 {
        let room = |side: f64| (side - 2.0 * FIT_MARGIN).max(1.0);
        (room(self.width) / width.max(1.0)).min(room(self.height) / height.max(1.0))
    }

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
    pub fn fit(content: [f64; 4], area: Area) -> Self {
        let zoom = area.fitting(content[2], content[3]).clamp(MIN_ZOOM, 1.0);
        Self::centered(content, area, zoom)
    }

    fn centered([x, y, width, height]: [f64; 4], area: Area, zoom: f64) -> Self {
        let center = area.center();
        Self {
            zoom,
            x: center.0 - (x + width / 2.0) * zoom,
            y: center.1 - (y + height / 2.0) * zoom,
        }
    }

    /// `node` centered in `area`. The zoom stays when the node is whole and clear on screen,
    /// else it changes just enough.
    pub fn reveal(self, node: [f64; 4], area: Area) -> Self {
        let [_, _, width, height] = node;
        let clear = (CLEAR_SIDE / width.max(height).max(1.0)).min(REVEAL_ZOOM);
        let zoom = self
            .zoom
            .max(clear)
            .min(area.fitting(width, height))
            .clamp(MIN_ZOOM, MAX_ZOOM);
        Self::centered(node, area, zoom)
    }

    /// The same view at `zoom`, around the center of `area`.
    pub fn zoomed(self, zoom: f64, area: Area) -> Self {
        let mut camera = self;
        let center = area.center();
        camera.zoom_at(zoom / self.zoom, center.0, center.1);
        camera
    }

    /// The zoom one step in or out from here.
    pub fn step(self, closer: bool) -> f64 {
        self.zoom * if closer { ZOOM_STEP } else { 1.0 / ZOOM_STEP }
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
            backdrop: Backdrop::Card,
            direct: true,
            widest_blur: crate::render::WIDEST_BLUR,
            whole_labels: true,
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
    }

    #[test]
    fn zoom_buttons_keep_the_middle_of_the_free_area() {
        let camera = Camera {
            zoom: 0.25,
            x: 10.0,
            y: 20.0,
        };
        let area = Area {
            x: 278.0,
            y: 0.0,
            width: 864.0,
            height: 723.0,
        };
        let before = camera.scene(710.0, 361.5);
        for zoom in [1.0, camera.step(true), camera.step(false)] {
            let next = camera.zoomed(zoom, area);
            let after = next.scene(710.0, 361.5);
            assert!((next.zoom - zoom).abs() < 1e-12);
            assert!((after.0 - before.0).abs() < 1e-9 && (after.1 - before.1).abs() < 1e-9);
        }
        assert_eq!(camera.zoomed(1e9, area).zoom, MAX_ZOOM);
    }

    #[test]
    fn reveal_changes_the_zoom_only_as_much_as_the_node_needs() {
        let area = Area {
            x: 278.0,
            y: 0.0,
            width: 848.0,
            height: 648.0,
        };
        let zoom = |from: f64, node: [f64; 4]| {
            let camera = Camera {
                zoom: from,
                ..Camera::default()
            };
            let next = camera.reveal(node, area);
            let (x, y) = next.canvas(node[0] + node[2] / 2.0, node[1] + node[3] / 2.0);
            assert!((x - 702.0).abs() < 1e-9 && (y - 324.0).abs() < 1e-9);
            // Asking again from there changes nothing.
            assert_eq!(next.reveal(node, area), next);
            next.zoom
        };
        let button = [500.0, 90.0, 300.0, 60.0];
        assert_eq!(zoom(0.64, button), 0.64, "clear already");
        assert_eq!(zoom(0.1, button), 0.2, "just clear");
        assert_eq!(zoom(8.0, button), 800.0 / 300.0, "just whole");
        let icon = [500.0, 90.0, 16.0, 16.0];
        assert_eq!(zoom(0.64, icon), 2.0, "200% at most");
        assert_eq!(zoom(5.0, icon), 5.0, "the user's own zoom stays");
        let landscape = [0.0, 0.0, 8000.0, 600.0];
        assert_eq!(zoom(0.64, landscape), 0.1);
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
