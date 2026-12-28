//! Where a page's frames sit on the board. `Arrange::Packed` is the port of `fitFrameBoard` in
//! `web/src/scene/frameLayout.ts` (with `skyline.ts`); `layout_fixture.json` holds boards computed
//! by the web code.
use super::FrameSpec;
use fagent_engine_wasm::Placement;

const FRAME_GAP: f64 = 64.0;
const FRAME_LABEL: f64 = 32.0;
/// The screen area boards are laid out for; see `REFERENCE_VIEW` in the web code.
const REFERENCE: (f64, f64) = (800.0, 500.0);
const LABEL_SCREEN: f64 = 28.0;
/// Bounded target-width search, log-spaced between the widest frame and one long row.
const CANDIDATES: i32 = 40;
const EPS: f64 = 1e-6;

/// How frames fill the board; both keep the authored order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    /// Rows from left to right, one below the other.
    Rows,
    /// Each frame at the highest free spot, as in the web viewer.
    Packed,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    pub frames: Vec<Placement>,
    pub width: f64,
    pub height: f64,
}

impl Board {
    /// Scene px above every frame that no other frame reaches into.
    pub fn headroom(&self) -> f64 {
        // The first frame sits at the top, under nothing but its label band.
        self.frames.first().map_or(0.0, |first| first.y) + FRAME_GAP
    }

    /// The box around all frames, without the first row's label band.
    pub fn extent(&self) -> [f64; 4] {
        let top = self
            .frames
            .iter()
            .map(|at| at.y)
            .fold(self.height, f64::min);
        [0.0, top, self.width, self.height - top]
    }
}

/// Stable authored order, real dimensions, a label band above each frame, and an envelope that
/// reads well at Fit. `height` gives a frame's shown height (a hug frame's computed one).
pub fn fit_frame_board(
    frames: &[FrameSpec],
    arrange: Arrange,
    height: impl Fn(&FrameSpec) -> f64,
) -> Board {
    let sizes: Vec<(f64, f64)> = frames.iter().map(|f| (f.width, height(f))).collect();
    let packed = fit(&sizes, arrange);
    Board {
        frames: frames
            .iter()
            .zip(&sizes)
            .zip(&packed.places)
            .map(|((frame, &(width, height)), &(x, y))| Placement {
                id: frame.id.clone(),
                x,
                y,
                width,
                height,
            })
            .collect(),
        width: packed.width,
        height: packed.height,
    }
}

#[derive(Default)]
struct Packed {
    places: Vec<(f64, f64)>,
    width: f64,
    height: f64,
}

fn fit(sizes: &[(f64, f64)], arrange: Arrange) -> Packed {
    let mut label = FRAME_LABEL;
    let mut packed = pack(sizes, arrange, label);
    if sizes.is_empty() {
        return packed;
    }
    for _ in 0..16 {
        let unit = 1f64
            .max(packed.width / REFERENCE.0)
            .max(packed.height / REFERENCE.1);
        let desired = FRAME_LABEL.max(LABEL_SCREEN * unit);
        if desired <= label + 0.01 {
            break;
        }
        // Monotonic clearance: the board grows with its labels, so this settles quickly.
        label = desired * 1.1;
        packed = pack(sizes, arrange, label);
    }
    packed
}

fn pack(sizes: &[(f64, f64)], arrange: Arrange, label: f64) -> Packed {
    if sizes.is_empty() {
        return Packed::default();
    }
    let ratio = REFERENCE.0 / REFERENCE.1;
    let min = sizes.iter().fold(0f64, |max, size| max.max(size.0));
    let max = sizes
        .iter()
        .fold(-FRAME_GAP, |sum, size| sum + size.0 + FRAME_GAP);
    let mut limits = vec![min, max];
    limits.extend(
        (1..CANDIDATES).map(|i| min * (max / min).powf(f64::from(i) / f64::from(CANDIDATES))),
    );
    limits.sort_by(f64::total_cmp);
    limits.dedup();
    let area: f64 = sizes.iter().map(|size| size.0 * (size.1 + label)).sum();
    let mut best = Packed::default();
    let mut score = f64::INFINITY;
    for limit in limits {
        let packed = match arrange {
            Arrange::Rows => rows(sizes, label, limit),
            Arrange::Packed => skyline(sizes, label, limit),
        };
        // The score is at least width / ratio, and wider limits pack wider: none can win now.
        if packed.width / ratio > score {
            break;
        }
        let envelope = (packed.width / ratio).max(packed.height);
        let wasted = 1.0 - area / (packed.width * packed.height);
        let wraps = packed.places.iter().any(|at| at.1 != packed.places[0].1);
        let penalty = if sizes.len() <= 3 && wraps { 0.3 } else { 0.0 };
        let next = envelope * (1.0 + wasted * 0.12 + penalty);
        if next < score - 1e-9 {
            best = packed;
            score = next;
        }
    }
    best
}

/// Fills rows of `limit` width, each as high as its highest frame; the frames of a row share
/// their top edge.
fn rows(sizes: &[(f64, f64)], label: f64, limit: f64) -> Packed {
    let mut packed = Packed::default();
    let (mut x, mut top, mut highest) = (0.0, label, 0f64);
    for &(width, height) in sizes {
        if x > 0.0 && x + width > limit + EPS {
            top += highest + FRAME_GAP + label;
            (x, highest) = (0.0, 0.0);
        }
        packed.places.push((x, top));
        packed.width = packed.width.max(x + width);
        packed.height = packed.height.max(top + height);
        highest = highest.max(height);
        x += width + FRAME_GAP;
    }
    packed
}

/// One step of the skyline: the next free top over `[x, end)`, the gap below included.
#[derive(Clone, Copy)]
struct Step {
    x: f64,
    end: f64,
    y: f64,
}

/// Packs the frames (with their label band) in authored order into `limit` width, each at the
/// highest free spot on the skyline, then leftmost. A frame never sits above and left of an
/// earlier one, so the authored order reads left to right, top to bottom.
fn skyline(sizes: &[(f64, f64)], label: f64, limit: f64) -> Packed {
    let right = sizes.iter().fold(limit, |max, size| max.max(size.0)) + FRAME_GAP;
    let mut steps = vec![Step {
        x: 0.0,
        end: right,
        y: 0.0,
    }];
    // Top-left corners not dominated by a later one (x ascending, y descending).
    let mut corners: Vec<(f64, f64)> = Vec::new();
    let mut packed = Packed::default();
    for &(width, height) in sizes {
        let height = height + label;
        let span = width + FRAME_GAP;
        let mut best: Option<(f64, f64)> = None;
        for (k, step) in steps.iter().enumerate() {
            let x = step.x;
            if x + span > right + EPS {
                break;
            }
            let beaten = |top: f64| best.is_some_and(|best| top >= best.1 - EPS);
            if beaten(step.y) {
                continue;
            }
            // Reading order: nothing earlier may start right of and below this corner.
            let mut top = corners
                .iter()
                .find(|corner| corner.0 > x + EPS)
                .map_or(0.0, |corner| corner.1);
            for over in steps[k..].iter().take_while(|over| over.x < x + span - EPS) {
                top = top.max(over.y);
                if beaten(top) {
                    break;
                }
            }
            if !beaten(top) {
                best = Some((x, top));
            }
        }
        let (x, y) = best.expect("the strip is as wide as the widest frame");
        packed.places.push((x, y + label));
        steps = raise(&steps, x, x + span, y + height + FRAME_GAP);
        corners.retain(|corner| corner.0 > x + EPS || corner.1 > y + EPS);
        corners.push((x, y));
        corners.sort_by(|a, b| a.0.total_cmp(&b.0));
        packed.width = packed.width.max(x + width);
        packed.height = packed.height.max(y + height);
    }
    packed
}

/// The skyline with `[from, to)` raised to `y`, equal neighbours merged.
fn raise(steps: &[Step], from: f64, to: f64, y: f64) -> Vec<Step> {
    let mut next: Vec<Step> = Vec::with_capacity(steps.len() + 2);
    let mut push = |x: f64, end: f64, y: f64| {
        if end - x <= EPS {
            return;
        }
        match next.last_mut() {
            Some(last) if (last.y - y).abs() <= EPS => last.end = end,
            _ => next.push(Step { x, end, y }),
        }
    };
    for step in steps.iter().filter(|step| step.x < from - EPS) {
        push(step.x, step.end.min(from), step.y);
    }
    push(from, to, y);
    for step in steps.iter().filter(|step| step.end > to + EPS) {
        push(step.x.max(to), step.end, step.y);
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::collections::BTreeMap;

    #[derive(Deserialize)]
    struct Case {
        sizes: Vec<(f64, f64)>,
        width: f64,
        height: f64,
        at: Vec<(f64, f64)>,
    }

    #[test]
    fn packed_boards_equal_the_web_viewer() {
        let cases: BTreeMap<String, Case> =
            serde_json::from_str(include_str!("layout_fixture.json")).unwrap();
        assert_eq!(cases.len(), 5);
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
        for (name, case) in cases {
            let packed = fit(&case.sizes, Arrange::Packed);
            assert!(near(packed.width, case.width), "{name} width");
            assert!(near(packed.height, case.height), "{name} height");
            assert_eq!(packed.places.len(), case.at.len(), "{name}");
            for (i, (a, b)) in packed.places.iter().zip(&case.at).enumerate() {
                assert!(near(a.0, b.0) && near(a.1, b.1), "{name} {i}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn rows_fill_in_the_authored_order() {
        // Short frames beside high ones: packing would put later ones below the first.
        let sizes: Vec<(f64, f64)> = (0..14)
            .map(|i| match i % 3 {
                0 => (390.0, 300.0),
                1 => (1440.0, 900.0),
                _ => (768.0, 1024.0 + 100.0 * f64::from(i)),
            })
            .collect();
        let board = fit(&sizes, Arrange::Rows);
        let (mut row, mut end) = (board.places[0].1, 0.0);
        let mut wraps = 0;
        for (i, (&(x, y), &(width, height))) in board.places.iter().zip(&sizes).enumerate() {
            if y == row {
                let left = if i == 0 { 0.0 } else { end + FRAME_GAP };
                assert_eq!(x, left, "{i} follows the one before it");
            } else {
                assert_eq!(x, 0.0, "{i} starts a row");
                let above = (0..i).map(|j| board.places[j].1 + sizes[j].1);
                assert!(y > above.fold(0.0, f64::max) + FRAME_GAP, "{i} clears it");
                wraps += 1;
            }
            (row, end) = (y, x + width);
            assert!(end <= board.width && y + height <= board.height);
        }
        assert!(wraps > 0, "one row of 14 frames does not read at Fit");
        assert_ne!(board.places, fit(&sizes, Arrange::Packed).places);
    }
}
