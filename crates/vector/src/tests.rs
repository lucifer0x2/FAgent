//! Shared by the tests of the modules.
use kurbo::BezPath;

/// Name and path data of the icons in `fixtures/icons.json`.
pub(crate) fn icons() -> Vec<(String, Vec<String>)> {
    let icons: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/icons.json")).unwrap();
    let icons = icons.as_array().unwrap().iter().map(|icon| {
        let text = |d: &serde_json::Value| d.as_str().unwrap().to_owned();
        let parts = match icon["parts"].as_array() {
            Some(parts) => parts.iter().map(|part| text(&part["d"])).collect(),
            None => vec![text(&icon["d"])],
        };
        (text(&icon["name"]), parts)
    });
    icons.collect()
}

/// `path` as fine lines, to ask which places it covers. Never ask the curves: for a cubic that is its
/// own mirror image about a vertical line, as the top of many a roof, kurbo's `winding` divides by
/// what rounding leaves of 0 and is wrong at places far from the edge.
pub(crate) fn lines(path: &BezPath) -> BezPath {
    let mut lines = BezPath::new();
    kurbo::flatten(path, 1e-3, |line| lines.push(line));
    lines
}

/// SplitMix64: the same numbers in every run.
pub(crate) struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}
