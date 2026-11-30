//! Bounded cache of text paths for the viewer-only text level of detail (Task 53 phase 1,
//! [`crate::TextLod`]): band glyphs (outlines pre-scaled to a zoom band's ppem and
//! flattened) and line paths (every glyph of a shaped line merged into one path). Export
//! never reaches it. Bounded in entries and estimated bytes; when either cap is passed
//! the least recently used entries are evicted down to 3/4 of both caps.
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use vello_common::kurbo::{BezPath, PathEl};

/// Default caps: enough for the band glyphs and lines of a text-heavy board in one band.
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
    /// A glyph outline at `size` (f32 bits) scaled to zoom band `band` (2·log2 of the
    /// band scale) and flattened, in band px, y down.
    Glyph {
        font: u32,
        glyph: u32,
        size: u32,
        band: i32,
    },
    /// Every glyph of shaped run `run` (a per-font id; runs are never dropped while
    /// their font is bound) as one path in line-local CSS px, y down.
    Line { font: u32, run: u32 },
}

struct Slot {
    /// `None`: nothing to draw (no outline), cached so it is not looked up again.
    path: Option<Arc<BezPath>>,
    bytes: usize,
    used: u64,
}

const ENTRY_OVERHEAD: usize =
    std::mem::size_of::<TextKey>() + std::mem::size_of::<Slot>() + std::mem::size_of::<u64>();

pub(crate) struct TextCache {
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
    pub(crate) fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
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

    pub(crate) fn stats(&self) -> TextCacheStats {
        self.stats
    }

    /// The cached path for `key`, or `make`'s elements as a path, cached unless that entry
    /// alone is larger than the byte cap.
    pub(crate) fn get_or_insert_with(
        &mut self,
        key: TextKey,
        make: impl FnOnce() -> Option<Vec<PathEl>>,
    ) -> Option<Arc<BezPath>> {
        self.clock += 1;
        if let Some(slot) = self.map.get_mut(&key) {
            slot.used = self.clock;
            self.stats.hits += 1;
            return slot.path.clone();
        }
        self.stats.misses += 1;
        let path = make().map(|mut elements| {
            // Exact capacity, so the byte estimate is what the entry holds.
            elements.shrink_to_fit();
            Arc::new(BezPath::from_vec(elements))
        });
        let bytes = ENTRY_OVERHEAD
            + path
                .as_ref()
                .map_or(0, |p| std::mem::size_of_val(p.elements()));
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

    /// Least recently used first, down to 3/4 of both caps (amortized: one sort per
    /// quarter of the cache).
    fn evict(&mut self) {
        let (entries, bytes) = (self.max_entries / 4 * 3, self.max_bytes / 4 * 3);
        let mut order: Vec<(u64, TextKey)> = self.map.iter().map(|(k, s)| (s.used, *k)).collect();
        order.sort_unstable_by_key(|&(used, _)| used);
        for (_, key) in order {
            if self.map.len() <= entries && self.stats.bytes <= bytes {
                break;
            }
            if let Some(slot) = self.map.remove(&key) {
                self.stats.bytes -= slot.bytes;
                self.stats.evictions += 1;
            }
        }
        self.stats.entries = self.map.len();
    }
}
