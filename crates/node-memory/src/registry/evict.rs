//! Eviction policy: idle projects first, then least-recently-used until within budget. A
//! project whose current view is held outside (an open tab of the desktop app) is in use: its
//! idle time starts again at each sweep that finds it held, so it counts from the moment the
//! last holder let go, to within one sweep. Dropping it would free nothing, and the next read
//! would load a second copy. It does not count against the budget either, or it could push out
//! every other project at each sweep.
use super::Registry;

/// Why a project was dropped from memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Eviction {
    Expired(String),
    OverBudget(String),
}

impl Eviction {
    fn project(&self) -> &str {
        match self {
            Self::Expired(id) | Self::OverBudget(id) => id,
        }
    }
}

impl Registry {
    pub(super) fn evict_except(&self, keep: Option<&str>) -> Vec<Eviction> {
        let now = self.clock.now();
        let mut map = self.map_mut();
        let mut evicted = Vec::new();
        let mut lru = Vec::new();
        let mut total = 0;
        for (id, handle) in map.iter() {
            if handle.in_use() {
                handle.touch();
                continue;
            }
            let (accessed, bytes) = (handle.last_access(), handle.estimated_bytes());
            let kept = Some(id.as_str()) == keep;
            if !kept && now.saturating_sub(accessed) >= self.config.ttl {
                evicted.push(Eviction::Expired(id.clone()));
                continue;
            }
            total += bytes;
            if !kept {
                lru.push((accessed, id.clone(), bytes));
            }
        }
        lru.sort();
        for (_, id, bytes) in lru {
            if total <= self.config.budget_bytes {
                break;
            }
            total -= bytes;
            evicted.push(Eviction::OverBudget(id));
        }
        let dropped: Vec<_> = evicted.iter().map(|e| map.remove(e.project())).collect();
        // Freeing a large project takes tens of milliseconds: not while others wait.
        drop(map);
        drop(dropped);
        evicted
    }
}
