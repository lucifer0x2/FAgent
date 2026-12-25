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
mod plan;

use crate::encode::EncodeOptions;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::shadow::Shadows;
use crate::{cull, geometry};
use edge::is_empty;
pub(crate) use edge::Part;
use fagent_layout::SceneNode;
pub(crate) use plan::Plan;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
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
    /// [`Needs::missing`].
    pub missing: u64,
}

impl Band {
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

/// The fonts and images that a scene draws. Without them there are placeholders, which are not
/// where the texts and images would be.
#[derive(Debug)]
struct Needs {
    fonts: Vec<String>,
    images: Vec<String>,
}

impl Needs {
    fn of(nodes: &[SceneNode]) -> Self {
        let (mut fonts, mut images) = (Vec::new(), Vec::new());
        for n in nodes {
            match n.kind.as_str() {
                "text" => fonts.extend(n.font_id.clone()),
                "image" => images.extend(n.asset_id.clone()),
                _ => {}
            }
        }
        for ids in [&mut fonts, &mut images] {
            ids.sort_unstable();
            ids.dedup();
        }
        Self { fonts, images }
    }

    /// A number for the ones that are not there; 0 when all are.
    fn missing(&self, resources: &Resources) -> u64 {
        let fonts = self.fonts.iter().map(|id| resources.has_font(id));
        let images = self.images.iter().map(|id| resources.has_image(id));
        let mut hash = 0_u64;
        for (index, there) in fonts.chain(images).enumerate() {
            if !there {
                // FNV-1a.
                hash = (hash ^ (index as u64 + 1)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        hash
    }
}

/// Whether text or image `n` is drawn as a placeholder.
pub(crate) fn is_missing(n: &SceneNode, resources: &Resources) -> bool {
    let there = |id: &Option<String>, has: &dyn Fn(&str) -> bool| id.as_deref().is_some_and(has);
    match n.kind.as_str() {
        "text" => !there(&n.font_id, &|id| resources.has_font(id)),
        "image" => !there(&n.asset_id, &|id| resources.has_image(id)),
        _ => false,
    }
}

/// The plans of one [`Prepared`], made when first asked for.
#[derive(Debug, Default)]
pub(crate) struct Plans {
    made: Mutex<Vec<(Band, Arc<Plan>)>>,
    needs: OnceLock<Needs>,
}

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
        let needs = self.needs.get_or_init(|| Needs::of(nodes));
        let missing = needs.missing(resources);
        let band = Band { missing, ..band };
        let mut plans = self.made.lock().unwrap_or_else(PoisonError::into_inner);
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
        let plans = self.made.lock().unwrap_or_else(PoisonError::into_inner);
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

/// Where a text node's glyphs are, with room for what those of most fonts have outside their
/// line.
pub(crate) fn ink(n: &SceneNode) -> Rect {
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
    lines.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO)
}
