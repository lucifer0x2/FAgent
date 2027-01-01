//! Drawing without the layers that clips and shadows usually need
//! ([`crate::EncodeOptions::direct`]). A layer costs the GPU its clear, its own drawing, and a
//! copy into what is under it; here a clip cuts the drawing itself instead, part by part.
//!
//! The result differs from the layered one where several parts share a pixel of the clip's edge
//! ([`edge`]), where a blur is computed instead of filtered ([`blur`]), and by rounding. A
//! [`Plan`] adds all of that up and keeps the layer, or the filter, where it could show.
//!
//! A plan holds for a band of scales and knows nothing of what is in view: a part of the board
//! has to look as it does in the whole of it.
mod blur;
mod edge;
mod exact;
mod glyphs;
mod part;
mod plan;
mod sweep;

use crate::blend::Detail;
use crate::encode::EncodeOptions;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::shadow::Shadows;
use crate::{cull, decoration, geometry};
pub(crate) use blur::Computed;
use fagent_layout::SceneNode;
use part::is_empty;
pub(crate) use part::Part;
pub(crate) use plan::Plan;
use std::sync::{Arc, Mutex, PoisonError};
use vello_common::kurbo::{Affine, Rect};

/// What a [`Plan`] depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Band {
    /// The smallest device scale of the band, so its pixels are the largest.
    pub scale: f64,
    /// [`crate::EncodeOptions::collapse_below_px`] and its `lod_scale`.
    pub collapse: f64,
    pub lod_scale: f64,
    /// [`crate::EncodeOptions::elide_clips`].
    pub elides: bool,
    /// Blurred shadows go through a filter unless the plan says otherwise.
    pub filters: bool,
    /// [`crate::EncodeOptions::widest_blur`].
    pub widest: f64,
    /// [`crate::missing::Missing::key`].
    pub missing: u64,
}

impl Band {
    pub fn detail(&self) -> Detail {
        Detail {
            collapse: self.collapse,
            scale: self.lod_scale,
        }
    }

    pub fn of(options: &EncodeOptions, device_scale: f64) -> Self {
        Self {
            scale: band_scale(device_scale),
            collapse: options.collapse_below_px,
            // Without a level of detail it is the scale itself, another one in every frame of a zoom.
            lod_scale: if options.collapse_below_px > 0.0 {
                options.lod_scale
            } else {
                0.0
            },
            elides: options.elide_clips,
            filters: options.shadows == Shadows::Filter,
            widest: options.widest_blur,
            missing: 0,
        }
    }
}

/// The smallest scale of the band that `scale` is in: bands are a factor of √2 wide, as those of
/// the level of detail.
pub(crate) fn band_scale(scale: f64) -> f64 {
    2.0_f64.powf((2.0 * scale.log2()).floor() / 2.0)
}

/// The plans of one [`Prepared`], made when first asked for.
#[derive(Debug, Default)]
pub(crate) struct Plans(Mutex<Vec<(Band, Arc<Plan>)>>);

impl Plans {
    /// From 3 % to 800 % there are less than twenty bands.
    const MOST: usize = 24;

    /// `nodes` is the list `prepared` was built from.
    pub fn get(
        &self,
        nodes: &[SceneNode],
        prepared: &Prepared,
        resources: &mut Resources,
        band: Band,
    ) -> Arc<Plan> {
        let missing = prepared.missing.key(nodes, resources);
        let band = Band { missing, ..band };
        let mut plans = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, plan)) = plans.iter().find(|(known, _)| *known == band) {
            return plan.clone();
        }
        let plan = Arc::new(Plan::new(nodes, prepared, resources, band));
        if plans.len() == Self::MOST {
            plans.remove(0);
        }
        plans.push((band, plan.clone()));
        plan
    }

    pub fn heap_bytes(&self) -> usize {
        let plans = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let own = plans.capacity() * std::mem::size_of::<(Band, Arc<Plan>)>();
        own + plans
            .iter()
            .map(|(_, plan)| plan.heap_bytes())
            .sum::<usize>()
    }
}

impl Clone for Plans {
    /// They are made again when needed.
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// What a draw shows, in scene px.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    /// `None` is everything.
    view: Option<Rect>,
    /// The side of a device pixel.
    pixel: f64,
}

impl Seen {
    pub fn new(viewport: Option<Rect>, camera: Affine, device_scale: f64) -> Self {
        let whole = |view: Rect| camera.inverse().transform_rect_bbox(view.inflate(1.0, 1.0));
        Self {
            view: viewport.map(whole),
            pixel: 1.0 / device_scale,
        }
    }

    /// Whether `clip` cuts something drawn over `area`, also where only their edges share a
    /// pixel. In view or not: for what decides about layers.
    pub fn reaches(&self, area: Rect, clip: cull::Shape) -> bool {
        !is_empty(area) && !clip.holds(area.inflate(self.pixel, self.pixel))
    }

    /// [`Seen::reaches`] for what is in view. A cut that is left out for it would not have
    /// changed a bit.
    pub fn cuts(&self, area: Rect, clip: cull::Shape) -> bool {
        self.reaches(self.view.map_or(area, |view| area.intersect(view)), clip)
    }
}

/// Where a text node's glyphs, the line around them and its underlines are, with room for what those
/// of most fonts have outside their line of text.
pub(crate) fn ink(n: &SceneNode) -> Rect {
    if let Some(around) = crate::text_path::around(n) {
        let reach = crate::text::reach(n);
        return around.inflate(reach, reach);
    }
    let b = geometry::rect(&n.bounds);
    let size = f64::from(n.font_size);
    let lines = n.lines.iter().map(|l| {
        let (x, y) = (b.x0 + f64::from(l.x), b.y0 + f64::from(l.y));
        let (over, side) = (1.1 * size, 0.25 * size);
        Rect::new(
            x - side,
            y - over,
            x + f64::from(l.width) + side,
            y + 0.4 * size,
        )
    });
    let reach = crate::text::reach(n);
    let all = lines.chain(decoration::area(n));
    let all = all.reduce(|a, b| a.union(b));
    all.map_or(Rect::ZERO, |all| all.inflate(reach, reach))
}

/// Where the glyphs of any font are. A clip around all of it does not have to be compared with what
/// they really cover.
pub(crate) fn room(n: &SceneNode) -> Rect {
    let size = f64::from(n.font_size);
    ink(n).inflate(size, size)
}
