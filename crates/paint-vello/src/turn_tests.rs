//! Turned, mirrored and repeated nodes (Task 65, P8) in random designs, against the same designs under a turned
//! camera, and what stands for them at a distance. How each looks is in `tests/backends/turns.rs`.
use crate::direct_random_tests as designs;
use crate::lod_tests::Rng;
use crate::tests::{node, scene};
use crate::{encode_prepared, CpuShelf, EncodeOptions, EncodeStats, Prepared, Resources};
use fagent_layout::turned;
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Point, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const SIZE: (u16, u16) = (260, 200);

type Pixels = Vec<[u8; 4]>;

fn draw(
    nodes: &[Value],
    camera: Affine,
    options: EncodeOptions,
    resources: &mut Resources,
) -> (Pixels, EncodeStats) {
    let scene = scene(nodes.to_vec(), 400.0, 300.0);
    let prepared = Prepared::new(&scene);
    let all = &mut || true;
    prepared.make(&scene.nodes, resources, &mut CpuShelf, None, all);
    let mut context = RenderContext::new(SIZE.0, SIZE.1);
    let stats = encode_prepared(&mut context, &scene, &prepared, resources, camera, options);
    context.flush();
    let mut pixmap = Pixmap::new(SIZE.0, SIZE.1);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    let rgba = pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied);
    (rgba.as_chunks::<4>().0.to_vec(), stats)
}

fn view() -> Option<Rect> {
    Some(Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into()))
}

/// The largest difference of two pictures, and how many pixels are more than 8 apart.
fn apart(a: &Pixels, b: &Pixels) -> (u8, usize) {
    let of = |(a, b): (&[u8; 4], &[u8; 4])| (0..4).map(|k| a[k].abs_diff(b[k])).max().unwrap();
    let all = a.iter().zip(b).map(of);
    all.fold((0, 0), |(most, far), d| {
        (most.max(d), far + usize::from(d > 8))
    })
}

fn seeds(count: u64) -> std::ops::Range<u64> {
    let Ok(range) = std::env::var("SEEDS") else {
        return 0..count;
    };
    let (from, to) = range.split_once("..").expect("SEEDS=from..to");
    from.parse().unwrap()..to.parse().unwrap()
}

/// A frame far larger than the view, with `more` in it.
fn ground(more: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let place = [-9000.0, -9000.0, 19000.0, 19000.0];
    let root = node("ground", None, "frame", place, json!({"fill": "#b8c4d0"}));
    std::iter::once(root).chain(more).collect()
}

/// A design with every look there is, some of it turned, and its scale.
fn dressed(seed: u64) -> (Vec<Value>, f64) {
    let mut rng = Rng::new(60_000 + seed);
    let scale = rng.range(0.4, 2.0);
    let icons = crate::vector::tests::icons();
    let mut nodes = designs::design(&mut rng, scale, false, false, icons);
    designs::soften(&mut rng, &mut nodes, scale);
    designs::dress(&mut nodes, seed);
    if seed.is_multiple_of(2) {
        designs::line(&mut nodes, seed);
        designs::roughen(&mut nodes, seed);
    }
    if seed.is_multiple_of(3) {
        designs::mask_some(&mut nodes, seed);
    }
    if seed.is_multiple_of(5) {
        designs::mix(&mut nodes, seed);
    }
    if seed % 4 < 2 {
        designs::turn_some(&mut nodes, seed);
    }
    (nodes, scale)
}

/// Whatever is in a turned node looks as the same does in an upright one under a camera that is turned: its
/// texts, shadows, clips and pictures, and what is behind its boxes.
#[test]
fn a_turned_design_is_that_design_under_a_turned_camera() {
    let mut resources = designs::resources();
    let (mut worst, mut far, mut all, mut moved) = (0, 0, 0, 0);
    for seed in seeds(150) {
        let (mut nodes, scale) = dressed(seed);
        let place = [10.0, 20.0, 240.0, 160.0];
        let mut holder = node("holder", Some("ground"), "group", place, json!({}));
        // What blends in a turned node ends there.
        if seed.is_multiple_of(5) {
            holder["opacity"] = json!(0.9);
        }
        nodes[0]["parentId"] = json!("holder");
        let mut rng = Rng::new(seed);
        let angle = [90.0, 180.0, 45.0, rng.range(-180.0, 180.0)][seed as usize % 4];
        let [x, y] = [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]][seed as usize / 4 % 4];
        let flip = ["none", "x", "y", "xy"][seed as usize / 4 % 4];
        let camera = Affine::translate((4.0, 6.0)) * Affine::scale(scale);
        let options = EncodeOptions {
            viewport: view(),
            ..EncodeOptions::default()
        };
        let upright = ground(std::iter::once(holder.clone()).chain(nodes.clone()));
        holder["rotate"] = json!(angle as f32);
        holder["flip"] = json!(flip);
        let turned_design = ground(std::iter::once(holder).chain(nodes));
        let middle = Point::new(130.0, 100.0).to_vec2();
        let turn = Affine::translate(middle)
            * turned((angle as f32).into())
            * Affine::scale_non_uniform(x, y)
            * Affine::translate(-middle);
        let (expected, _) = draw(&upright, camera * turn, options, &mut resources);
        let (drawn, _) = draw(&turned_design, camera, options, &mut resources);
        let (as_it_was, _) = draw(&upright, camera, options, &mut resources);
        moved += apart(&drawn, &as_it_was).1;
        let (most, off) = apart(&drawn, &expected);
        if off > 0 && std::env::var_os("SHOW").is_some() {
            println!("seed {seed}, {angle:.1}° {flip}: {most} of 255, {off} pixels");
        }
        worst = worst.max(most);
        far += off;
        all += drawn.len();
    }
    println!("{worst} of 255 at most, {far} of {all} pixels over 8; {moved} are others");
    assert!(5 * moved > all, "{moved} of {all}");
    assert!(
        worst <= 8 || far * 20_000 <= all,
        "{worst} of 255, {far} pixels"
    );
}

/// Nothing is left out that would be seen.
#[test]
fn what_is_drawn_is_what_is_drawn_without_culling() {
    let mut resources = designs::resources();
    let (mut culled, mut turned) = (0, 0);
    for seed in seeds(200) {
        let (mut nodes, scale) = dressed(seed);
        designs::turn_some(&mut nodes, seed);
        nodes[0]["parentId"] = json!("ground");
        turned += nodes.iter().filter(|n| !n["rotate"].is_null()).count();
        let mut rng = Rng::new(seed);
        let at = (rng.range(-300.0, 100.0), rng.range(-200.0, 60.0));
        let camera = Affine::translate(at) * Affine::scale(scale);
        let all = EncodeOptions::default();
        let some = EncodeOptions {
            viewport: view(),
            ..all
        };
        let nodes = ground(nodes);
        let (whole, _) = draw(&nodes, camera, all, &mut resources);
        let (seen, stats) = draw(&nodes, camera, some, &mut resources);
        culled += stats.culled;
        let (most, _) = apart(&whole, &seen);
        // A filter works on a grid of its own, which begins with the layer.
        assert!(most <= 3, "seed {seed}: {most} of 255");
    }
    assert!(culled > 250 && turned > 400, "{culled} {turned}");
}

/// A bar turned over what is behind it shows the same as an upright one over that turned the other way.
#[test]
fn what_is_behind_a_turned_bar_is_behind_it() {
    let mut resources = designs::resources();
    let (mut worst, mut bars) = (0, 0);
    for seed in seeds(60) {
        let mut rng = Rng::new(80_000 + seed);
        let (mut nodes, scale) = dressed(2 * seed + 1);
        for n in nodes.iter_mut() {
            // Those in what is behind the bar are the other tests'.
            n["effects"] = json!([]);
        }
        nodes[0]["parentId"] = json!("holder");
        let angle = [90.0, -30.0, 45.0, rng.range(-180.0, 180.0)][seed as usize % 4] as f32;
        let place = [40.0, 60.0, 150.0, 50.0];
        // Centered on the bar.
        let around = [15.0, 25.0, 200.0, 120.0];
        let radius = rng.range(2.0, 16.0) / scale.min(1.0);
        let look = json!({"fill": "#ffffff30", "radius": 12,
            "effects": [{"type": "backdrop-blur", "radius": radius}]});
        let mut bar = node("bar", Some("ground"), "rectangle", place, look);
        // Turned or not, what blends in it ends there.
        let look = json!({"opacity": 0.95});
        let mut holder = node("holder", Some("ground"), "group", around, look);
        let camera = Affine::translate((4.0, 6.0)) * Affine::scale(scale);
        let options = EncodeOptions {
            viewport: view(),
            ..EncodeOptions::default()
        };
        let mut picture = |holder: &Value, bar: &Value, camera| {
            let nodes = [holder].into_iter().chain(&nodes).chain([bar]).cloned();
            draw(&ground(nodes), camera, options, &mut resources).0
        };
        holder["rotate"] = json!(-angle);
        let middle = Point::new(115.0, 85.0).to_vec2();
        let turn = Affine::translate(middle) * turned(angle.into()) * Affine::translate(-middle);
        let expected = picture(&holder, &bar, camera * turn);
        holder["rotate"] = json!(0);
        bar["rotate"] = json!(angle);
        let drawn = picture(&holder, &bar, camera);
        // The bar shows something.
        bar["fill"] = json!("#ffffff00");
        bar["effects"] = json!([]);
        let without = picture(&holder, &bar, camera);
        bars += usize::from(apart(&without, &drawn).1 > 500);
        let (most, _) = apart(&drawn, &expected);
        if std::env::var_os("SHOW").is_some() {
            println!("seed {seed}, {angle}°, radius {radius:.1} at {scale:.2}: {most} of 255");
        }
        worst = worst.max(most);
    }
    println!("{worst} of 255 at most");
    assert!(bars > 40, "{bars}");
    assert!(worst <= 8, "{worst}");
}

/// Every pixel of a text that is turned by a quarter, or mirrored, is one of the upright text.
#[test]
fn a_quarter_turn_and_a_flip_keep_every_pixel() {
    let mut resources = designs::resources();
    let side = 200;
    let text = json!({"fill": "#101418", "fontId": "noto", "fontSize": 13, "lineHeight": 20, "lines": [
        {"text": "Sharp at every quarter,", "x": 0, "y": 15.0, "width": 150},
        {"text": "0123456789 ẪỖ fjgy", "x": 0, "y": 35.0, "width": 150}]});
    let mut card = |look: Value| {
        let mut all = json!({"fill": "#ffffff"});
        let look = look.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(look);
        let all = node("card", Some("f"), "frame", [0.0, 0.0, 200.0, 200.0], all);
        let ground = json!({"fill": "#e8a15e", "clip": true});
        let frame = node("f", None, "frame", [0.0, 0.0, 200.0, 200.0], ground);
        let text = node(
            "t",
            Some("card"),
            "text",
            [20.0, 30.0, 150.0, 40.0],
            text.clone(),
        );
        let line = json!({"fill": "#d62456"});
        let line = node(
            "l",
            Some("card"),
            "rectangle",
            [20.0, 80.0, 120.0, 1.0],
            line,
        );
        let camera = Affine::IDENTITY;
        let nodes = [frame, all, text, line];
        draw(&nodes, camera, EncodeOptions::default(), &mut resources).0
    };
    let upright = card(json!({}));
    let at = |pixels: &Pixels, x: usize, y: usize| pixels[y * usize::from(SIZE.0) + x];
    let last = side - 1;
    type From = fn(usize, usize, usize) -> (usize, usize);
    let ways: [(Value, From); 7] = [
        (json!({"rotate": 90}), |x, y, last| (y, last - x)),
        (json!({"rotate": 180}), |x, y, last| (last - x, last - y)),
        (json!({"rotate": -90}), |x, y, last| (last - y, x)),
        (json!({"flip": "x"}), |x, y, last| (last - x, y)),
        (json!({"flip": "y"}), |x, y, last| (x, last - y)),
        (json!({"flip": "xy"}), |x, y, last| (last - x, last - y)),
        // First it is mirrored.
        (json!({"rotate": 90, "flip": "x"}), |x, y, last| {
            (last - y, last - x)
        }),
    ];
    for (look, from) in ways {
        let seen = card(look.clone());
        let mut most = 0;
        for y in 0..side {
            for x in 0..side {
                let (from, to) = (from(x, y, last), at(&seen, x, y));
                let from = at(&upright, from.0, from.1);
                most = (0..4).fold(most, |most, k| from[k].abs_diff(to[k]).max(most));
            }
        }
        assert!(most <= 2, "{look}: {most} of 255");
        assert_ne!(seen, upright, "{look}");
    }
}

/// More children than are walked one by one, in turned parents and turned themselves.
#[test]
fn turned_members_of_child_groups_are_found() {
    let mut resources = designs::resources();
    let mut nodes = Vec::new();
    for i in 0..300 {
        let place = [9.0 * (i % 30) as f32, 18.0 * (i / 30) as f32, 40.0, 2.0];
        let look = json!({"fill": "#2456d6", "rotate": 11 * i});
        let own = node(&format!("n{i}"), Some("list"), "rectangle", place, look);
        nodes.push(own);
    }
    let list = |look: Value| {
        node(
            "list",
            Some("ground"),
            "group",
            [0.0, 0.0, 300.0, 180.0],
            look,
        )
    };
    for look in [json!({}), json!({"rotate": 77, "flip": "y"})] {
        let nodes = ground(std::iter::once(list(look)).chain(nodes.clone()));
        let (whole, _) = draw(
            &nodes,
            Affine::IDENTITY,
            EncodeOptions::default(),
            &mut resources,
        );
        for x in [0.0, 90.0, 170.0] {
            let camera = Affine::translate((-x, -40.0));
            let some = EncodeOptions {
                viewport: view(),
                ..EncodeOptions::default()
            };
            let (seen, stats) = draw(&nodes, camera, some, &mut resources);
            assert!(stats.groups > 0 && stats.culled > 0, "{stats:?}");
            let (width, left) = (usize::from(SIZE.0), x as usize);
            for y in 0..usize::from(SIZE.1) - 40 {
                let row =
                    |of: &Pixels, y: usize, x: usize| of[y * width + x..][..width - left].to_vec();
                let (most, _) = apart(&row(&seen, y, 0), &row(&whole, y + 40, left));
                assert!(most <= 2, "{x} {y}: {most} of 255");
            }
        }
    }
}

/// From far away it is the box around it, with as much color as it has.
#[test]
fn a_stand_in_is_the_box_around_what_is_turned() {
    let prepared = |nodes: Vec<Value>| Prepared::new(&scene(ground(nodes), 400.0, 300.0));
    let card = |look: Value| {
        let mut own = json!({"fill": "#ff0000"});
        own.as_object_mut()
            .unwrap()
            .extend(look.as_object().unwrap().clone());
        let kind = "frame";
        node(
            "card",
            Some("ground"),
            kind,
            [100.0, 100.0, 80.0, 20.0],
            own,
        )
    };
    let standing = |look: Value| {
        let prepared = prepared(vec![card(look)]);
        let rect = prepared.lod.rect(1).map(|v| (v * 10.0).round() / 10.0);
        let extent = prepared.extents[1];
        let around = [extent.x0, extent.y0, extent.x1, extent.y1];
        let around = around.map(|v| ((v * 10.0).round() / 10.0) as f32);
        assert_eq!(rect, around);
        (rect, (prepared.lod.premul(1)[3] * 100.0).round())
    };
    let upright = [100.0, 100.0, 180.0, 120.0];
    assert_eq!(standing(json!({})), (upright, 100.0));
    assert_eq!(standing(json!({"flip": "x"})), (upright, 100.0));
    assert_eq!(standing(json!({"rotate": 180})), (upright, 100.0));
    let level = [130.0, 70.0, 150.0, 150.0];
    assert_eq!(standing(json!({"rotate": -270})), (level, 100.0));
    // 100 / √2 on each side, of which it covers 1600 / 5000.
    let askew = [104.6, 74.6, 175.4, 145.4];
    assert_eq!(standing(json!({"rotate": 45})), (askew, 32.0));
    // Three of 80 × 20 px, 30 px apart.
    let three = json!({"repeat": {"type": "linear", "count": 3, "offset": [0, 30]}});
    let (rect, share) = standing(three);
    assert_eq!((rect, share), ([100.0, 100.0, 180.0, 180.0], 75.0));
    // Turned about its middle all together.
    let both = json!({"rotate": 90, "repeat": {"type": "linear", "count": 3, "offset": [0, 30]}});
    assert_eq!(standing(both).0, [70.0, 70.0, 150.0, 150.0]);
}

/// What is missing says so in the turned box, also where the label is all of it that is in view.
#[test]
fn the_label_of_a_missing_image_turns_with_it() {
    let mut resources = designs::resources();
    let place = [100.0, 80.0, 20.0, 20.0];
    let photo = json!({"assetId": "missing", "rotate": 90});
    let nodes = ground([node("photo", Some("ground"), "image", place, photo)]);
    // 104 px long, from 4 px inside: upright it reaches x 206, turned y 186.
    for direct in [false, true] {
        let options = EncodeOptions {
            viewport: view(),
            whole_labels: true,
            direct,
            ..EncodeOptions::default()
        };
        let camera = Affine::translate((0.0, -110.0));
        let (drawn, stats) = draw(&nodes, camera, options, &mut resources);
        let ink = |x: usize, y: usize| drawn[y * usize::from(SIZE.0) + x][0] < 0xb0;
        assert_eq!(stats.placeholders, 1);
        assert!((0..70).any(|y| (100..120).any(|x| ink(x, y))));
        assert!(!(0..100).any(|y| (125..250).any(|x| ink(x, y))));
    }
}

/// A turned node keeps its layers, and one that clips cuts it as a whole only where it reaches it.
#[test]
fn a_turned_node_is_one_part_for_a_plan() {
    let mut resources = designs::resources();
    let mut layers = |x: f64, look: Value| {
        let clip = json!({"fill": "#ffffff", "clip": true});
        let frame = node(
            "frame",
            Some("ground"),
            "frame",
            [20.0, 20.0, 200.0, 160.0],
            clip,
        );
        let place = [x as f32, 60.0, 60.0, 40.0];
        let card = node("card", Some("frame"), "frame", place, look);
        let inner = json!({"fill": "#d62456"});
        let place = [x as f32 + 10.0, 70.0, 20.0, 20.0];
        let inner = node("inner", Some("card"), "rectangle", place, inner);
        let options = EncodeOptions {
            viewport: view(),
            direct: true,
            ..EncodeOptions::default()
        };
        let nodes = ground([frame, card, inner]);
        draw(&nodes, Affine::IDENTITY, options, &mut resources)
            .1
            .layers
    };
    let turned = json!({"fill": "#2456d6", "rotate": 30});
    let clipping = json!({"fill": "#2456d6", "rotate": 30, "clip": true, "radius": 8});
    assert_eq!(layers(80.0, turned.clone()), 0);
    assert_eq!(layers(80.0, clipping), 1);
    assert_eq!(layers(180.0, turned), 1);
    // It is within the frame while it is upright.
    let upright = json!({"fill": "#2456d6"});
    assert_eq!(layers(155.0, upright), 0);
    assert_eq!(layers(155.0, json!({"fill": "#2456d6", "rotate": 60})), 0);
    assert_eq!(layers(157.0, json!({"fill": "#2456d6", "rotate": 45})), 1);
}

/// The images whose pixels pictures need are those that show in them, where nodes are seen.
#[test]
fn only_images_that_show_in_a_picture_are_copied() {
    let photo = |id: &str, parent: &str, [x, y]: [f32; 2], look: Value| {
        let mut own = json!({"assetId": id});
        own.as_object_mut()
            .unwrap()
            .extend(look.as_object().unwrap().clone());
        node(id, Some(parent), "image", [x, y, 20.0, 20.0], own)
    };
    let bar = |angle: f64| {
        let effects = json!([{"type": "backdrop-blur", "radius": 2}]);
        let look = json!({"fill": "#ffffff40", "rotate": angle, "effects": effects});
        let place = [0.0, 90.0, 200.0, 20.0];
        node("bar", Some("ground"), "rectangle", place, look)
    };
    let copied = |nodes: Vec<Value>| {
        let scene = scene(ground(nodes), 400.0, 300.0);
        let prepared = Prepared::new(&scene);
        let mut found = prepared.copied_images(&scene.nodes);
        found.sort();
        found.iter().map(|id| id.to_string()).collect::<Vec<_>>()
    };
    let photos = || {
        vec![
            photo("left", "ground", [10.0, 90.0], json!({})),
            photo("above", "ground", [90.0, 10.0], json!({})),
        ]
    };
    let with = |angle| copied(photos().into_iter().chain([bar(angle)]).collect());
    assert_eq!(with(0.0), ["left"]);
    assert_eq!(with(90.0), ["above"]);
    // In a turned group the one that is laid out to the left is seen above.
    let group = |look: Value| {
        let place = [0.0, 0.0, 200.0, 200.0];
        let mut nodes = vec![node("group", Some("ground"), "group", place, look)];
        nodes.extend(photos());
        nodes[1]["parentId"] = json!("group");
        nodes[2]["parentId"] = json!("group");
        nodes.push(bar(0.0));
        copied(nodes)
    };
    assert_eq!(group(json!({})), ["left"]);
    assert_eq!(group(json!({"rotate": 90})), ["above"]);
    assert!(group(json!({"rotate": 45})).is_empty());
    // A copy of it is under the bar.
    let down = json!({"repeat": {"type": "linear", "count": 2, "offset": [0, 80]}});
    assert_eq!(group(down), ["above", "left"]);
}
