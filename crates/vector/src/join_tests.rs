//! What joined shapes cover, against a look at places in each of them.
use super::*;
use crate::limits::MAX_SCENE_AREA;
use crate::scan;
use crate::tests::{icons, lines as fine, Random};
use Op::*;

const CIRCLE: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const SMALL: &str = "M12 6a6 6 0 1 0 0 12 6 6 0 1 0 0-12z";
const CHECK: &str = "M7 12l3 3 6-6 1.5 1.5L10 18l-4.5-4.5z";
const FAR: &str = "M30 2h4v4h-4z";

struct Case {
    path: BezPath,
    even_odd: bool,
    op: Op,
}

fn cases(shapes: &[(&str, bool, Op)]) -> Vec<Case> {
    let case = |&(d, even_odd, op): &(&str, bool, Op)| Case {
        path: scan(d).unwrap().outline,
        even_odd,
        op,
    };
    shapes.iter().map(case).collect()
}

fn joined(cases: &[Case]) -> Vec<Joined<'_>> {
    let joined = |case: &'_ Case| (case.even_odd, case.op);
    let all = cases.iter().map(|case| {
        let (even_odd, op) = joined(case);
        Joined {
            path: &case.path,
            even_odd,
            op,
        }
    });
    all.collect()
}

/// Whether `shapes` as they are given cover `place`.
fn covers(shapes: &[(BezPath, bool, Op)], place: Point) -> bool {
    shapes
        .iter()
        .enumerate()
        .fold(false, |before, (index, (path, even_odd, op))| {
            let turns = path.winding(place);
            let own = if *even_odd {
                turns % 2 != 0
            } else {
                turns != 0
            };
            match op {
                _ if index == 0 => own,
                Union => before || own,
                Subtract => before && !own,
                Intersect => before && own,
                Exclude => before != own,
            }
        })
}

/// The steps as shapes.
fn drawn(cases: &[Case], steps: &[Step]) -> Vec<(BezPath, bool, Op)> {
    let path = |step: &Step| {
        let parts = step.parts.iter().flat_map(|part| cases[*part].path.iter());
        fine(&parts.collect())
    };
    steps
        .iter()
        .map(|step| (path(step), step.even_odd, step.op))
        .collect()
}

/// Whether both cover the same, looked at in places all over.
fn assert_same(name: &str, cases: &[Case], random: &mut Random) -> Vec<Step> {
    let shapes = joined(cases);
    let steps = steps(&shapes);
    let own: Vec<_> = cases
        .iter()
        .map(|case| (fine(&case.path), case.even_odd, case.op))
        .collect();
    let drawn = drawn(cases, &steps);
    for _ in 0..150 {
        let place = Point::new(random.between(-2.0, 36.0), random.between(-2.0, 26.0));
        assert_eq!(
            covers(&own, place),
            covers(&drawn, place),
            "{name}: {place:?} {steps:?}"
        );
    }
    steps
}

#[test]
fn what_a_fill_rule_does_takes_one_step() {
    let mut random = Random::new(1);
    let mut one = |name: &str, shapes: &[(&str, bool, Op)], parts: &[usize]| {
        let steps = assert_same(name, &cases(shapes), &mut random);
        let [step] = &steps[..] else {
            panic!("{name}: {steps:?}");
        };
        assert_eq!((&step.parts[..], step.op), (parts, Union), "{name}");
    };
    one(
        "ring",
        &[(CIRCLE, false, Union), (SMALL, false, Subtract)],
        &[0, 1],
    );
    one(
        "check",
        &[(CIRCLE, false, Union), (CHECK, false, Subtract)],
        &[0, 1],
    );
    one(
        "beside",
        &[(CIRCLE, false, Union), (FAR, false, Union)],
        &[0, 1],
    );
    one(
        "nothing taken",
        &[(CIRCLE, false, Union), (FAR, false, Subtract)],
        &[0],
    );
    one(
        "in it",
        &[(CIRCLE, false, Union), (CHECK, false, Union)],
        &[0],
    );
    one(
        "around it",
        &[(SMALL, false, Union), (CIRCLE, false, Union)],
        &[1],
    );
    one(
        "cut to it",
        &[(CIRCLE, false, Union), (CHECK, true, Intersect)],
        &[1],
    );
    one(
        "cut by more",
        &[(CHECK, false, Union), (CIRCLE, false, Intersect)],
        &[0],
    );
    one(
        "odd",
        &[
            (CIRCLE, true, Union),
            ("M0 0h20v20h-20zM4 4h4v4h-4z", true, Exclude),
        ],
        &[0, 1],
    );
    let way = "M4 4v8h30v-8z";
    one(
        "same way",
        &[(CIRCLE, false, Union), (way, false, Union)],
        &[0, 1],
    );
    let two = [
        (CIRCLE, false, Union),
        ("M8 8h3v3h-3z", false, Subtract),
        ("M13 8h3v3h-3z", false, Subtract),
    ];
    one("two holes", &two, &[0, 1, 2]);
}

#[test]
fn what_no_fill_rule_does_keeps_its_steps() {
    let mut random = Random::new(2);
    let mut many = |name: &str, shapes: &[(&str, bool, Op)], count: usize| {
        let steps = assert_same(name, &cases(shapes), &mut random);
        assert_eq!(steps.len(), count, "{name}: {steps:?}");
    };
    let over = "M12 0h20v20h-20z";
    many(
        "over the edge",
        &[(CIRCLE, false, Union), (over, false, Subtract)],
        2,
    );
    many(
        "cut",
        &[(CIRCLE, false, Union), (over, false, Intersect)],
        2,
    );
    // They run in opposite directions.
    many("union", &[(CIRCLE, false, Union), (over, false, Union)], 2);
    let holes = [
        (CIRCLE, false, Union),
        ("M8 8h6v6h-6z", false, Subtract),
        ("M10 10h6v6h-6z", false, Subtract),
    ];
    many("holes that meet", &holes, 2);
    let eight = "M4 4L20 20V4L4 20z";
    many(
        "unknown",
        &[(CIRCLE, false, Union), (eight, false, Exclude)],
        2,
    );
    // Nothing is left.
    many(
        "apart",
        &[(CIRCLE, false, Union), (FAR, false, Intersect)],
        0,
    );
    many(
        "all taken",
        &[(SMALL, false, Union), (CIRCLE, false, Subtract)],
        0,
    );
    many(
        "a line",
        &[(CIRCLE, false, Union), ("M2 2h20", false, Intersect)],
        0,
    );
    many(
        "a line less",
        &[(CIRCLE, false, Union), ("M2 2h20", false, Subtract)],
        1,
    );
}

#[test]
fn random_shapes_cover_the_same_in_fewer_steps() {
    let mut random = Random::new(3);
    let icons = icons();
    let (mut before, mut after) = (0, 0);
    for round in 0..250 {
        let mut shape = |index: usize| {
            let (x, y) = (
                random.between(-1.0, 16.0).round(),
                random.between(-1.0, 16.0).round(),
            );
            let (w, h) = (
                random.between(2.0, 14.0).round(),
                random.between(2.0, 14.0).round(),
            );
            let r = random.between(2.0, 9.0).round();
            let d = match random.below(7) {
                0 => format!("M{x} {y}h{w}v{h}h-{w}z"),
                1 => format!("M{x} {y}v{h}h{w}v-{h}z"),
                2 => format!("M{x} {y}a{r} {r} 0 1 0 {w} 0z"),
                3 => format!("M12 {y}a{r} {r} 0 1 1 0 {h} {r} {r} 0 1 1 0-{h}"),
                4 => format!("M{x} {y}l{w} {h} 3-{h}zM{y} {x}h{r}v{r}z"),
                5 => format!("M{x} {y}l{w} {h}v-{h}l-{w} {h}z"),
                _ => {
                    let parts = &icons[random.below(icons.len())].1;
                    parts[random.below(parts.len())].clone()
                }
            };
            let op = match index {
                0 => Union,
                _ => [Union, Subtract, Intersect, Exclude][random.below(4)],
            };
            (d, random.below(3) == 0, op)
        };
        let shapes: Vec<_> = (0..2 + round % 4).map(&mut shape).collect();
        let shapes: Vec<_> = shapes.iter().map(|(d, e, op)| (&d[..], *e, *op)).collect();
        let steps = assert_same(&format!("{shapes:?}"), &cases(&shapes), &mut random);
        (before, after) = (before + shapes.len(), after + steps.len());
    }
    assert!(after < before * 4 / 5, "{before} {after}");
}

/// Its rows are as fine as it is high, however wide the curves are that cross them.
#[test]
fn the_area_of_a_flat_shape_takes_no_longer() {
    let curve = "C1e5 0-1e5 1e-9 0 1e-9".repeat(100);
    let (one, two) = (format!("M0 0{curve}M0 0"), format!("M1 0{curve}z"));
    let cases = cases(&[(&one, false, Union), (&two, false, Intersect)]);
    let mut left = usize::MAX;
    let area = covered(&joined(&cases), &mut left);
    assert!(area.is_finite(), "{area}");
    let taken = usize::MAX - left;
    assert!((1_000..100_000).contains(&taken), "{taken}");
    // As far as it is not that flat, it is as exact as others.
    let flat = "M0 0h1000v1h-1000zM100 .25h100v.5h-100z";
    let cases = self::cases(&[(flat, true, Union), ("M0 0h500v1h-500z", false, Intersect)]);
    let area = covered(&joined(&cases), &mut MAX_SCENE_AREA.clone());
    assert!((area - 450.0).abs() < 5.0, "{area}");
}

#[test]
fn without_work_left_a_shape_counts_as_full() {
    let ring = cases(&[(CIRCLE, false, Union), (SMALL, false, Subtract)]);
    let ring = joined(&ring);
    let mut left = MAX_SCENE_AREA;
    let area = covered(&ring, &mut left);
    let taken = MAX_SCENE_AREA - left;
    assert!((800..1_000).contains(&taken), "{taken}");
    // The last one that begins with some left is still looked at.
    let mut left = 1;
    assert_eq!(covered(&ring, &mut left), area);
    assert_eq!(left, 0);
    let whole = covered(&ring, &mut left);
    assert!((whole - 400.0).abs() < 1e-6, "{whole}");
    let apart = cases(&[(CIRCLE, false, Union), (FAR, false, Intersect)]);
    assert_eq!(covered(&joined(&apart), &mut left), 0.0);
}

#[test]
fn the_covered_area_is_known() {
    let mut random = Random::new(5);
    let near = |name: &str, shapes: &[(&str, bool, Op)], real: f64| {
        let cases = cases(shapes);
        let shapes = joined(&cases);
        let area = covered(&shapes, &mut MAX_SCENE_AREA.clone());
        assert!(
            (area - real).abs() < 0.04 * real.max(20.0),
            "{name}: {area} {real}"
        );
        around(&shapes)
    };
    let circle = std::f64::consts::PI * 100.0;
    near("one", &[(CIRCLE, false, Union)], circle);
    near(
        "ring",
        &[(CIRCLE, false, Union), (SMALL, false, Subtract)],
        circle * 0.64,
    );
    let half = near(
        "half",
        &[
            (CIRCLE, false, Union),
            ("M12 0h20v24h-20z", false, Intersect),
        ],
        circle / 2.0,
    );
    let half = half.unwrap();
    assert!(
        (half.x0 - 12.0).abs() < 1e-6 && (half.x1 - 22.0).abs() < 1e-6,
        "{half:?}"
    );
    assert_eq!(
        near(
            "none",
            &[(CIRCLE, false, Union), (FAR, false, Intersect)],
            0.0
        ),
        None
    );
    for _ in 0..40 {
        let mut place = || {
            format!(
                "{:.1} {:.1}",
                random.between(0.0, 24.0),
                random.between(0.0, 24.0)
            )
        };
        let d = [place(), place(), place(), place(), place(), place()];
        let (one, two) = (
            format!("M{}L{}L{}z", d[0], d[1], d[2]),
            format!("M{}Q{} {}z", d[3], d[4], d[5]),
        );
        for op in [Union, Subtract, Intersect, Exclude] {
            let shapes = [(&one[..], false, Union), (&two[..], false, op)];
            let own: Vec<_> = cases(&shapes)
                .iter()
                .map(|c| (fine(&c.path), false, c.op))
                .collect();
            let places = (0..120 * 120).map(|i| {
                (
                    (i % 120) as f64 / 5.0 + 0.0937,
                    (i / 120) as f64 / 5.0 + 0.0937,
                )
            });
            let real = places.filter(|&place| covers(&own, place.into())).count() as f64 / 25.0;
            near(&format!("{shapes:?}"), &shapes, real);
        }
    }
}
