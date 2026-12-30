//! Flat trees (Task 52 A9): a parent with more than [`GROUP`] children gets a hierarchy
//! over runs of consecutive children in paint order, at most [`GROUP`] per group, then
//! groups of groups until one level has at most [`GROUP`] entries. Each group keeps the
//! union of its members' culling extents and of their stand-ins, so the encoder tests
//! a group before its members: a parent with 200k children costs O(visible groups).
//!
//! - **Culling** (every draw with a viewport, LOD on or off): a group whose extent
//!   misses the viewport skips all its members. The extent contains every painting
//!   member's extent and the culling test is monotone in it, so a skipped member would
//!   have been culled on its own: the draw calls, and so the pixels, are unchanged.
//! - **Collapse** (LOD on only): a group whose stand-in's longest side is below the
//!   threshold is drawn as one rect, as if the run were a node with no paint of its own.
//!   That is the node rule applied to a virtual node: its stand-in rect contains every
//!   member's, so a group collapses only when each member would have collapsed. Its
//!   color is the members' coverage: Σ (member stand-in area × premultiplied stand-in
//!   color) over the group rect's area, exact for members side by side (a run in a list
//!   or grid) and clamped to alpha 1 where members overlap; a group of groups adds its
//!   members' sums, so the alpha does not drift with the level. It is drawn where the
//!   run's first member would be, so paint order is kept. What
//!   changes is only inside a region already below the threshold: one averaged rect in
//!   place of the members' rects. Consecutive runs are compact only where paint order is
//!   (lists, narrow grids, imported drawings); in a wide row-major grid a run is a
//!   one-cell-high strip that rarely collapses (documented limit).
use crate::cull;
use crate::lod::{self, Coverage, StandIns};
use crate::painter::Painter;
use fagent_layout::SceneNode;
use std::collections::HashMap;
use std::ops::Range;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::Color;

/// Members per group, and the child count above which a parent is grouped.
pub(crate) const GROUP: usize = 64;

/// One group: a range of the parent's children (a leaf) or of `Groups` entries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub start: u32,
    pub end: u32,
    pub leaf: bool,
}

impl Span {
    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

/// Child groups of every grouped parent of one [`crate::Prepared`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Groups {
    /// Grouped parent → its top-level groups (a range of `spans`).
    tops: HashMap<u32, Span>,
    spans: Vec<Span>,
    /// Culling extent: the bounding box of the painting members' extents, scene px.
    extents: Vec<Rect>,
    /// Stand-in rect `[x0, y0, x1, y1]` (all zero when no member paints a rect).
    rects: Vec<[f32; 4]>,
    /// Longest side of `rects[g]`, or infinity when a member never collapses.
    longest: Vec<f32>,
    colors: Vec<Color>,
}

impl Groups {
    /// The top-level groups of node `i` with `kids` children, when it is grouped.
    #[inline]
    pub fn top(&self, i: usize, kids: usize) -> Option<Range<usize>> {
        if kids <= GROUP {
            return None;
        }
        self.tops.get(&(i as u32)).map(|s| s.range())
    }

    #[inline]
    pub fn span(&self, g: usize) -> Span {
        self.spans[g]
    }

    /// Whether group `g` can touch `viewport` (device px) under `camera`: false for a
    /// group with no painting member, true when a member extent is unknown (NaN).
    #[inline]
    pub fn visible(&self, g: usize, camera: Affine, viewport: Rect) -> bool {
        let e = self.extents[g];
        e.x0 == f64::NEG_INFINITY || cull::visible(e, camera, viewport)
    }

    #[inline]
    pub fn longest(&self, g: usize) -> f32 {
        self.longest[g]
    }

    /// Group `g`'s stand-in rect in scene px.
    pub fn rect(&self, g: usize) -> Rect {
        let [x0, y0, x1, y1] = self.rects[g].map(f64::from);
        Rect::new(x0, y0, x1, y1)
    }

    /// The alpha of group `g`'s stand-in.
    pub fn alpha(&self, g: usize) -> f64 {
        f64::from(self.colors[g].components[3])
    }

    /// Draws group `g`'s stand-in at the inherited `alpha` (one `fill_rect`, no layer).
    pub fn draw<P: Painter>(&self, p: &mut P, g: usize, alpha: f32) {
        lod::fill_stand_in(p, self.rects[g], self.colors[g], alpha);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        // A hashbrown table: one key-value slot and one control byte per bucket, with
        // buckets a power of two at least 8/7 of `capacity()` (16 control bytes of group
        // padding left out).
        let buckets = match self.tops.capacity() {
            0 => 0,
            c if c < 4 => 4,
            c if c < 8 => 8,
            c => (c * 8 / 7).next_power_of_two(),
        };
        buckets * (size_of::<(u32, Span)>() + 1)
            + self.spans.capacity() * size_of::<Span>()
            + self.extents.capacity() * size_of::<Rect>()
            + self.rects.capacity() * size_of::<[f32; 4]>()
            + self.longest.capacity() * size_of::<f32>()
            + self.colors.capacity() * size_of::<Color>()
    }

    /// Adds one group over `members` and returns its coverage sum.
    fn push(&mut self, span: Span, members: impl Iterator<Item = Member>) -> Coverage {
        let mut extent: Option<Rect> = None;
        let mut rect: Option<[f32; 4]> = None;
        let mut never = false;
        let mut sum: Coverage = [0.0; 4];
        for m in members {
            if !m.extent.x0.is_nan() {
                extent = Some(extent.map_or(m.extent, |x| x.union(m.extent)));
            }
            never |= m.longest.is_infinite();
            let r @ [x0, y0, x1, y1] = m.rect;
            if x1 > x0 && y1 > y0 {
                rect = Some(rect.map_or(r, |[a, b, c, d]| {
                    [a.min(x0), b.min(y0), c.max(x1), d.max(y1)]
                }));
                for (sum, part) in sum.iter_mut().zip(m.sum) {
                    *sum += part;
                }
            }
        }
        let rect = rect.unwrap_or([0.0; 4]);
        let [x0, y0, x1, y1] = rect;
        let total = f64::from(x1 - x0) * f64::from(y1 - y0);
        self.spans.push(span);
        // A group with no painting member is never visible: culled before its members.
        self.extents.push(extent.unwrap_or(EMPTY));
        self.rects.push(rect);
        self.longest.push(if never {
            f32::INFINITY
        } else {
            (x1 - x0).max(y1 - y0)
        });
        self.colors
            .push(lod::unpremultiply(lod::average(sum, total)));
        sum
    }

    fn member(&self, g: usize, sum: Coverage) -> Member {
        Member {
            extent: self.extents[g],
            rect: self.rects[g],
            longest: self.longest[g],
            sum,
        }
    }

    /// Group `g`'s stand-in color (straight alpha).
    #[cfg(test)]
    pub fn color(&self, g: usize) -> Color {
        self.colors[g]
    }
}

/// What a group reads of one member (a node or a group).
struct Member {
    /// Ordered culling extent, [`EMPTY`] (never visible) or [`ALL`] (always tested).
    extent: Rect,
    rect: [f32; 4],
    longest: f32,
    /// Σ area × premultiplied color of its leaf members' stand-ins ([`lod::add`]).
    sum: Coverage,
}

/// An extent no viewport intersects: every comparison with NaN fails ([`crate::cull::visible`]).
const EMPTY: Rect = Rect::new(f64::NAN, f64::NAN, f64::NAN, f64::NAN);

/// An extent that is always tested: [`Groups::visible`] is true for it.
const ALL: Rect = Rect::new(
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
    f64::INFINITY,
    f64::INFINITY,
);

/// `r` with its edges ordered, or [`ALL`] when a coordinate is NaN (whether such a
/// member is visible depends on how NaN propagates, so its group is never culled).
fn bbox(r: Rect) -> Rect {
    let ordered = Rect::new(
        r.x0.min(r.x1),
        r.y0.min(r.y1),
        r.x0.max(r.x1),
        r.y0.max(r.y1),
    );
    if [r.x0, r.y0, r.x1, r.y1].iter().any(|v| v.is_nan()) {
        ALL
    } else {
        ordered
    }
}

/// Groups for every node with more than [`GROUP`] children.
pub(crate) fn build(
    nodes: &[SceneNode],
    children: &[Vec<usize>],
    extents: &[Rect],
    lod: &StandIns,
) -> Groups {
    let mut groups = Groups::default();
    // Coverage sums by group, for the level above (build time only).
    let mut sums: Vec<Coverage> = Vec::new();
    for (parent, kids) in children.iter().enumerate() {
        if kids.len() <= GROUP {
            continue;
        }
        let first = groups.spans.len();
        for (k, chunk) in kids.chunks(GROUP).enumerate() {
            let start = (k * GROUP) as u32;
            let span = Span {
                start,
                end: start + chunk.len() as u32,
                leaf: true,
            };
            // Hidden and transparent members are never painted or tested on their own.
            let members = chunk.iter().filter(|&&m| lod::paints(&nodes[m])).map(|&m| {
                let rect @ [x0, y0, x1, y1] = lod.rect(m);
                let mut sum = [0.0; 4];
                let area = f64::from(x1 - x0) * f64::from(y1 - y0);
                lod::add(&mut sum, area, lod.premul(m));
                Member {
                    extent: bbox(extents[m]),
                    rect,
                    longest: lod.longest(m),
                    sum,
                }
            });
            sums.push(groups.push(span, members));
        }
        let mut level = first..groups.spans.len();
        while level.len() > GROUP {
            let next = groups.spans.len();
            let mut at = level.start;
            while at < level.end {
                let end = (at + GROUP).min(level.end);
                let span = Span {
                    start: at as u32,
                    end: end as u32,
                    leaf: false,
                };
                let members: Vec<Member> = (at..end).map(|g| groups.member(g, sums[g])).collect();
                sums.push(groups.push(span, members.into_iter()));
                at = end;
            }
            level = next..groups.spans.len();
        }
        groups.tops.insert(
            u32::try_from(parent).expect("under 2^32 nodes"),
            Span {
                start: level.start as u32,
                end: level.end as u32,
                leaf: false,
            },
        );
    }
    groups.spans.shrink_to_fit();
    groups.extents.shrink_to_fit();
    groups.rects.shrink_to_fit();
    groups.longest.shrink_to_fit();
    groups.colors.shrink_to_fit();
    groups.tops.shrink_to_fit();
    groups
}
