//! A path as something to go along: where one is after some distance, and which way it leads there.
use crate::coarse::directions;
use crate::outline::ink;
use kurbo::{BezPath, ParamCurve, ParamCurveArclen, PathSeg, Point, Rect, Vec2};

/// How exact lengths are, as a share of the size of the path.
const EXACT: f64 = 1e-5;

#[derive(Clone, Debug)]
pub struct Track {
    /// With the distance at which each begins. Those without a length are left out.
    segments: Vec<(f64, PathSeg)>,
    length: f64,
    ink: Rect,
    accuracy: f64,
}

impl Track {
    /// `None` for a path without a length. One of several subpaths goes on in the next.
    pub fn new(path: &BezPath) -> Option<Self> {
        let ink = ink(path)?;
        let accuracy = EXACT * ink.width().max(ink.height());
        let (mut segments, mut length) = (Vec::new(), 0.0);
        for segment in path.segments() {
            let own = segment.arclen(accuracy);
            if own > 0.0 {
                segments.push((length, segment));
                length += own;
            }
        }
        (length > 0.0 && length.is_finite()).then_some(Self {
            segments,
            length,
            ink,
            accuracy,
        })
    }

    pub fn length(&self) -> f64 {
        self.length
    }

    /// Around all of the path.
    pub fn ink(&self) -> Rect {
        self.ink
    }

    /// The place `distance` along the path, and the direction there, of length 1. `None` before it
    /// begins and after it ends.
    pub fn at(&self, distance: f64) -> Option<(Point, Vec2)> {
        if !(0.0..=self.length).contains(&distance) {
            return None;
        }
        let next = self
            .segments
            .partition_point(|(start, _)| *start <= distance);
        let (start, segment) = self.segments.get(next.saturating_sub(1))?;
        let share = segment.inv_arclen(distance - start, self.accuracy);
        let share = share.clamp(0.0, 1.0);
        // The part after it, or the one before where nothing is left.
        let way = match share < 1.0 {
            true => directions(&segment.subsegment(share..1.0)).map(|[first, _]| first),
            false => None,
        };
        let way = way.or_else(|| directions(segment).map(|[_, last]| last))?;
        Some((segment.eval(share), way))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn track(d: &str) -> Track {
        Track::new(&scan(d).unwrap().outline).unwrap()
    }

    #[test]
    fn it_goes_around_a_circle_evenly() {
        let circle = track("M0 50A50 50 0 0 1 100 50");
        assert!((circle.length() - PI * 50.0).abs() < 0.05);
        for i in 0..=20 {
            let angle = PI * i as f64 / 20.0;
            let (place, way) = circle.at(circle.length() * i as f64 / 20.0).unwrap();
            let real = Point::new(50.0 - 50.0 * angle.cos(), 50.0 - 50.0 * angle.sin());
            assert!((place - real).hypot() < 0.05, "{i}: {place:?} {real:?}");
            let real = Vec2::from_angle(angle - FRAC_PI_2);
            assert!((way - real).hypot() < 2e-3, "{i}: {way:?} {real:?}");
        }
        assert!(circle.at(-0.1).is_none() && circle.at(circle.length() + 0.1).is_none());
    }

    #[test]
    fn it_goes_on_in_the_next_subpath_and_over_what_has_no_length() {
        let two = track("M0 0h10l0 0M20 5v10z");
        assert_eq!(two.length(), 30.0);
        assert_eq!(
            two.at(5.0).unwrap(),
            (Point::new(5.0, 0.0), Vec2::new(1.0, 0.0))
        );
        assert_eq!(
            two.at(12.0).unwrap(),
            (Point::new(20.0, 7.0), Vec2::new(0.0, 1.0))
        );
        assert_eq!(
            two.at(30.0).unwrap(),
            (Point::new(20.0, 5.0), Vec2::new(0.0, -1.0))
        );
        assert_eq!(two.ink(), Rect::new(0.0, 0.0, 20.0, 15.0));
    }

    #[test]
    fn it_has_a_direction_where_a_curve_begins_without_one() {
        let hook = track("M0 0C0 0 0 0 30 40");
        let (place, way) = hook.at(0.0).unwrap();
        assert_eq!(place, Point::ZERO);
        assert!((way - Vec2::new(0.6, 0.8)).hypot() < 1e-9, "{way:?}");
        assert!(Track::new(&scan("M5 5h0z").unwrap().outline).is_none());
        assert!(Track::new(&scan("M5 5").unwrap().outline).is_none());
    }
}
