//! Masks in random designs against pictures of what is masked and of the mask, how many layers they take,
//! and what stands for them at a distance. How each kind of mask looks is in `tests/backends/masks.rs`.
use crate::direct_random_tests::{design, mask_some, resources};
use crate::lod_tests::Rng;
use crate::tests::{node, scene};
use crate::{encode_prepared, CpuShelf, EncodeOptions, EncodeStats, Prepared, Resources};
use serde_json::{json, Value};
use vello_common::kurbo::Affine;
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const SIZE: (u16, u16) = (200, 160);

fn draw(
    nodes: &[Value],
    scale: f64,
    options: EncodeOptions,
    resources: &mut Resources,
) -> (Vec<[u8; 4]>, EncodeStats) {
    let scene = scene(nodes.to_vec(), 400.0, 300.0);
    let prepared = Prepared::new(&scene);
    let all = &mut || true;
    prepared.make(&scene.nodes, resources, &mut CpuShelf, None, all);
    let mut context = RenderContext::new(SIZE.0, SIZE.1);
    let camera = Affine::scale(scale);
    let stats = encode_prepared(&mut context, &scene, &prepared, resources, camera, options);
    context.flush();
    let mut pixmap = Pixmap::new(SIZE.0, SIZE.1);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    let rgba = pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied);
    (rgba.as_chunks::<4>().0.to_vec(), stats)
}

/// One of the nodes in the root frame masks those after it. The design without them, they alone, and the
/// mask alone say what that has to give, along every edge as well.
#[test]
fn what_is_masked_is_multiplied_by_the_mask() {
    let mut resources = resources();
    let (mut masked, mut all, mut far, mut worst) = (0, 0, 0, 0.0_f64);
    let seeds = match std::env::var("SEEDS") {
        Ok(range) => {
            let (from, to) = range.split_once("..").expect("SEEDS=from..to");
            from.parse().unwrap()..to.parse().unwrap()
        }
        Err(_) => 0..240,
    };
    for seed in seeds {
        let mut rng = Rng::new(40_000 + seed);
        let scale = rng.range(0.4, 2.0);
        let mut nodes = design(&mut rng, scale, false, false, crate::vector::tests::icons());
        // Many of one that is almost nothing: they round, each of them, to something else in a layer.
        nodes.retain(|n| !n["id"].as_str().unwrap().contains('-'));
        if seed % 2 == 0 {
            mask_some(&mut nodes[1..], seed);
        }
        let root = nodes[0].as_object_mut().unwrap();
        root.remove("stroke");
        root.insert("opacity".into(), json!(1));
        let kids: Vec<usize> = (0..nodes.len())
            .filter(|&i| nodes[i]["parentId"] == nodes[0]["id"])
            .collect();
        let Some(&at) = kids.iter().rev().nth(1 + seed as usize % 2) else {
            continue;
        };
        for &k in kids.iter().filter(|&&k| k >= at) {
            nodes[k].as_object_mut().unwrap().remove("isMask");
        }
        // Which of the root's children each node is in.
        let mut of = vec![0; nodes.len()];
        for i in 1..nodes.len() {
            let parent = nodes
                .iter()
                .position(|n| n["id"] == nodes[i]["parentId"])
                .unwrap();
            of[i] = if parent == 0 { i } else { of[parent] };
        }
        let mut empty = nodes[0].clone();
        empty["fill"] = json!("transparent");
        empty.as_object_mut().unwrap().remove("shadow");
        let some = |root: &Value, keep: &dyn Fn(usize) -> bool| -> Vec<Value> {
            let kept = (1..nodes.len()).filter(|&i| keep(of[i]));
            std::iter::once(root.clone())
                .chain(kept.map(|i| nodes[i].clone()))
                .collect()
        };
        let options = EncodeOptions {
            direct: seed % 3 == 0,
            ..EncodeOptions::default()
        };
        let mut picture = |nodes: &[Value]| draw(nodes, scale, options, &mut resources).0;
        let ground = picture(&some(&nodes[0], &|i| i < at));
        let content = picture(&some(&empty, &|i| i > at));
        // The clip of the frame is around all of it, once.
        let mut open = empty.clone();
        open["clip"] = json!(false);
        let mask = picture(&some(&open, &|i| i == at));
        let luminance = seed % 5 < 2;
        let mut whole = nodes.clone();
        whole[at]["isMask"] = json!(if luminance { "luminance" } else { "alpha" });
        let drawn = picture(&whole);
        for (i, drawn) in drawn.iter().enumerate() {
            let [r, g, b, a] = mask[i].map(f64::from);
            let through = match luminance {
                true => (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0,
                false => a / 255.0,
            };
            let over = content[i].map(|v| f64::from(v) * through);
            let off = (0..4).map(|k| {
                let expected = over[k] + f64::from(ground[i][k]) * (1.0 - over[3] / 255.0);
                (f64::from(drawn[k]) - expected).abs()
            });
            let off = off.fold(0.0, f64::max);
            all += 1;
            masked += usize::from(through < 1.0 && content[i][3] > 0);
            // A picture of the luminance is soft along the edges in the mask.
            let most = if luminance { 24.0 } else { 6.0 };
            far += usize::from(off > most);
            worst = worst.max(off);
            if off > most && std::env::var_os("SHOW").is_some() {
                println!(
                    "seed {seed}, {i}: {off:.0}, {drawn:?}; {over:.0?} on {:?}",
                    ground[i]
                );
            }
        }
    }
    println!("{far} of {all} pixels ({masked} masked), {worst:.1} at most");
    assert!(masked > 500_000, "{masked}");
    assert!(
        far * 4000 <= all,
        "{far} of {all} pixels, {worst:.1} at most"
    );
}

fn at(id: &str, parent: Option<&str>, bounds: [f32; 4], look: Value) -> Value {
    node(id, parent, "rectangle", bounds, look)
}

/// A frame of 200 × 160 with `more` in it.
fn framed(more: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let frame = at(
        "f",
        None,
        [0.0, 0.0, 200.0, 160.0],
        json!({"fill":"#ffffff"}),
    );
    std::iter::once(frame).chain(more).collect()
}

/// A mask and red, green and blue bands of 40 px after it.
fn bands(mask: Value) -> Vec<Value> {
    let band = |(i, color): (usize, &str)| {
        let y = 40.0 * i as f32;
        at(
            color,
            Some("f"),
            [0.0, y, 200.0, 40.0],
            json!({"fill":color}),
        )
    };
    let bands = ["#ff0000", "#00ff00", "#0000ff"].into_iter().enumerate();
    framed(std::iter::once(mask).chain(bands.map(band)))
}

#[test]
fn a_mask_takes_one_layer_more_than_its_group_and_an_opaque_box_none() {
    let mut resources = resources();
    let mut layers = |nodes: &[Value], options: EncodeOptions| {
        let (_, stats) = draw(nodes, 1.0, options, &mut resources);
        (stats.layers, stats.nodes)
    };
    let options = EncodeOptions::default();
    let place = [20.0, 20.0, 60.0, 60.0];
    let mask = |look: Value| {
        let mut look = look;
        look["isMask"] = json!("alpha");
        bands(at("m", Some("f"), place, look))
    };
    assert_eq!(
        layers(&mask(json!({"fill":"#123456","radius":30})), options).0,
        1
    );
    assert_eq!(layers(&mask(json!({"fill":"#12345680"})), options).0, 2);
    let fade = json!({"type":"linear","stops":[[0,"#000"],[1,"#0000"]]});
    let mut faded = framed([at(
        "a",
        Some("f"),
        place,
        json!({"fill":"#ff0000","mask":fade}),
    )]);
    assert_eq!(layers(&faded, options).0, 2);
    // With an opacity or a mode it is the same group, and for the mode the frame is another.
    faded[1]["opacity"] = json!(0.5);
    assert_eq!(layers(&faded, options).0, 2);
    faded[1]["blendMode"] = json!("multiply");
    assert_eq!(layers(&faded, options).0, 3);
    // A view beside the mask has nothing of what it masks.
    let view = |x: f64| EncodeOptions {
        viewport: Some(vello_common::kurbo::Rect::new(x, 0.0, x + 60.0, 160.0)),
        ..options
    };
    let all = mask(json!({"fill":"#123456"}));
    assert_eq!(layers(&all, view(100.0)), (0, 1));
    assert_eq!(layers(&all, view(10.0)).0, 1);
}

/// What stands for a masked node or masked siblings far away: as large as the mask leaves them, and as
/// strong as it is on average.
#[test]
fn a_mask_counts_with_its_mean_alpha_from_far_away() {
    let standing = |nodes: Vec<Value>, i: usize| {
        let prepared = Prepared::new(&scene(nodes, 400.0, 300.0));
        let color = prepared.lod.premul(i).map(|v| (v * 100.0).round() as i32);
        (prepared.lod.rect(i), color)
    };
    let fade = json!({"type":"linear","stops":[[0,"#000"],[1,"#0000"]]});
    let place = [20.0, 20.0, 60.0, 60.0];
    let node = |look: Value| {
        framed([
            at("a", Some("f"), place, look),
            at(
                "b",
                Some("a"),
                [40.0, 40.0, 100.0, 100.0],
                json!({"fill":"#ff0000"}),
            ),
        ])
    };
    let (rect, color) = standing(node(json!({"fill":"#ff0000","mask":fade})), 1);
    assert_eq!(rect, [20.0, 20.0, 80.0, 80.0]);
    assert!(
        (45..=50).contains(&color[0]) && color[0] == color[3],
        "{color:?}"
    );

    let mask = |look: Value| bands(at("m", Some("f"), [0.0, 0.0, 100.0, 80.0], look));
    let (rect, color) = standing(mask(json!({"fill":"#00000080","isMask":"alpha"})), 1);
    assert_eq!((rect, color), ([0.0, 0.0, 100.0, 80.0], [25, 25, 0, 50]));
    // Half gray is half as bright as it is opaque.
    let gray = json!({"fill":"#808080","isMask":"luminance"});
    assert_eq!(standing(mask(gray), 1).1, [25, 25, 0, 50]);
    // The frame has them once, over its white.
    let (_, color) = standing(mask(json!({"fill":"#000","isMask":"alpha"})), 0);
    assert_eq!(color, [87, 87, 75, 100]);
    // Nothing to mask, or nothing let through.
    let last = framed([at(
        "m",
        Some("f"),
        place,
        json!({"isMask":"alpha","fill":"#000"}),
    )]);
    assert_eq!(standing(last, 1).0, [0.0; 4]);
    let clear = json!({"isMask":"alpha","fill":"#000","opacity":0});
    assert_eq!(standing(mask(clear), 0).1, [100; 4]);
}

/// More children than are walked one by one: what is masked is in one of the groups, as one of them.
#[test]
fn a_masked_run_is_one_member_of_a_child_group() {
    let mut resources = resources();
    let dots = (0..300).map(|i| {
        let place = [5.0 * (i % 40) as f32, 5.0 * (i / 40) as f32, 4.0, 4.0];
        at(
            &format!("d{i}"),
            Some("f"),
            place,
            json!({"fill":"#2456d6"}),
        )
    });
    let mut nodes = framed(dots);
    nodes[100] = at(
        "m",
        Some("f"),
        [0.0, 0.0, 100.0, 160.0],
        json!({"fill":"#000","isMask":"alpha"}),
    );
    let options = EncodeOptions::default();
    let (drawn, _) = draw(&nodes, 1.0, options, &mut resources);
    let masked = |x: usize, y: usize| drawn[y * 200 + x][0] == 0xff;
    // Those before the mask are all there, those after it only on the left.
    assert!([masked(152, 2), masked(52, 32), masked(152, 32)] == [false, false, true]);
    let view = EncodeOptions {
        viewport: Some(vello_common::kurbo::Rect::new(0.0, 0.0, 200.0, 160.0)),
        ..options
    };
    let (grouped, stats) = draw(&nodes, 1.0, view, &mut resources);
    assert!(stats.groups > 0 && drawn == grouped);
}
