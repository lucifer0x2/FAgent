//! How many pixels a picture gets. All of one scene share [`ALL`]: as long as they fit, each is as fine as it is
//! of use, and where they do not, the largest ones are made coarser until they do. So no design takes more memory
//! than that, and none fails for it.
use super::drawn;
use super::make::WHOLE;
use crate::effects::{Cell, Item, Recipe};
use crate::geometry;
use crate::prepared::Prepared;
use fagent_layout::{Paint, PatternOffset, SceneNode};
use vello_common::kurbo::Rect;
use vello_common::peniko::Extend;

/// Pixels of a picture for one standard deviation of its blur.
pub(super) const FINENESS: f64 = 3.0;

/// Pixels per px, of blurs too fine to need more and of pictures with edges.
const FINEST: f64 = 2.0;

/// Pixels of one picture, and the longest side of it that every backend can have. A larger one is
/// made coarser.
pub(super) const LARGEST: f64 = 1_000_000.0;
const LONGEST: f64 = 4096.0;

/// Pixels of all pictures of one scene, 128 MB. Those with edges have smaller ones of themselves, which are a third
/// more, and those that a board shows in others are kept as a texture and as pixels.
const ALL: f64 = 32.0 * LARGEST;

/// Pixels that the picture of a part of a tile has beyond that.
const BESIDE: f64 = 4.0;

/// Pixels per px for a picture of `area` that `wanted` would be fine enough for, with at most
/// `largest` pixels.
pub(super) fn scale(area: Rect, wanted: f64, largest: f64) -> f64 {
    let (width, height) = (area.width(), area.height());
    let largest = (largest / (width * height)).sqrt();
    let longest = LONGEST / width.max(height);
    wanted.min(FINEST).min(largest).min(longest)
}

/// The same for one with edges, which begins and ends at whole ones.
pub(super) fn finest(area: Rect, largest: f64) -> f64 {
    let longest = (LONGEST - 2.0 * WHOLE as f64) / area.width().max(area.height());
    scale(area, FINEST, largest).min(longest)
}

/// The most that each of `wants` can have when all of them together get no more than `all`: those that
/// want less leave the rest to the others. Infinite when there is enough for all.
pub(crate) fn share(mut wants: Vec<f64>, all: f64) -> f64 {
    wants.sort_unstable_by(f64::total_cmp);
    let (mut left, count) = (all, wants.len());
    for (k, want) in wants.into_iter().enumerate() {
        let share = left / (count - k) as f64;
        if want > share {
            return share;
        }
        left -= want;
    }
    f64::INFINITY
}

/// What the picture of a pattern covers, from the corner of the first tile on, its pixels, and how it goes on
/// beyond that across and down.
pub(super) struct Tiles {
    pub area: Rect,
    pub size: (u16, u16),
    pub extend: [Extend; 2],
}

impl Prepared {
    /// Pixels that each picture may have.
    pub(super) fn most(&self, nodes: &[SceneNode]) -> f64 {
        *self.effects.most.get_or_init(|| {
            let items = self.effects.items.iter();
            share(items.map(|item| self.wanted(nodes, item)).collect(), ALL)
        })
    }

    /// The same for one that shows something of the scene.
    pub(super) fn largest(&self, nodes: &[SceneNode]) -> f64 {
        LARGEST.min(self.most(nodes))
    }

    /// Pixels of the picture of `item` if it were the only one.
    fn wanted(&self, nodes: &[SceneNode], item: &Item) -> f64 {
        let area = match &item.recipe {
            Recipe::Drawn(paint) => return drawn::pixels(paint),
            Recipe::Tile(cell) => {
                let (width, height) = self.tiles(nodes, item, *cell, LARGEST).size;
                return f64::from(width) * f64::from(height);
            }
            Recipe::GrowingBackdropBlur(_) | Recipe::Glass(_) => item.display,
            _ => self.source(item),
        };
        let wanted = match &item.recipe {
            Recipe::Blur(sigma) | Recipe::BackdropBlur(sigma) => FINENESS / sigma,
            Recipe::GrowingBackdropBlur(growing) => growing_scale(growing.finest()),
            _ => FINEST,
        };
        let scale = scale(area, wanted, LARGEST);
        area.area() * scale * scale
    }

    /// Everything that goes into the picture of `item`, a layer, a mask or what is behind a box, in the space of
    /// its node.
    pub(super) fn source(&self, item: &Item) -> Rect {
        match item.recipe {
            // Nothing is around the layer.
            Recipe::Blur(_) | Recipe::Steps(_) => item.source().intersect(self.painted(item.node)),
            _ => item.source(),
        }
    }

    /// The box of the node as often as it takes for a cell that repeats: twice when every other row or column is
    /// half a tile further on. Where that would have to be coarse, only the part of it that shows, in the largest
    /// of the boxes that are filled with it.
    pub(super) fn tiles(&self, nodes: &[SceneNode], item: &Item, cell: Cell, most: f64) -> Tiles {
        let b = geometry::rect(&nodes[item.node].bounds);
        let step = |side: f64| side * cell.scale + cell.gap;
        let (columns, rows) = match cell.offset {
            None => (1.0, 1.0),
            Some(PatternOffset::Row) => (1.0, 2.0),
            Some(PatternOffset::Column) => (2.0, 1.0),
        };
        let whole = [step(b.width()) * columns, step(b.height()) * rows];
        let area = |[width, height]: [f64; 2]| Rect::new(0.0, 0.0, width, height);
        let mut shown = whole;
        if scale(area(whole), FINEST, LARGEST) < FINEST && !self.effects.whole_tiles {
            if let Some(largest) = largest_box(nodes, item) {
                shown = std::array::from_fn(|k| whole[k].min(largest[k]));
            }
        }
        let scale = scale(area(shown), FINEST, LARGEST.min(most));
        // Tiles that are half a tile further on begin at a whole pixel too: where one ends within
        // a pixel and the next one begins, both together would let something through.
        let halves = f64::from(u8::from(cell.offset.is_some())) + 1.0;
        let sides = [0, 1].map(|k| {
            let all = (whole[k] * scale / halves).round().max(1.0) * halves;
            let per_px = all / whole[k];
            let part = (shown[k] * per_px).ceil() + BESIDE;
            match shown[k] < whole[k] && part < all {
                true => (part, part / per_px, Extend::Pad),
                false => (all, whole[k], Extend::Repeat),
            }
        });
        Tiles {
            area: area(sides.map(|(_, length, _)| length)),
            size: (sides[0].0 as u16, sides[1].0 as u16),
            extend: sides.map(|(.., extend)| extend),
        }
    }
}

/// Width and height that hold every box which is filled with the picture of `item`; `None` when more than boxes may
/// be painted with it: what else there is may reach out of its box.
fn largest_box(nodes: &[SceneNode], item: &Item) -> Option<[f64; 2]> {
    item.users.iter().try_fold([0.0; 2], |[width, height], &i| {
        let n = &nodes[i];
        let is_made = |paint: &Paint| matches!(paint, Paint::Made(_));
        let mut lines = n.strokes().filter_map(|stroke| stroke.paint.as_deref());
        let is_box = !matches!(n.kind.as_str(), "text" | "vector") && !lines.any(is_made);
        is_box.then_some([
            f64::from(n.bounds.width).max(width),
            f64::from(n.bounds.height).max(height),
        ])
    })
}

/// Pixels per px of a blur that grows and is `sigma` where it is finest.
pub(super) fn growing_scale(sigma: f64) -> f64 {
    2.0 * FINENESS / sigma.max(1e-3)
}
