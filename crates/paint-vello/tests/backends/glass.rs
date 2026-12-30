//! `effects`: blurs that grow from one side of a box to the other, and glass.
use crate::blur::{shown, text};
use crate::support::{both, cpu, node, Pixels, PARITY};
use serde_json::{json, Value};

const SIZE: (u16, u16) = (300, 200);

fn root(fill: Value) -> Value {
    let bounds = [0.0, 0.0, SIZE.0.into(), SIZE.1.into()];
    node(
        "frame",
        None,
        "frame",
        bounds,
        json!({"fill":"#ffffff","extraFills":[fill],"clip":true}),
    )
}

/// Colors that go into one another, as in a photo out of focus.
fn soft() -> Value {
    json!({"type":"mesh","points":[[0,0,"#0b1d51"],[1,0,"#f97316"],[0.5,0.35,"#ffd9a0"],
        [0,0.7,"#0e7490"],[1,0.8,"#7c2d12"],[0.5,1,"#14532d"]]})
}

/// `soft` with lines of text and shapes on it.
fn busy() -> Vec<Value> {
    let mut nodes = vec![root(soft())];
    for i in 0..10 {
        let at = [6.0, 2.0 + 20.0 * f64::from(i)];
        let line = "The lanes open at noon today, bring a towel";
        nodes.push(text(&format!("line{i}"), "frame", at, line, 13.0));
        let at = f64::from(i);
        let color = ["#fff7ed", "#1e3a8a", "#facc15"][i as usize % 3];
        nodes.push(node(
            &format!("dot{i}"),
            Some("frame"),
            "rectangle",
            [at * 71.0 % 280.0, at * 57.0 % 180.0, 24.0, 24.0],
            json!({"fill":color,"radius":12}),
        ));
    }
    nodes
}

fn pane(bounds: [f64; 4], radius: f64, effect: Value) -> Value {
    let look = json!({"radius":radius,"effects":[effect]});
    node("pane", Some("frame"), "frame", bounds, look)
}

fn glass(more: Value) -> Value {
    let mut effect = json!({"type":"glass"});
    let own = effect.as_object_mut().unwrap();
    own.extend(more.as_object().unwrap().clone());
    effect
}

/// Nothing but what `more` says.
fn only(more: Value) -> Value {
    let mut effect = json!({"radius":0,"refraction":0,"dispersion":0,"splay":0,"lightIntensity":0});
    let own = effect.as_object_mut().unwrap();
    own.extend(more.as_object().unwrap().clone());
    glass(effect)
}

fn draw(nodes: Vec<Value>, zoom: f64) -> Pixels {
    let side = |side: u16| (f64::from(side) * zoom) as u16;
    cpu(&shown(nodes, zoom), (side(SIZE.0), side(SIZE.1)))
}

fn with(mut nodes: Vec<Value>, more: Value) -> Vec<Value> {
    nodes.push(more);
    nodes
}

/// The color at `(x, y)` of a Gaussian with a deviation of `sigma` pixels, by definition; beyond the edges
/// it goes on mirrored, or there is nothing.
fn blurred(pixels: &Pixels, (x, y): (i64, i64), sigma: f64, mirrored: bool) -> [f64; 4] {
    let reach = (3.5 * sigma).ceil() as i64;
    let weight = |d: i64| match sigma > 0.0 {
        true => (-(d as f64).powi(2) / (2.0 * sigma * sigma)).exp(),
        false => 1.0,
    };
    let inside = |at: i64, side: u32| {
        let side = i64::from(side);
        let turn = at.rem_euclid(2 * side);
        let back = turn.min(2 * side - 1 - turn);
        ((0..side).contains(&at) || mirrored).then_some(back as u32)
    };
    let (mut sum, mut all) = ([0.0; 4], 0.0);
    for (dy, dx) in (-reach..=reach).flat_map(|dy| (-reach..=reach).map(move |dx| (dy, dx))) {
        let weight = weight(dx) * weight(dy);
        all += weight;
        let place = inside(x + dx, pixels.width).zip(inside(y + dy, pixels.height));
        if let Some((x, y)) = place {
            let color = pixels.at(x, y);
            sum = std::array::from_fn(|k| sum[k] + weight * f64::from(color[k]));
        }
    }
    sum.map(|v| v / all)
}

/// How far `shown` is from a blur of `sharp` by definition that has the deviation `sigma` (px) at each place of
/// `part`, at every `step`th pixel both ways, of 255: where that is less than a pixel at 100 %, and
/// elsewhere.
fn off(
    (shown, sharp): (&Pixels, &Pixels),
    part: [f64; 4],
    zoom: f64,
    step: usize,
    mirrored: bool,
    sigma: impl Fn(f64, f64) -> f64,
) -> [f64; 2] {
    let [x, y, w, h] = part.map(|v| (v * zoom).round() as i64);
    let mut most = [0.0_f64; 2];
    for y in (y..y + h).step_by(step) {
        for x in (x..x + w).step_by(step) {
            let px = |v: i64| (v as f64 + 0.5) / zoom;
            let sigma = sigma(px(x), px(y));
            let expected = blurred(sharp, (x, y), sigma * zoom, mirrored);
            let found = shown.at(x as u32, y as u32);
            let most = &mut most[usize::from(sigma >= 1.0)];
            for (found, expected) in found.iter().zip(expected) {
                *most = most.max((f64::from(*found) - expected).abs());
            }
        }
    }
    most
}

/// How far `(x, y)` is along the line of an angle across a box.
fn along(angle: i32, [left, top, width, height]: [f64; 4], x: f64, y: f64) -> f64 {
    let (x, y) = (x - left, y - top);
    match angle {
        180 => y / height,
        90 => x / width,
        135 => (x + y) / (width + height),
        _ => unreachable!(),
    }
}

#[test]
fn a_backdrop_that_grows_is_a_gaussian_of_changing_width() {
    let middle = [90.0, 60.0, 120.0, 80.0];
    for (ground, most) in [(vec![root(soft())], [2.5; 2]), (busy(), [25.0, 11.0])] {
        for (place, angle, ends, zoom) in [
            (middle, 180, [0.0, 12.0], 1.0),
            (middle, 90, [9.0, 1.0], 2.0),
            (middle, 135, [3.0, 10.0], 1.0),
            (middle, 180, [6.0, 0.0], 2.0),
            // Beyond the edges of the frame it goes on mirrored.
            ([180.0, 140.0, 120.0, 60.0], 180, [0.0, 16.0], 1.0),
        ] {
            let effect = json!({"type":"backdrop-blur","radius":ends,"angle":angle});
            let sharp = draw(ground.clone(), zoom);
            let soft = draw(with(ground.clone(), pane(place, 0.0, effect)), zoom);
            let sigma = |x: f64, y: f64| {
                let [start, end] = ends;
                start + (end - start) * along(angle, place, x, y)
            };
            let far = off((&soft, &sharp), place, zoom, 3, true, sigma);
            println!("{angle}°, {ends:?} at {zoom}: {far:?}");
            assert!(
                far[0] <= most[0] && far[1] <= most[1],
                "{angle}°, {ends:?} at {zoom}: {far:?}"
            );
            // Beside it nothing changed.
            assert_eq!(soft.at(20, 20), sharp.at(20, 20));
        }
    }
}

/// From one line of pixels to the next, a wide blur changes as evenly as the one by definition.
#[test]
fn a_blur_that_grows_has_no_bands() {
    let ground = vec![root(soft())];
    let place = [40.0, 20.0, 200.0, 160.0];
    let effect = json!({"type":"backdrop-blur","radius":[0, 24]});
    let sharp = draw(ground.clone(), 1.0);
    let soft = both(
        "growing-smooth",
        &shown(with(ground, pane(place, 0.0, effect)), 1.0),
        SIZE,
        PARITY,
    );
    let mut most = 0.0_f64;
    for x in (45..235).step_by(19) {
        let column = (20..180).map(|y| {
            let sigma = 24.0 * (f64::from(y) + 0.5 - 20.0) / 160.0;
            let by_definition = blurred(&sharp, (x, y.into()), sigma, true);
            let found = soft.at(x as u32, y as u32).map(f64::from);
            std::array::from_fn::<f64, 4, _>(|k| found[k] - by_definition[k])
        });
        let column: Vec<[f64; 4]> = column.collect();
        for pair in column.windows(2) {
            let step = (0..4).map(|k| (pair[1][k] - pair[0][k]).abs());
            most = step.fold(most, f64::max);
        }
    }
    println!("steps {most}");
    assert!(most <= 2.0, "{most}");
}

#[test]
fn a_layer_grows_with_what_is_around_it() {
    let place = [90.0, 60.0, 120.0, 80.0];
    let bounds = [0.0, 0.0, SIZE.0.into(), SIZE.1.into()];
    let nodes = |effects: Value| {
        let gray = "#13182a";
        let look = json!({"fill":"#ff2d55","radius":20,"effects":effects,
            "stroke":{"color":[gray, gray, gray, gray],"width":[6, 6, 6, 6],"align":"outside"}});
        vec![
            node("frame", None, "frame", bounds, json!({})),
            node("card", Some("frame"), "frame", place, look),
            text("title", "card", [104.0, 80.0], "Swim lane 4", 16.0),
        ]
    };
    for (angle, ends) in [(180, [0.0, 10.0]), (90, [8.0, 2.0])] {
        let growing = json!([{"type":"blur","radius":ends,"angle":angle}]);
        // As fine as the picture: at 100 % the edges of shapes differ, blurred or not.
        let sharp = draw(nodes(json!([])), 2.0);
        let name = format!("growing-layer-{angle}");
        let soft = both(&name, &shown(nodes(growing), 2.0), (600, 400), PARITY);
        let sigma = |x: f64, y: f64| {
            let [start, end] = ends;
            start + (end - start) * along(angle, place, x, y).clamp(0.0, 1.0)
        };
        let far = off((&soft, &sharp), bounds, 2.0, 9, false, sigma);
        println!("{angle}°: {far:?}");
        assert!(far[0] <= 25.0 && far[1] <= 11.0, "{angle}°: {far:?}");
    }
}

#[test]
fn as_much_at_both_ends_is_an_even_blur() {
    let place = [90.0, 60.0, 120.0, 80.0];
    for kind in ["blur", "backdrop-blur"] {
        let drawn = |radius: Value| {
            let effect = json!({"type":kind,"radius":radius});
            let mut pane = pane(place, 12.0, effect);
            pane["fill"] = json!("#ffffff40");
            draw(with(busy(), pane), 2.0)
        };
        assert_eq!(drawn(json!([7, 7])).apart(&drawn(json!(7))).most, 0);
        // And nearly as much is nearly that.
        let near = drawn(json!([7, 7.01])).apart(&drawn(json!(7)));
        assert!(near.most <= 3, "{near:?}");
    }
}

#[test]
fn flat_glass_is_what_is_behind_it() {
    let place = [90.0, 60.0, 120.0, 80.0];
    for zoom in [1.0, 2.0, 3.0] {
        let bare = draw(busy(), zoom);
        let flat = draw(with(busy(), pane(place, 20.0, only(json!({})))), zoom);
        assert_eq!(flat.apart(&bare).most, 0, "{zoom}");
        // The middle of one without frost is as sharp as the ground.
        let clear = pane(place, 20.0, glass(json!({"radius":0,"depth":15})));
        let clear = draw(with(busy(), clear), zoom);
        let px = |v: f64| (v * zoom) as u32;
        for (x, y) in
            (px(80.0)..px(120.0)).flat_map(|y| (px(110.0)..px(190.0)).map(move |x| (x, y)))
        {
            assert_eq!(clear.at(x, y), bare.at(x, y), "{x}, {y}");
        }
        assert!(clear.apart(&bare).beyond > 100);
    }
    // With frost alone it is a blur.
    let frost = pane(place, 20.0, only(json!({"radius":6})));
    let blur = pane(place, 20.0, json!({"type":"backdrop-blur","radius":6}));
    let far = draw(with(busy(), frost), 2.0).apart(&draw(with(busy(), blur), 2.0));
    assert!(far.most <= 3, "{far:?}");
}

/// Black at the left edge of the frame to white at the right one: a color says where it is from.
fn ramp() -> Vec<Value> {
    vec![root(
        json!({"type":"linear","angle":90,"stops":[[0,"#000"],[1,"#fff"]]}),
    )]
}

#[test]
fn the_edge_shows_what_is_further_inside() {
    let place = [50.0, 40.0, 200.0, 120.0];
    // Where the color at `x` in the middle row is from, in each channel.
    let from = |effect: Value, x: u32| {
        let pixel = draw(with(ramp(), pane(place, 10.0, effect)), 1.0).at(x, 100);
        [0, 1, 2].map(|k| f64::from(pixel[k]) / 255.0 * 300.0 - 0.5)
    };
    let bends = |radius: f64, dispersion: f64| {
        only(json!({"radius":radius,"refraction":0.8,"depth":40,"dispersion":dispersion}))
    };
    for radius in [0.0, 3.0] {
        for x in [51, 55, 62, 70, 80, 95] {
            let inner = (f64::from(x) + 0.5 - 50.0) / 40.0;
            let by = 0.8 * 40.0 * (1.0 - inner).max(0.0).powi(3);
            for found in from(bends(radius, 0.0), x) {
                let expected = f64::from(x) + by;
                assert!(
                    (found - expected).abs() < 1.5,
                    "{radius}, {x}: {found}, {expected}"
                );
            }
            // On the other side as well, the other way round.
            let [found, ..] = from(bends(radius, 0.0), 299 - x);
            assert!(
                (found - (299.0 - f64::from(x) - by)).abs() < 1.5,
                "{x}: {found}"
            );
        }
        let [red, green, blue] = from(bends(radius, 1.0), 52);
        assert!(
            red < green - 2.0 && green < blue - 2.0,
            "{red} {green} {blue}"
        );
    }
    // A box that has no room for the edge is bent up to its middle.
    let thin = pane([50.0, 90.0, 200.0, 20.0], 10.0, bends(0.0, 0.0));
    let thin = draw(with(ramp(), thin), 1.0);
    let bare = draw(ramp(), 1.0);
    assert!(thin.at(51, 100)[0] >= bare.at(51, 100)[0] + 3);
    assert_eq!(thin.at(150, 100), bare.at(150, 100));
}

#[test]
fn light_falls_on_the_edge_that_faces_it() {
    let place = [50.0, 40.0, 200.0, 120.0];
    let gray = || vec![root(json!({"type":"solid","color":"#808080"}))];
    let lit = |more: Value| draw(with(gray(), pane(place, 40.0, only(more))), 2.0);
    // In the middle of each side, clockwise from the top.
    let sides = |pixels: &Pixels| {
        [(300, 80), (499, 200), (300, 319), (100, 200)].map(|(x, y)| pixels.at(x, y)[0])
    };
    for (i, angle) in [0, 90, 180, -90].into_iter().enumerate() {
        let lit = lit(json!({"lightIntensity":1,"lightAngle":angle}));
        let found = sides(&lit);
        let [front, right, back, left] = [0, 1, 2, 3].map(|k| found[(i + k) % 4]);
        assert!(
            front > 240 && back > 180 && back < front,
            "{angle}: {found:?}"
        );
        assert!(left < 128 && right < 128, "{angle}: {found:?}");
        assert_eq!(lit.at(300, 200)[0], 128, "{angle}: the middle");
    }
    // Splayed it is seen all around, and further in.
    let wide = lit(json!({"lightIntensity":1,"lightAngle":0,"splay":1,"depth":30}));
    assert!(sides(&wide).iter().all(|v| *v > 180), "{:?}", sides(&wide));
    assert!(wide.at(300, 90)[0] > 140);
    // It follows the corners, round or smoothed: just inside there is light, further in none.
    for smoothing in [0.0, 1.0] {
        let mut pane = pane(
            place,
            40.0,
            only(json!({"lightIntensity":1,"splay":1,"depth":0})),
        );
        pane["cornerSmoothing"] = json!(smoothing);
        let lit = draw(with(gray(), pane), 2.0);
        // On the way in from the top left corner, 22 % of the way to the middle.
        let on_diagonal = |by: u32| lit.at(100 + by, 80 + by)[0];
        let first = (0..60).find(|by| on_diagonal(*by) > 150);
        let line = (0..60).filter(|by| on_diagonal(*by) > 150).count();
        assert!(
            (22..=24).contains(&first.unwrap()),
            "{smoothing}: {first:?}"
        );
        assert!((2..=3).contains(&line), "{smoothing}: {line}");
    }
}

/// At the edges of the frame, behind a translucent fill, in a group and over another one.
#[test]
fn glass_is_a_backdrop_like_a_blur() {
    let bar = |id: &str, parent: &str, bounds: [f64; 4], look: Value| {
        let mut own = json!({"effects":[glass(json!({}))],"radius":16});
        own.as_object_mut()
            .unwrap()
            .extend(look.as_object().unwrap().clone());
        node(id, Some(parent), "frame", bounds, own)
    };
    let mut nodes = busy();
    let growing =
        json!({"effects":[{"type":"backdrop-blur","radius":[0, 12],"angle":0}],"radius":0});
    nodes.extend([
        bar(
            "bottom",
            "frame",
            [0.0, 150.0, 300.0, 50.0],
            json!({"fill":"#ffffff33"}),
        ),
        bar("over", "frame", [20.0, 130.0, 80.0, 40.0], json!({})),
        node(
            "group",
            Some("frame"),
            "group",
            [150.0, 10.0, 140.0, 100.0],
            json!({"opacity":0.7}),
        ),
        node(
            "in",
            Some("group"),
            "rectangle",
            [160.0, 20.0, 60.0, 60.0],
            json!({"fill":"#be123c"}),
        ),
        bar("alone", "group", [150.0, 30.0, 140.0, 60.0], json!({})),
        bar("top", "frame", [-20.0, 0.0, 120.0, 40.0], growing),
    ]);
    let drawn = both(
        "glass-places",
        &shown(nodes.clone(), 2.0),
        (600, 400),
        PARITY,
    );
    let bare: Vec<Value> = busy();
    let bare = draw(bare, 2.0);
    // Opaque up to the edges of the frame.
    assert!((0..600).all(|x| drawn.at(x, 399)[3] == 255 && drawn.at(x, 0)[3] == 255));
    // In the group there is nothing of what is behind that but what shines through.
    let ground = bare.at(560, 120);
    let glass = drawn.at(560, 120);
    assert!(
        ground.iter().zip(glass).all(|(a, b)| a.abs_diff(b) <= 2),
        "{ground:?} {glass:?}"
    );
    // Beyond the limit there is none.
    let place = |i: usize| [2.0 + 8.0 * i as f64, 60.0, 7.0, 60.0];
    let mut many = busy();
    many.extend((0..33).map(|i| bar(&format!("b{i}"), "frame", place(i), json!({"radius":0}))));
    let many = draw(many, 2.0);
    let differs = |i: usize| {
        let x = place(i)[0] as u32 * 2 + 1;
        (120..240).any(|y| many.at(x, y) != bare.at(x, y))
    };
    assert!(differs(31) && !differs(32));
}

/// Three grounds side by side, each 300 px wide: a picture, black text on white and white text on black.
fn grounds(height: f64) -> Vec<Value> {
    let bounds = [0.0, 0.0, 900.0, height];
    let look = json!({"fill":"#ffffff","clip":true});
    let ground = |id: &str, x: f64, look: Value| {
        let bounds = [x, 0.0, 300.0, height];
        node(id, Some("frame"), "rectangle", bounds, look)
    };
    let mut nodes = vec![
        node("frame", None, "frame", bounds, look),
        ground("photo", 0.0, json!({"extraFills":[soft()]})),
        ground("dark", 600.0, json!({"fill":"#0f1115"})),
    ];
    for i in 0..40 {
        let place = |by: u32, of: u32| f64::from(i * by % of);
        let side = 8.0 + place(13, 40);
        let color = ["#fff7ed", "#1e3a8a", "#facc15", "#be123c"][i as usize % 4];
        let look = json!({"fill":color,
            "radius":side / 2.0,"opacity":0.8});
        let bounds = [place(71, 260), place(37, 100) / 100.0 * height, side, side];
        nodes.push(node(
            &format!("spot{i}"),
            Some("frame"),
            "rectangle",
            bounds,
            look,
        ));
    }
    for (k, x, color) in [(0, 310.0, "#111318"), (1, 610.0, "#f4f4f5")] {
        for i in 0..(height / 20.0) as usize {
            let at = [x, 4.0 + 20.0 * i as f64];
            let line = "The lanes open at noon today, bring a towel";
            let mut line = text(&format!("line{k}-{i}"), "frame", at, line, 13.0);
            line["fill"] = json!(color);
            nodes.push(line);
        }
        let look = json!({"fill":"#2563eb","radius":10});
        let bounds = [x + 180.0, 70.0, 80.0, 60.0];
        nodes.push(node(
            &format!("chip{k}"),
            Some("frame"),
            "rectangle",
            bounds,
            look,
        ));
    }
    nodes
}

/// Everything to look at, as both backends draw it.
#[test]
fn a_sheet_of_glass_and_growing_blurs() {
    let growing = |kind: &str, radius: [u32; 2], angle: u32| json!([{"type":kind,"radius":radius,"angle":angle}]);
    let looks = [
        (60.0, 30, json!({"effects":[glass(json!({}))]})),
        (
            60.0,
            30,
            json!({"effects":[glass(json!({}))],"fill":"#ffffff33"}),
        ),
        (60.0, 30, json!({"effects":[glass(json!({"radius":0}))]})),
        (
            100.0,
            28,
            json!({"cornerSmoothing":0.6,
            "effects":[glass(json!({"depth":40,"refraction":1,"dispersion":1,"splay":1}))]}),
        ),
        (
            80.0,
            24,
            json!({"fill":"#ffffff1a","effects":[glass(json!({"radius":12,"depth":10}))]}),
        ),
        (
            70.0,
            0,
            json!({"effects":[glass(json!({"radius":0,"dispersion":1}))]}),
        ),
        (
            100.0,
            0,
            json!({"effects":growing("backdrop-blur", [20, 0], 180)}),
        ),
        (
            80.0,
            28,
            json!({"effects":growing("backdrop-blur", [0, 8], 90)}),
        ),
        (
            80.0,
            28,
            json!({"fill":"#be123c","effects":growing("blur", [0, 12], 90)}),
        ),
    ];
    let mut nodes = grounds(960.0);
    let mut y = 20.0;
    for (i, (height, radius, look)) in looks.into_iter().enumerate() {
        for k in 0..3 {
            let mut own = json!({"radius":radius});
            own.as_object_mut()
                .unwrap()
                .extend(look.as_object().unwrap().clone());
            let bounds = [20.0 + 300.0 * f64::from(k), y, 260.0, height];
            nodes.push(node(
                &format!("pane{i}-{k}"),
                Some("frame"),
                "frame",
                bounds,
                own,
            ));
        }
        y += height + 24.0;
    }
    both("glass", &shown(nodes, 2.0), (1800, 1920), PARITY);
}
