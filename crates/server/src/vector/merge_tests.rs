//! What becomes one path and which fills are left out. The picture must stay the same.
use super::*;

#[test]
fn shapes_are_joined_where_the_picture_stays_the_same() {
    let even_odd = |d: &str| Shape {
        even_odd: true,
        ..filled(d)
    };
    let faint = |shape: Shape| Shape {
        opacity: 0.5,
        ..shape
    };
    for (shapes, entries_left) in [
        (vec![filled(LEFT), filled(BESIDE)], 1),
        // One path would have a hole where they overlap.
        (vec![filled(LEFT), filled(RIGHT_BACK)], 2),
        (vec![even_odd(LEFT), even_odd(BESIDE)], 1),
        (vec![even_odd(LEFT), even_odd("M4 4h8v8H4z")], 2),
        (vec![filled(LEFT), even_odd(BESIDE)], 2),
        // Between the pieces of the first, whose box holds it.
        (
            vec![filled("M1 1h4v4H1zM19 1h4v4h-4z"), filled("M10 1v4h4V1z")],
            1,
        ),
        (vec![stroked(LEFT), stroked(RIGHT_BACK), stroked(CHECK)], 1),
        // One path would lose the darker crossing.
        (vec![faint(stroked(LEFT)), faint(stroked(RIGHT_BACK))], 2),
        (vec![faint(stroked("M2 2h4")), faint(stroked("M2 20h4"))], 1),
        // Nor that of a dot, which has no segment.
        (vec![faint(stroked("M8 2z")), faint(stroked("M2 2h9"))], 2),
        (vec![faint(stroked("M8 9z")), faint(stroked("M2 2h9"))], 1),
        (vec![faint(filled(LEFT)), faint(filled(BESIDE))], 1),
        (vec![faint(filled(LEFT)), filled(BESIDE)], 2),
        (vec![dot(LEFT), dot("M19 19h4v4h-4z")], 1),
        // The second fill lies over the first stroke.
        (vec![dot(LEFT), dot("M14.5 5h8v8h-8z")], 2),
        // Only neighbors: what is between them could lie over the first.
        (vec![filled(LEFT), stroked(CHECK), filled(BESIDE)], 3),
    ] {
        let drawing = drawing(shapes);
        let (props, _) = made(drawing.clone(), json!({}));
        assert_eq!(entries(&props), entries_left, "{props}");
        same_picture(&drawing, &props, "#182230");
    }
    let rule = icon(vec![even_odd(LEFT), even_odd(BESIDE)], json!({})).0;
    let path = format!("{LEFT}{BESIDE}");
    assert_eq!(
        rule,
        json!({"path":path,"fillRule":"evenodd","fill":"#182230"})
    );
    let dashes = |d: &str| {
        let mut shape = stroked(d);
        shape.stroke.as_mut().unwrap().dash = Some([0.02, 0.02]);
        shape
    };
    let shapes = vec![dashes("M1 1h12v12h12v12"), dashes("M1 3v20h20v-8")];
    assert_eq!(entries(&icon(shapes, json!({})).0), 2);
}

/// Dots in outline icons are filled and stroked, and the stroke alone paints them.
#[test]
fn a_fill_under_its_own_stroke_is_left_out() {
    for d in ["M6.5 7.5a1 1 0 1 0 2 0 1 1 0 1 0-2 0", "M7 7h1v1H7z"] {
        let shapes = || vec![stroked(CHECK), dot(d)];
        let (props, recolor) = icon(shapes(), json!({}));
        assert_eq!(props["path"], json!(format!("{CHECK}{d}")));
        assert_eq!((props.get("fill"), recolor), (None, Some(Recolor::Stroke)));
        same_picture(&drawing(shapes()), &props, "#182230");
        // Wide enough still, or not, or nobody knows.
        let keeps = |width: Value| {
            let own = json!({"stroke":{ "width": width }});
            icon(shapes(), own).0.get("fill").is_some()
        };
        assert!(!keeps(json!(2)) && keeps(json!(0.25)) && keeps(json!({"tokenId":"thin"})));
        // Also when only a state thins the line.
        let keeps = |width: Value| {
            let own =
                json!({"states":{"hover":{"stroke":{ "width": width }},"focus":{"opacity":1}}});
            icon(shapes(), own).0.get("fill").is_some()
        };
        assert!(!keeps(json!(2)) && keeps(json!(0.25)) && keeps(json!({"tokenId":"thin"})));
    }
    // Lucide's dot, half as wide as its stroke, which covers all of it.
    let shapes = || vec![stroked(CHECK), dot("M7 7.5a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0")];
    let (props, _) = icon(shapes(), json!({}));
    same_picture(&drawing(shapes()), &props, "#182230");
    // A color that cannot be seen makes no second color.
    let hidden = shape(
        "M7 7h1v1H7z",
        Some(literal("#FF0000")),
        Some(literal("#0000FF")),
    );
    let (props, recolor) = icon(vec![hidden], json!({}));
    assert_eq!(props["stroke"]["color"], json!("#0000FF"));
    assert_eq!(recolor, Some(Recolor::Stroke));
    // The fill shows: too wide, closed by the fill only, dashed, or through a stroke with an alpha.
    let round = |d: &str| dot(d);
    let mut dashed = dot("M7 7h1v1H7z");
    dashed.stroke.as_mut().unwrap().dash = Some([1.0, 1.0]);
    let mut faint = dot("M7 7h1v1H7z");
    faint.stroke.as_mut().unwrap().ink.opacity = 0.5;
    for shape in [round("M7 7h3v3H7z"), round("M7 7h9v2"), dashed, faint] {
        let (props, _) = icon(vec![shape.clone()], json!({}));
        assert!(props.get("fill").is_some(), "{props}");
        same_picture(&drawing(vec![shape]), &props, "#182230");
    }
}

/// Looking for such fills takes long, so there is a limit for each file. A fill that nobody looked
/// at stays, and the picture is the same.
#[test]
fn the_first_dots_of_a_file_are_looked_at() {
    let dots = |count: usize| -> Vec<Shape> {
        let at = |i: usize| (1 + i % 5 * 5, 3 + i / 5 * 5);
        let dots = (0..count).map(at);
        dots.map(|(x, y)| dot(&format!("M{x} {y}a1 1 0 1 0 2 0 1 1 0 1 0-2 0")))
            .collect()
    };
    let wide = json!({"stroke":{"width":2}});
    assert_eq!(icon(dots(11), json!({})).1, Some(Recolor::Stroke));
    assert_eq!(icon(dots(5), wide).1, Some(Recolor::Stroke));
    let (props, recolor) = icon(dots(20), json!({}));
    assert_eq!(recolor, Some(Recolor::Both));
    same_picture(&drawing(dots(20)), &props, "#182230");
}

/// SplitMix64: the same drawings in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % end as u64) as usize
    }

    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }

    fn path(&mut self) -> String {
        let (x, y) = (1 + self.below(18), 1 + self.below(18));
        let (w, h) = (1 + self.below(6), 1 + self.below(6));
        let r = self.of(&[0.5, 1.0, 2.5]);
        match self.below(7) {
            0 => format!("M{x} {y}h{w}v{h}h-{w}z"),
            1 => format!("M{x} {y}v{h}h{w}v-{h}z"),
            2 => format!("M{x} {y}h6v6h-6zM{0} {1}v2h2v-2z", x + 2, y + 2),
            3 => format!("M{x} {y}a{r} {r} 0 1 0 {0} 0 {r} {r} 0 1 0-{0} 0", 2.0 * r),
            4 => format!("M{x} {y}l{w} {h}-{w} 2"),
            5 => format!("M{x} {y}l{w} {h}"),
            _ => format!("M{x} {y}c{w} 0 {w} {h} 0 {h}s-3-3 3-{h}"),
        }
    }

    /// Up to six shapes that often have the same paint. `colors` gives those of the drawing.
    fn drawing(&mut self, colors: &[Color]) -> Drawing {
        let mut shapes: Vec<Shape> = Vec::new();
        for _ in 0..2 + self.below(5) {
            let d = self.path();
            if let Some(last) = shapes.last().filter(|_| self.below(3) > 0) {
                shapes.push(Shape { d, ..last.clone() });
                continue;
            }
            // Strokes, both, or fills.
            let kind = self.below(8);
            let (fill, stroke) = (self.of(colors), self.of(colors));
            let mut shape = shape(&d, (kind > 2).then_some(fill), (kind < 5).then_some(stroke));
            // With both paints it would be one of a group, which a vector does not have.
            if !(3..5).contains(&kind) {
                shape.opacity = self.of(&[1.0, 1.0, 0.5]);
            }
            shape.even_odd = self.below(3) == 0;
            if let Some(ink) = &mut shape.fill {
                ink.opacity = self.of(&[1.0, 1.0, 0.4]);
            }
            if let Some(stroke) = &mut shape.stroke {
                stroke.width = self.of(&[1.0, 1.5, 3.0]);
                stroke.cap = self.of(&["round", "round", "butt", "square"]);
                stroke.join = self.of(&["round", "round", "miter", "bevel"]);
                stroke.dash = self.of(&[None, None, None, Some([2.0, 1.5])]);
                stroke.ink.opacity = self.of(&[1.0, 1.0, 0.6]);
            }
            shapes.push(shape);
        }
        drawing(shapes)
    }
}

#[test]
fn random_drawings_look_the_same_as_props() {
    let red = literal("#E11D48");
    let palettes = [
        vec![Color::Current],
        vec![red.clone()],
        vec![red.clone(), literal("#E11D4866")],
        vec![red, literal("#2563EB"), literal("#16A34A80")],
    ];
    let mut random = Random(61);
    let (mut shapes, mut left) = (0, 0);
    for round in 0..600 {
        let drawing = random.drawing(&palettes[round % palettes.len()]);
        let (props, _) = made(drawing.clone(), json!({}));
        same_picture(&drawing, &props, "#182230");
        shapes += drawing.shapes.len();
        left += entries(&props);
    }
    // It would prove nothing if nothing were joined.
    assert!(left * 10 < shapes * 9, "{left} entries of {shapes} shapes");
}
