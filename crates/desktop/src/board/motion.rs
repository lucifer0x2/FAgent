//! A smooth move from one camera to another.
use super::Camera;

/// Seconds a move takes.
const DURATION: f64 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    from: Camera,
    to: Camera,
    /// When it started, in the seconds of the clock [`Motion::at`] is asked with.
    start: f64,
}

impl Motion {
    pub fn new(from: Camera, to: Camera, start: f64) -> Self {
        Self { from, to, start }
    }

    pub fn target(&self) -> Camera {
        self.to
    }

    pub fn is_over(&self, now: f64) -> bool {
        now - self.start >= DURATION
    }

    pub fn at(&self, now: f64) -> Camera {
        if self.is_over(now) {
            return self.to;
        }
        let time = ((now - self.start) / DURATION).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - time).powi(3);
        // The zoom changes by equal factors, and the origin keeps pace with it, so every point
        // of the board crosses the screen on a straight line.
        let ratio = (self.to.zoom / self.from.zoom).ln();
        let share = if ratio.abs() < 1e-6 {
            eased
        } else {
            (eased * ratio).exp_m1() / ratio.exp_m1()
        };
        let between = |from: f64, to: f64| from + (to - from) * share;
        Camera {
            zoom: between(self.from.zoom, self.to.zoom),
            x: between(self.from.x, self.to.x),
            y: between(self.from.y, self.to.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: Camera = Camera {
        zoom: 0.1,
        x: 40.0,
        y: 10.0,
    };
    const TO: Camera = Camera {
        zoom: 1.6,
        x: -900.0,
        y: -300.0,
    };

    #[test]
    fn a_move_starts_where_it_was_and_ends_exactly_on_target() {
        let motion = Motion::new(FROM, TO, 0.0);
        let start = motion.at(0.0);
        assert!((start.zoom - FROM.zoom).abs() < 1e-9 && (start.x - FROM.x).abs() < 1e-9);
        assert!(!motion.is_over(DURATION * 0.99));
        assert!(motion.is_over(DURATION));
        assert_eq!(motion.at(DURATION), TO);
        assert_eq!(motion.at(90.0), TO);
        // A clock that went back must not throw the camera away from the path.
        assert_eq!(motion.at(-1.0), start);
    }

    #[test]
    fn points_cross_the_screen_on_straight_lines_and_slow_down() {
        for to in [TO, Camera { zoom: 0.1, ..TO }] {
            let motion = Motion::new(FROM, to, 0.0);
            let at = |step: i32| motion.at(DURATION * f64::from(step) / 10.0);
            let point = |camera: Camera| camera.canvas(700.0, 450.0);
            let (first, last) = (point(at(0)), point(at(10)));
            let mut done = 0.0;
            for step in 1..10 {
                let now = point(at(step));
                let cross =
                    (now.0 - first.0) * (last.1 - first.1) - (now.1 - first.1) * (last.0 - first.0);
                assert!(cross.abs() < 1e-6, "step {step} leaves the line: {cross}");
                let zoomed = at(step).zoom;
                assert!(zoomed >= FROM.zoom && zoomed <= to.zoom, "{zoomed}");
                let eased = if to.zoom == FROM.zoom {
                    (now.0 - first.0) / (last.0 - first.0)
                } else {
                    (zoomed / FROM.zoom).ln() / (to.zoom / FROM.zoom).ln()
                };
                assert!(eased > done, "step {step} goes on");
                assert!(eased >= f64::from(step) / 10.0, "step {step} is ahead");
                done = eased;
            }
        }
    }
}
