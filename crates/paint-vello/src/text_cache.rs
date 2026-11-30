//! Bounded cache of text paths for the viewer-only text level of detail (Task 53 phase 1,
//! [`crate::TextLod`]): band glyphs (outlines pre-scaled to a zoom band's ppem and
//! flattened) and line paths (every glyph of a shaped line merged into one path). Export
//! never reaches it. Bounded in entries and estimated bytes; when either cap is passed
//! the least recently used entries are evicted down to 3/4 of both caps (exact LRU order
//! from a few linear histogram passes, no sort: [`TextCache::evict`]). Line paths hold
//! exact curves (tens of KB per line), so the byte cap holds a few hundred lines; the
//! bench (`paint_bench --band`) prints each variant's working set against the caps.
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use vello_common::kurbo::{BezPath, PathEl};

/// Default caps: enough for the band glyphs of a text-heavy board in one band; line paths
/// of a large view may not fit (the working set then thrashes under LRU).
pub const TEXT_CACHE_MAX_ENTRIES: usize = 65_536;
pub const TEXT_CACHE_MAX_BYTES: usize = 32 << 20;

/// Size and traffic of the text path cache (`status().textCache` in the viewer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TextCacheStats {
    pub entries: usize,
    /// Estimated heap bytes: path elements plus a fixed per-entry overhead.
    pub bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

/// What one entry caches; `font` is [`crate::Resources`]' serial for the bound face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextKey {
    /// A glyph outline at `size` (f32 bits) scaled by `band_scale` (f64 bits: exactly the
    /// value it is flattened at) and flattened, in band px, y down.
    Glyph {
        font: u32,
        glyph: u32,
        size: u32,
        band_scale: u64,
    },
    /// Every glyph of shaped run `run` (a per-font id; runs are never dropped while
    /// their font is bound) as one path in line-local CSS px, y down.
    Line { font: u32, run: u32 },
}

struct Slot {
    /// The path and how many glyphs it draws; `None`: nothing to draw (no outline),
    /// cached so it is not looked up again.
    path: Option<(Arc<BezPath>, u32)>,
    bytes: usize,
    used: u64,
}

const ENTRY_OVERHEAD: usize =
    std::mem::size_of::<TextKey>() + std::mem::size_of::<Slot>() + std::mem::size_of::<u64>();

/// The cache itself: owned by [`crate::Resources`]; a measurement can give each variant
/// its own state with [`crate::Resources::swap_text_cache`].
pub struct TextCache {
    map: HashMap<TextKey, Slot>,
    max_entries: usize,
    max_bytes: usize,
    clock: u64,
    stats: TextCacheStats,
}

impl Default for TextCache {
    fn default() -> Self {
        Self::with_limits(TEXT_CACHE_MAX_ENTRIES, TEXT_CACHE_MAX_BYTES)
    }
}

impl TextCache {
    /// An empty cache with these caps (entries, estimated bytes).
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            max_entries: max_entries.max(1),
            max_bytes,
            clock: 0,
            stats: TextCacheStats::default(),
        }
    }

    /// Clears the entries and the counters and sets new caps.
    pub(crate) fn set_limits(&mut self, max_entries: usize, max_bytes: usize) {
        *self = Self::with_limits(max_entries, max_bytes);
    }

    pub fn stats(&self) -> TextCacheStats {
        self.stats
    }

    /// The cached path for `key` with the number of glyphs it draws, or `make`'s elements
    /// as a path with its count, cached unless that entry alone is larger than the byte cap.
    pub(crate) fn get_or_insert_with(
        &mut self,
        key: TextKey,
        make: impl FnOnce() -> Option<(Vec<PathEl>, u32)>,
    ) -> Option<(Arc<BezPath>, u32)> {
        self.clock += 1;
        if let Some(slot) = self.map.get_mut(&key) {
            slot.used = self.clock;
            self.stats.hits += 1;
            return slot.path.clone();
        }
        self.stats.misses += 1;
        let path = make().map(|(mut elements, glyphs)| {
            // Exact capacity, so the byte estimate is what the entry holds.
            elements.shrink_to_fit();
            (Arc::new(BezPath::from_vec(elements)), glyphs)
        });
        let bytes = ENTRY_OVERHEAD
            + path
                .as_ref()
                .map_or(0, |(p, _)| std::mem::size_of_val(p.elements()));
        if bytes > self.max_bytes {
            return path;
        }
        let used = self.clock;
        self.map.insert(
            key,
            Slot {
                path: path.clone(),
                bytes,
                used,
            },
        );
        self.stats.entries = self.map.len();
        self.stats.bytes += bytes;
        if self.stats.entries > self.max_entries || self.stats.bytes > self.max_bytes {
            self.evict();
        }
        path
    }

    /// Least recently used first, down to 3/4 of both caps (amortized: one eviction per
    /// quarter of the cache). No sort: every access stamps a distinct clock value, so the
    /// cut is the smallest stamp `c` such that dropping every entry used before `c` meets
    /// both targets. It is found by histograms of the stamps in a shrinking clock range
    /// ([`AGE_BUCKETS`] buckets per pass, each pass narrows the range that many times), so
    /// a few linear passes give the exact LRU order without allocating.
    fn evict(&mut self) {
        let (max_entries, max_bytes) = (self.max_entries / 4 * 3, self.max_bytes / 4 * 3);
        let over = |entries: usize, bytes: usize| entries > max_entries || bytes > max_bytes;
        // Invariant: `left`/`total` count the entries used at `lo` or later, and dropping
        // every entry used before `hi` meets the targets.
        let (mut left, mut total) = (self.map.len(), self.stats.bytes);
        let mut lo = self
            .map
            .values()
            .map(|s| s.used)
            .min()
            .unwrap_or(self.clock);
        let mut hi = self.clock + 1;
        while over(left, total) && hi - lo > 1 {
            let width = (hi - lo).div_ceil(AGE_BUCKETS as u64);
            let (mut count, mut size) = ([0usize; AGE_BUCKETS], [0usize; AGE_BUCKETS]);
            for slot in self.map.values().filter(|s| (lo..hi).contains(&s.used)) {
                let b = ((slot.used - lo) / width) as usize;
                count[b] += 1;
                size[b] += slot.bytes;
            }
            for b in 0..AGE_BUCKETS {
                let (l, t) = (left - count[b], total - size[b]);
                if !over(l, t) {
                    // The cut lies in this bucket: narrow the range to it.
                    hi = hi.min(lo + (b as u64 + 1) * width);
                    lo += b as u64 * width;
                    break;
                }
                (left, total) = (l, t);
            }
        }
        // `hi - lo` is 1 here, or the targets hold: at most the one entry at `lo` decides.
        let cut = if over(left, total) { hi } else { lo };
        let (mut freed, mut evicted) = (0, 0);
        self.map.retain(|_, slot| {
            let keep = slot.used >= cut;
            if !keep {
                freed += slot.bytes;
                evicted += 1;
            }
            keep
        });
        self.stats.bytes -= freed;
        self.stats.evictions += evicted;
        self.stats.entries = self.map.len();
    }
}

/// Histogram buckets per pass of [`TextCache::evict`].
const AGE_BUCKETS: usize = 64;

#[cfg(test)]
mod tests {
    use super::*;
    use vello_common::kurbo::PathEl;

    fn el() -> Option<(Vec<PathEl>, u32)> {
        Some((vec![PathEl::MoveTo((0.0, 0.0).into()); 4], 1))
    }

    #[test]
    fn eviction_drops_the_least_recently_used_entries_first() {
        let key = |run| TextKey::Line { font: 1, run };
        let mut cache = TextCache::with_limits(100, usize::MAX);
        for run in 0..100 {
            cache.get_or_insert_with(key(run), el);
        }
        // Entries 0..10 are used again (newest); one more insert passes the cap.
        for run in 0..10 {
            cache.get_or_insert_with(key(run), || unreachable!());
        }
        cache.get_or_insert_with(key(100), el);
        let st = cache.stats();
        assert_eq!((st.entries, st.evictions), (75, 26), "{st:?}");
        // Exactly the 26 oldest went: 10..36.
        for run in 0..101 {
            let gone = (10..36).contains(&run);
            assert_eq!(!cache.map.contains_key(&key(run)), gone, "{run}");
        }
        let bytes: usize = cache.map.values().map(|s| s.bytes).sum();
        assert_eq!(st.bytes, bytes);
        // The byte cap alone: down to 3/4 of it, oldest first.
        let per = ENTRY_OVERHEAD + 4 * std::mem::size_of::<PathEl>();
        let mut cache = TextCache::with_limits(usize::MAX, 40 * per);
        for run in 0..41 {
            cache.get_or_insert_with(key(run), el);
        }
        let st = cache.stats();
        assert_eq!((st.entries, st.bytes, st.evictions), (30, 30 * per, 11));
        assert!(cache.map.contains_key(&key(40)) && !cache.map.contains_key(&key(10)));
    }
}
