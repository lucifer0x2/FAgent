//! Percentiles over millisecond samples (nearest rank, like `engine-board.mjs`).

#[derive(Default)]
pub struct Samples(Vec<f64>);

impl Samples {
    pub fn push(&mut self, ms: f64) {
        self.0.push(ms);
    }

    pub fn pct(&self, p: f64) -> f64 {
        if self.0.is_empty() {
            return f64::NAN;
        }
        let mut s = self.0.clone();
        s.sort_by(f64::total_cmp);
        s[((p * s.len() as f64) as usize).min(s.len() - 1)]
    }
}
