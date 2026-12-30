//! A text that runs along a path: what is authored, and what a scene says about it.
use super::{Bounds, MAX_TEXT_PATH_BYTES};
use fagent_vector::{Track, ViewBox, kurbo::Affine, kurbo::Rect, scan};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextPathInput {
    /// SVG path data. The baseline is on it.
    pub path: String,
    /// `[width, height]` or `[x, y, width, height]`: what of the path is shown whole and centered in the
    /// box, as a vector is. Without it the path is in px from the top left of the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_box: Option<Vec<f32>>,
    /// The share of the path, 0 to 1, that is left out before the text.
    #[serde(default, skip_serializing_if = "super::none_or_zero")]
    pub start: Option<f32>,
}

/// The one line of a scene's text runs along `path` instead of being where `x` and `y` say, which is for
/// renderers that do not know this.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextPath {
    /// SVG path data, as written.
    pub path: String,
    /// `[x, y, width, height]`, shown whole and centered in the bounds. Without it the path is in px from
    /// the top left of these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_box: Option<[f32; 4]>,
    /// Px along the path to where the line begins; below 0 when that is longer than the path, which has no
    /// `start`, and does not begin with it. A glyph whose middle is not on the path is not drawn.
    pub offset: f32,
    /// Around the path, px from the top left of the node's bounds.
    pub bounds: Bounds,
}

/// From the units of a path to px, in a box of `width` and `height` at 0, 0.
fn place(view_box: Option<[f32; 4]>, width: f32, height: f32) -> Option<Affine> {
    let Some(view_box) = view_box else {
        return Some(Affine::IDENTITY);
    };
    let view = ViewBox::new(&view_box.map(f64::from))?;
    view.place(Rect::new(0.0, 0.0, width.into(), height.into()))
}

impl TextPathInput {
    fn view(&self) -> Result<Option<[f32; 4]>, &'static str> {
        let Some(values) = &self.view_box else {
            return Ok(None);
        };
        let values: Vec<f64> = values.iter().copied().map(f64::from).collect();
        let view = ViewBox::new(&values).ok_or(ViewBox::RULE)?;
        Ok(Some(
            [view.x, view.y, view.width, view.height].map(|v| v as f32),
        ))
    }

    /// Whether px of a path that is so much larger than its view box, or so far from it, are still
    /// numbers of a scene.
    fn has_place(&self, track: &Track) -> Result<bool, &'static str> {
        /// Times the view box.
        const MOST: f64 = 1e6;
        let Some(view) = self.view()? else {
            return Ok(true);
        };
        let [x, y, width, height] = view.map(f64::from);
        let ink = track.ink();
        let far = [ink.x0 - x, ink.x1 - x, ink.y0 - y, ink.y1 - y];
        let most = MOST * width.max(height);
        Ok(far.into_iter().all(|far| far.abs() <= most))
    }

    /// What is wrong with it.
    pub fn check(&self) -> Result<(), String> {
        if self.path.len() > MAX_TEXT_PATH_BYTES {
            return Err(format!(
                "The path of a text has {} bytes; it takes {MAX_TEXT_PATH_BYTES}",
                self.path.len()
            ));
        }
        let path = scan(&self.path).map_err(|e| e.to_string())?;
        let Some(track) = Track::new(&path.outline) else {
            return Err("The path of a text needs a length".into());
        };
        if !self.has_place(&track)? {
            return Err("The path is more than a million times as large as its viewBox; give that of the picture it was drawn for".into());
        }
        match self.start.is_none_or(|start| (0.0..=1.0).contains(&start)) {
            true => Ok(()),
            false => Err("start is the share of the path before the text, 0 to 1".into()),
        }
    }

    /// For a line `long` px in a box of `width` and `height`, aligned with the rest of the path as in a box
    /// that is as wide. Also how long that rest is. `None` when nothing of it can be seen.
    pub(crate) fn scene(
        &self,
        (width, height): (f32, f32),
        long: f32,
        align: Option<&str>,
    ) -> Option<(TextPath, f32)> {
        let view_box = self.view().ok()?;
        let at = place(view_box, width, height)?;
        let track = Track::new(&(at * scan(&self.path).ok()?.outline))?;
        let start = track.length() * f64::from(self.start.unwrap_or(0.0));
        let rest = track.length() - start;
        // A line that is too long loses its end, or both ends, but goes into no room that was left free.
        let spare = match start > 0.0 {
            true => (rest - f64::from(long)).max(0.0),
            false => rest - f64::from(long),
        };
        let share = match align {
            Some("center") => 0.5,
            Some("right") => 1.0,
            _ => 0.0,
        };
        let ink = track.ink();
        let px = |v: f64| crate::util::quantize(v as f32);
        let path = TextPath {
            path: self.path.clone(),
            view_box,
            offset: px(start + spare * share),
            bounds: Bounds {
                x: px(ink.x0),
                y: px(ink.y0),
                width: px(ink.width()),
                height: px(ink.height()),
            },
        };
        Some((path, rest as f32))
    }
}

impl TextPath {
    /// From the units of its path to px of the scene, for a node with `bounds`. `None` when nothing of it
    /// can be seen.
    pub fn place(&self, bounds: &Bounds) -> Option<Affine> {
        let at = place(self.view_box, bounds.width, bounds.height)?;
        Some(Affine::translate((f64::from(bounds.x), f64::from(bounds.y))) * at)
    }

    /// Of a scene that somebody else made.
    pub fn valid(&self) -> bool {
        let Bounds {
            x,
            y,
            width,
            height,
        } = self.bounds;
        let input = TextPathInput {
            path: self.path.clone(),
            view_box: self.view_box.map(Vec::from),
            start: None,
        };
        input.check().is_ok()
            && [x, y, self.offset].into_iter().all(f32::is_finite)
            && [width, height]
                .into_iter()
                .all(|v| v.is_finite() && v >= 0.0)
    }
}
