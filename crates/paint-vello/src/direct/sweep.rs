//! Which boxes lie over each other, within a budget: a plan is made while a frame waits for it.
use std::ops::ControlFlow;
use vello_common::kurbo::Rect;

/// What making a plan may still cost, in steps of about a nanosecond.
///
/// Designs need a small part of it. It is there for thousands of parts on one spot, where finding
/// out what adds up takes longer than drawing the layers it would save. What is not found out keeps
/// its layer or filter.
#[derive(Debug)]
pub(crate) struct Work {
    left: usize,
    /// Of `left`, for the question being asked: one that is too hard does not use up the rest.
    question: usize,
    #[cfg(test)]
    pub spent: usize,
}

/// The budget did not suffice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GaveUp;

impl Work {
    const PLAN: usize = 6_000_000;
    const QUESTION: usize = 1_500_000;

    pub fn new() -> Self {
        Self {
            left: Self::PLAN,
            question: 0,
            #[cfg(test)]
            spent: 0,
        }
    }

    /// Another question.
    pub fn ask(&mut self) {
        self.question = Self::QUESTION.min(self.left);
    }

    pub fn is_over(&self) -> bool {
        self.left == 0
    }

    pub fn spend(&mut self, steps: usize) -> Result<(), GaveUp> {
        #[cfg(test)]
        {
            self.spent += steps;
        }
        self.left = self.left.saturating_sub(steps);
        self.question = self.question.saturating_sub(steps);
        match self.question {
            0 => Err(GaveUp),
            _ => Ok(()),
        }
    }
}

/// Calls `f` with sets of `parts` such that whatever shares a point is within one of them, until it
/// breaks: not with every subset, so `f` has to look for something that only grows with more
/// parts. A part that is not `alive` any more is left out of further sets.
pub(super) fn each_stack<T: Copy>(
    parts: &mut [T],
    area: impl Fn(&T) -> Rect,
    alive: impl Fn(&T) -> bool,
    work: &mut Work,
    f: impl FnMut(&[T], &mut Work) -> Result<ControlFlow<()>, GaveUp>,
) -> Result<(), GaveUp> {
    // Along the side on which fewer of them are next to each other: rows of a list are not
    // compared with all the others.
    let (mut all, mut widths, mut heights) = (None::<Rect>, 0.0, 0.0);
    for part in parts.iter() {
        let area = area(part);
        all = Some(all.map_or(area, |all| all.union(area)));
        (widths, heights) = (widths + area.width(), heights + area.height());
    }
    let Some(all) = all else { return Ok(()) };
    if widths * all.height() <= heights * all.width() {
        sweep(parts, area, alive, work, f)
    } else {
        let turned = |part: &T| {
            let r = area(part);
            Rect::new(r.y0, r.x0, r.y1, r.x1)
        };
        sweep(parts, turned, alive, work, f)
    }
}

fn sweep<T: Copy>(
    parts: &mut [T],
    area: impl Fn(&T) -> Rect,
    alive: impl Fn(&T) -> bool,
    work: &mut Work,
    mut f: impl FnMut(&[T], &mut Work) -> Result<ControlFlow<()>, GaveUp>,
) -> Result<(), GaveUp> {
    work.spend(20 * parts.len())?;
    parts.sort_by(|a, b| area(a).x0.total_cmp(&area(b).x0));
    let (mut open, mut column, mut stack) = (Vec::<T>::new(), Vec::<T>::new(), Vec::<T>::new());
    for part in parts.iter() {
        let from = area(part);
        // One without a size is not even next to itself.
        if !alive(part) || !(from.x1 > from.x0 && from.y1 > from.y0) {
            continue;
        }
        open.retain(|other| area(other).x1 > from.x0 && alive(other));
        open.push(*part);
        // All of them reach `from.x0`; those next to this part in the other direction matter.
        column.clear();
        column.extend(open.iter().filter(|other| {
            let other = area(other);
            other.y1 > from.y0 && other.y0 < from.y1
        }));
        work.spend(3 * open.len() + 12 * column.len())?;
        column.sort_by(|a, b| area(a).y0.total_cmp(&area(b).y0));
        stack.clear();
        // Where the first of the stack ends.
        let mut end = f64::INFINITY;
        for part in &column {
            let Rect { y0, y1, .. } = area(part);
            // A stack that only grows is part of a later one.
            if end <= y0 {
                work.spend(4 * stack.len())?;
                if f(&stack, work)?.is_break() {
                    return Ok(());
                }
                stack.retain(|other| area(other).y1 > y0);
                let ends = stack.iter().map(|other| area(other).y1);
                end = ends.fold(f64::INFINITY, f64::min);
            }
            end = end.min(y1);
            stack.push(*part);
        }
        work.spend(2 * stack.len())?;
        if f(&stack, work)?.is_break() {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depth(parts: &mut [Rect]) -> usize {
        let mut most = 0;
        let mut work = Work::new();
        work.ask();
        let done = each_stack(
            parts,
            |r| *r,
            |_| true,
            &mut work,
            |stack, _| {
                most = most.max(stack.len());
                Ok(ControlFlow::Continue(()))
            },
        );
        assert_eq!(done, Ok(()));
        most
    }

    #[test]
    fn stacks_are_as_deep_as_the_deepest_point() {
        // Against every corner of every pair, on a small grid.
        let mut seed = 7_u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..400 {
            let mut boxes: Vec<Rect> = (0..next(14) + 1)
                .map(|_| {
                    let (x, y) = (next(12) as f64, next(12) as f64);
                    Rect::new(x, y, x + next(6) as f64, y + next(6) as f64)
                })
                .collect();
            let at = |x: f64, y: f64| {
                let holds = |r: &&Rect| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1;
                boxes.iter().filter(holds).count()
            };
            let deepest = (0..18 * 18).map(|i| at(f64::from(i % 18), f64::from(i / 18)));
            let deepest = deepest.max().unwrap();
            assert_eq!(depth(&mut boxes.clone()), deepest, "{boxes:?}");
            boxes.reverse();
            assert_eq!(depth(&mut boxes), deepest);
        }
    }

    #[test]
    fn it_gives_up_on_too_many_and_goes_on_with_the_next_question() {
        let mut work = Work::new();
        let mut same = vec![Rect::new(0.0, 0.0, 9.0, 9.0); 20_000];
        let on = |_: &[Rect], _: &mut Work| Ok(ControlFlow::Continue(()));
        work.ask();
        assert_eq!(
            each_stack(&mut same, |r| *r, |_| true, &mut work, on),
            Err(GaveUp)
        );
        assert!(!work.is_over());
        work.ask();
        assert_eq!(
            each_stack(&mut same[..9], |r| *r, |_| true, &mut work, on),
            Ok(())
        );
    }
}
