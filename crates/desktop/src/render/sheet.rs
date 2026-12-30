//! Which part of the board its texture holds. While the camera only pans, what is drawn stays
//! as it is: the texture is a sheet whose edges meet, the window moves over it, and only what
//! comes into view is drawn, over what left it.

/// `vello_gpu` computes coverage in cells of this side. Patches start on them, so a patch gets
/// the pixels the whole board would have there.
pub(super) const CELL: i32 = 4;

/// Patches reach this far at least, so a slow pan draws one now and then instead of a sliver in
/// every frame.
const STRIDE: i32 = 64;

/// A rectangle of device pixels, from the first view's top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patch {
    pub x: (i32, i32),
    pub y: (i32, i32),
}

impl Patch {
    fn is_empty(self) -> bool {
        self.x.0 >= self.x.1 || self.y.0 >= self.y.1
    }

    fn area(self) -> i64 {
        i64::from(self.x.1 - self.x.0) * i64::from(self.y.1 - self.y.0)
    }

    fn and(self, other: Self) -> Self {
        let both = |a: (i32, i32), b: (i32, i32)| (a.0.max(b.0), a.1.min(b.1));
        Self {
            x: both(self.x, other.x),
            y: both(self.y, other.y),
        }
    }
}

#[derive(Debug)]
pub struct Sheet {
    size: (i32, i32),
    /// Never larger than `size`.
    drawn: Patch,
}

impl Sheet {
    /// How far beyond the view patches reach, at most.
    pub const AHEAD: i32 = STRIDE + CELL;

    /// A sheet that holds a view of `view` pixels and what a pan adds to it, with the view
    /// drawn: all of [`Sheet::first`].
    pub fn new(view: (u32, u32)) -> Self {
        let side = |view: u32| up(view as i32 + STRIDE, CELL);
        Self {
            size: (side(view.0), side(view.1)),
            drawn: Self::first(view),
        }
    }

    /// The longest side of a view whose sheet has sides of at most `side`.
    pub fn largest_view(side: u32) -> u32 {
        (side as i32 / CELL * CELL - STRIDE).max(1) as u32
    }

    /// What a new sheet has to be filled with.
    pub fn first(view: (u32, u32)) -> Patch {
        Patch {
            x: (0, up(view.0 as i32, CELL)),
            y: (0, up(view.1 as i32, CELL)),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.size.0 as u32, self.size.1 as u32)
    }

    /// Moves the sheet under `view`. Returns what has to be drawn now, in patches that do not
    /// cross the sheet's edges, or `None` when a new sheet is the better choice.
    pub fn show(&mut self, view: Patch) -> Option<Vec<Patch>> {
        if self.drawn.and(view).is_empty() {
            return None;
        }
        let next = Patch {
            x: reach(self.drawn.x, view.x, self.size.0),
            y: reach(self.drawn.y, view.y, self.size.1),
        };
        let kept = next.and(self.drawn);
        let beside = [(next.x.0, kept.x.0), (kept.x.1, next.x.1)].map(|x| Patch { x, y: kept.y });
        let above = [(next.y.0, kept.y.0), (kept.y.1, next.y.1)].map(|y| Patch { x: next.x, y });
        let new = beside.into_iter().chain(above);
        let new: Vec<Patch> = new.filter(|patch| !patch.is_empty()).collect();
        if new.iter().map(|patch| patch.area()).sum::<i64>() > view.area() / 2 {
            return None;
        }
        self.drawn = next;
        Some(new.into_iter().flat_map(|patch| self.cut(patch)).collect())
    }

    /// The parts of `changed` that the sheet holds, to be drawn once more: on whole cells, and not
    /// across its edges. `None` when that is so much that a new sheet is the better choice.
    pub fn again(&self, changed: impl Iterator<Item = Patch>) -> Option<Vec<Patch>> {
        /// Each one is a draw of its own.
        const MOST: usize = 8;
        let cells = |(from, to): (i32, i32)| (from.div_euclid(CELL) * CELL, up(to, CELL));
        let mut again = Vec::new();
        for patch in changed {
            let patch = Patch {
                x: cells(patch.x),
                y: cells(patch.y),
            };
            let held = patch.and(self.drawn);
            if !held.is_empty() {
                again.push(held);
            }
        }
        let area = again.iter().map(|patch| patch.area()).sum::<i64>();
        if again.len() > MOST || area > self.drawn.area() / 2 {
            return None;
        }
        Some(
            again
                .into_iter()
                .flat_map(|patch| self.cut(patch))
                .collect(),
        )
    }

    /// Where a point of the board is on the sheet.
    pub fn at(&self, x: i32, y: i32) -> (i32, i32) {
        (x.rem_euclid(self.size.0), y.rem_euclid(self.size.1))
    }

    /// `patch` in parts that do not cross the sheet's edges.
    fn cut(&self, patch: Patch) -> impl Iterator<Item = Patch> {
        let rows = parts(patch.y, self.size.1);
        parts(patch.x, self.size.0).flat_map(move |x| rows.clone().map(move |y| Patch { x, y }))
    }
}

fn up(value: i32, step: i32) -> i32 {
    -(-value).div_euclid(step) * step
}

/// `drawn` moved just enough to hold `view`, within `size`.
fn reach(drawn: (i32, i32), view: (i32, i32), size: i32) -> (i32, i32) {
    if view.1 > drawn.1 {
        let end = up(view.1, STRIDE);
        (drawn.0.max(end - size), end)
    } else if view.0 < drawn.0 {
        let start = view.0.div_euclid(STRIDE) * STRIDE;
        (start, drawn.1.min(start + size))
    } else {
        drawn
    }
}

fn parts((from, to): (i32, i32), size: i32) -> impl Iterator<Item = (i32, i32)> + Clone {
    (from.div_euclid(size)..=(to - 1).div_euclid(size))
        .map(move |turn| (from.max(turn * size), to.min((turn + 1) * size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet whose texels remember which point of the board was drawn there.
    struct Drawn {
        sheet: Sheet,
        view: (u32, u32),
        texels: Vec<Option<(i32, i32)>>,
        patches: usize,
    }

    impl Drawn {
        fn new(view: (u32, u32)) -> Self {
            let sheet = Sheet::new(view);
            let (width, height) = sheet.size();
            let mut drawn = Self {
                sheet,
                view,
                texels: vec![None; (width * height) as usize],
                patches: 0,
            };
            drawn.draw(Sheet::first(view));
            drawn
        }

        fn texel(&mut self, x: i32, y: i32) -> &mut Option<(i32, i32)> {
            let (left, top) = self.sheet.at(x, y);
            &mut self.texels[(top * self.sheet.size.0 + left) as usize]
        }

        fn draw(&mut self, patch: Patch) {
            let [left, top] = [patch.x, patch.y].map(|side| side.0 % CELL);
            assert_eq!((left, top), (0, 0), "{patch:?}");
            let at = self.sheet.at(patch.x.0, patch.y.0);
            assert!(at.0 + patch.x.1 - patch.x.0 <= self.sheet.size.0);
            assert!(at.1 + patch.y.1 - patch.y.0 <= self.sheet.size.1);
            self.patches += 1;
            for y in patch.y.0..patch.y.1 {
                for x in patch.x.0..patch.x.1 {
                    *self.texel(x, y) = Some((x, y));
                }
            }
        }

        /// Shows the view at `x`, `y`; false when a new sheet is needed.
        fn show(&mut self, x: i32, y: i32) -> bool {
            let (width, height) = (self.view.0 as i32, self.view.1 as i32);
            let view = Patch {
                x: (x, x + width),
                y: (y, y + height),
            };
            let Some(patches) = self.sheet.show(view) else {
                return false;
            };
            for patch in patches {
                self.draw(patch);
            }
            for y in (view.y.0..view.y.1).step_by(3) {
                for x in (view.x.0..view.x.1).step_by(3) {
                    assert_eq!(*self.texel(x, y), Some((x, y)));
                }
            }
            true
        }
    }

    #[test]
    fn every_view_of_a_long_walk_is_on_the_sheet() {
        for view in [(450, 297), (264, 400), (601, 330)] {
            let mut drawn = Drawn::new(view);
            let (mut x, mut y, mut seed) = (0, 0, 7_u32);
            for step in 0..400 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                // Steps of up to a tenth of the view that keep a direction for a while.
                let far = |bits: u32, side: u32| (bits % (side / 10)) as i32;
                let way = if step / 40 % 2 == 0 { 1 } else { -1 };
                x += way * far(seed >> 8, view.0);
                y -= way * far(seed >> 16, view.1) * (step / 80 % 3 - 1);
                assert!(drawn.show(x, y), "step {step} of {view:?}");
            }
        }
    }

    #[test]
    fn the_largest_view_has_a_sheet_that_fits() {
        for side in [2048, 8191, 16384] {
            let view = Sheet::largest_view(side);
            assert!(Sheet::new((view, view)).size().0 <= side);
            assert!(view + STRIDE as u32 + CELL as u32 > side);
        }
    }

    #[test]
    fn a_slow_pan_draws_now_and_then() {
        let mut drawn = Drawn::new((400, 300));
        for y in 1..=STRIDE {
            assert!(drawn.show(0, y));
        }
        let patches = drawn.patches;
        assert!(patches <= 5, "{patches} for {STRIDE} steps");
        for y in (STRIDE - 20..STRIDE).rev() {
            assert!(drawn.show(0, y));
        }
        assert_eq!(drawn.patches, patches, "a small step back is still there");
    }

    #[test]
    fn a_jump_asks_for_a_new_sheet() {
        assert!(!Drawn::new((400, 300)).show(0, 299));
        assert!(!Drawn::new((400, 300)).show(-5000, 0));
        assert!(!Drawn::new((400, 300)).show(170, 170));
        assert!(Drawn::new((400, 300)).show(-60, 60));
    }
}
