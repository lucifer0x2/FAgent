//! When pictures are made, which, in what order, and when they are gone again. What they look like
//! is in `tests/backends/blur.rs`.
use crate::tests::{node, scene};
use crate::{
    encode_prepared, pixmap_source, shelf_id, Bin, CpuShelf, EncodeOptions, EncodeStats, Image,
    Keep, Making, PaintScene, Prepared, Resources, Room, Shelf,
};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::sync::Arc;
use vello_common::kurbo::{Affine, Rect};
use vello_common::paint::{ImageSource, TextureRegion};
use vello_common::peniko::ImageAlphaType;
use vello_common::TextureId;
use vello_cpu::{Pixmap, RenderContext};

/// A backend that keeps nothing but the count.
struct Gpu {
    id: u64,
    bin: Arc<Bin>,
    /// Width and height of every picture that was put there.
    puts: Vec<(u32, u32)>,
    /// It gives out textures, as a real one does, which `vello_cpu` cannot draw.
    textures: bool,
    /// It takes nothing that is wider.
    widest: u32,
    refused: usize,
}

impl Gpu {
    fn new() -> Self {
        Self {
            id: shelf_id(),
            bin: Arc::default(),
            puts: Vec::new(),
            textures: false,
            widest: u32::MAX,
            refused: 0,
        }
    }
}

impl Shelf for Gpu {
    fn id(&self) -> u64 {
        self.id
    }
    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String> {
        if width > self.widest {
            self.refused += 1;
            return Err("too wide".into());
        }
        self.puts.push((width, height));
        let id = TextureId(self.puts.len() as u64);
        let mut image = pixmap_source(rgba.into_owned(), width, height)?;
        if self.textures {
            image.source = ImageSource::external_texture(id, TextureRegion::Full, true);
        }
        Ok((image, self.bin.keep(id)))
    }
}

fn frame(children: Vec<Value>) -> PaintScene {
    let look = json!({"clip": true, "fill": "#3d6bd9"});
    let mut nodes = vec![node("f", None, "frame", [0.0, 0.0, 200.0, 400.0], look)];
    nodes.extend(children);
    scene(nodes, 200.0, 400.0)
}

fn bar(id: &str, y: f32) -> Value {
    let look = json!({"fill": "#ffffff40",
        "effects": [{"type": "backdrop-blur", "radius": 4}]});
    node(id, Some("f"), "frame", [0.0, y, 200.0, 40.0], look)
}

struct Host {
    scene: PaintScene,
    prepared: Prepared,
    resources: Resources,
    gpu: Gpu,
}

impl Host {
    fn new(scene: PaintScene) -> Self {
        Self {
            prepared: Prepared::new(&scene),
            scene,
            resources: Resources::new(),
            gpu: Gpu::new(),
        }
    }

    /// Makes at most `most` pictures for the part `view` of the scene.
    fn make(&mut self, view: Option<(Affine, EncodeOptions)>, most: usize) -> Making {
        let mut left = most;
        let mut more = || {
            let more = left > 0;
            left = left.saturating_sub(1);
            more
        };
        let seen = view.as_ref().map(|(camera, options)| (*camera, options));
        let nodes = &self.scene.nodes;
        (self.prepared).make(nodes, &mut self.resources, &mut self.gpu, seen, &mut more)
    }
}

fn view(x0: f64, y0: f64, x1: f64, y1: f64) -> Option<(Affine, EncodeOptions)> {
    let options = EncodeOptions {
        viewport: Some(Rect::new(x0, y0, x1, y1)),
        ..EncodeOptions::default()
    };
    Some((Affine::IDENTITY, options))
}

fn tops(making: &Making) -> Vec<f64> {
    making.shown.iter().map(|shown| shown.y0).collect()
}

#[test]
fn a_frame_has_time_for_some_and_the_last_one_asks_for_no_other() {
    let mut host = Host::new(frame(
        (0..5)
            .map(|i| bar(&i.to_string(), 80.0 * i as f32))
            .collect(),
    ));
    let first = host.make(None, 2);
    assert_eq!((tops(&first), first.left), (vec![0.0, 80.0], true));
    let second = host.make(None, 2);
    assert_eq!((tops(&second), second.left), (vec![160.0, 240.0], true));
    let last = host.make(None, 2);
    assert_eq!((tops(&last), last.left), (vec![320.0], false));
    // At rest nothing is made, and there is no time to ask for.
    let rest = host.make(None, 0);
    assert_eq!((tops(&rest), rest.left), (vec![], false));
    assert_eq!(host.gpu.puts.len(), 5);
}

/// It would be the first one again in every frame, and the board would never rest.
#[test]
fn what_the_shelf_refuses_is_not_tried_again() {
    let mut nodes = vec![photo("rectangle", "behind", 0.0)];
    nodes.extend((0..4).map(|i| bar(&i.to_string(), 80.0 * i as f32)));
    nodes[1]["effects"] = json!([{"type": "glass"}]);
    let mut host = Host::new(frame(nodes));
    host.gpu.widest = 300;
    let first = host.make(None, 1);
    assert!(first.failed.is_some() && first.shown.is_empty() && first.left);
    let others = host.make(None, 9);
    assert_eq!(tops(&others), [80.0, 160.0, 240.0]);
    assert!(others.failed.is_none() && !others.left);
    let rest = host.make(None, 0);
    assert!(rest.failed.is_none() && !rest.left && host.gpu.refused == 1);

    // Before something else is missing, or there is another backend.
    let red = || pixmap_source([200, 0, 0, 255].repeat(16), 4, 4).unwrap();
    host.resources.add_copy("behind", red());
    assert!(host.make(None, 9).failed.is_some());
    assert!(host.make(None, 9).failed.is_none());
    host.gpu = Gpu::new();
    assert_eq!(host.make(None, 9).shown.len(), 4);
}

#[test]
fn only_what_is_seen_is_made_with_what_shows_in_it() {
    // The second one lies over the first and shows it; the third is somewhere else.
    let mut host = Host::new(frame(vec![bar("a", 40.0), bar("b", 70.0), bar("c", 300.0)]));
    let making = host.make(view(0.0, 95.0, 200.0, 120.0), 9);
    assert_eq!(tops(&making), [40.0, 70.0], "the first is out of view");
    assert_eq!(tops(&host.make(None, 9)), [300.0]);

    // Without the time for both, the one that shows the other waits for it.
    let mut host = Host::new(frame(vec![bar("a", 40.0), bar("b", 70.0)]));
    let making = host.make(view(0.0, 95.0, 200.0, 120.0), 1);
    assert_eq!((tops(&making), making.left), (vec![40.0], true));

    // As a stand-in it needs none, nor does what is in one.
    let small = |scale: f64| {
        let options = EncodeOptions {
            collapse_below_px: 32.0,
            lod_scale: scale,
            ..EncodeOptions::default()
        };
        Some((Affine::scale(scale), options))
    };
    assert!(host.make(small(0.1), 9).shown.is_empty());
    assert_eq!(tops(&host.make(small(0.3), 9)), [70.0]);
}

/// Something of `kind` that shows the image `id`, which is also its name.
fn photo(kind: &str, id: &str, y: f32) -> Value {
    let paint = json!({"type": "image", "assetId": id});
    let look = match kind {
        "image" => json!({"assetId": id, "fit": "cover"}),
        "vector" => {
            json!({"vector": {"viewBox": [0, 0, 200, 60], "fill": paint,
            "parts": [{"d": "M0 0h200v60h-200z"}]}})
        }
        _ => json!({"fill": "transparent", "extraFills": [paint]}),
    };
    node(id, Some("f"), kind, [0.0, y, 200.0, 60.0], look)
}

#[test]
fn a_picture_is_made_again_for_an_image_that_comes_late() {
    for kind in ["image", "rectangle", "vector"] {
        comes_late(&|id, y| photo(kind, id, y));
    }
    // As the paint of what the group itself is, and in a blurred layer.
    let mut nodes = vec![photo("rectangle", "own", 0.0), photo("vector", "in", 0.0)];
    nodes[0]["effects"] = json!([{"type": "blur", "radius": 3}]);
    nodes[1]["parentId"] = json!("own");
    let host = Host::new(frame(nodes));
    let mut wanted = host.prepared.copied_images(&host.scene.nodes);
    wanted.sort_unstable();
    assert_eq!(wanted, ["in", "own"]);
}

fn comes_late(photo: &dyn Fn(&str, f32) -> Value) {
    let nodes = vec![
        photo("behind", 40.0),
        photo("away", 200.0),
        bar("a", 60.0),
        photo("over", 90.0),
    ];
    let mut host = Host::new(frame(nodes));
    let wanted = host.prepared.copied_images(&host.scene.nodes);
    assert_eq!(wanted, ["behind"], "not what is elsewhere or painted later");

    host.make(None, 9);
    let red = || pixmap_source([200, 0, 0, 255].repeat(16), 4, 4).unwrap();
    let before = picture(&host);
    // An image on the GPU alone changes nothing: a picture needs its pixels.
    assert!(!host.resources.has_copy("behind"));
    assert!(tops(&host.make(None, 9)).is_empty());
    host.resources.add_copy("behind", red());
    // Until there is time, what there is stays.
    let none = host.make(None, 0);
    assert!(none.left && none.shown.is_empty());
    assert_eq!(picture(&host), before);
    assert_eq!(tops(&host.make(None, 9)), [60.0]);
    assert_eq!(host.gpu.bin.take(), [TextureId(1)], "the old one is free");

    let mut fresh = Host::new(frame(vec![]));
    fresh.scene.nodes = host.scene.nodes.clone();
    fresh.prepared = Prepared::new(&fresh.scene);
    fresh.resources.add_copy("behind", red());
    fresh.make(None, 9);
    let after = picture(&host);
    assert!(after == picture(&fresh) && after != before);
    // An image of another content under its name needs its own pixels.
    host.resources.add_image("behind", red());
    assert!(host.resources.has_copy("behind"));
    host.resources.remove_image("behind");
    assert!(!host.resources.has_copy("behind"));
}

/// The pixels of the scene with the pictures there are.
fn picture(host: &Host) -> Vec<u8> {
    pixels(host, Affine::IDENTITY, EncodeOptions::default())
}

fn pixels(host: &Host, camera: Affine, options: EncodeOptions) -> Vec<u8> {
    drawn(host, camera, options).0
}

fn drawn(host: &Host, camera: Affine, options: EncodeOptions) -> (Vec<u8>, EncodeStats) {
    let mut context = RenderContext::new(200, 400);
    let mut resources = Resources::new();
    let (scene, prepared) = (&host.scene, &host.prepared);
    let stats = encode_prepared(
        &mut context,
        scene,
        prepared,
        &mut resources,
        camera,
        options,
    );
    context.flush();
    let mut pixmap = Pixmap::new(200, 400);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    (pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied), stats)
}

/// Most bars end where their frame does. The bar and what is behind it are one part there, which
/// the clip of the frame cuts without a layer as large as the frame.
#[test]
fn a_bar_along_the_edge_of_its_frame_needs_no_layer() {
    // Without it there is nothing to cut.
    let out = |bar: Value| {
        let look = json!({"fill": "#ffcc00"});
        let out = node(
            "out",
            Some("f"),
            "rectangle",
            [150.0, 300.0, 90.0, 40.0],
            look,
        );
        frame(vec![out, bar])
    };
    let mut host = Host::new(out(bar("a", 40.0)));
    let direct = EncodeOptions {
        viewport: Some(Rect::new(0.0, 0.0, 200.0, 400.0)),
        direct: true,
        ..EncodeOptions::default()
    };
    let camera = Affine::translate((0.4, 0.3)) * Affine::scale(0.9);
    for made in [false, true] {
        let (_, stats) = drawn(&host, camera, direct);
        assert_eq!(stats.layers, 0, "made: {made}");
        host.make(None, 9);
    }
    // A gradient is not in the picture, so there are two.
    let fade = json!({"type": "linear", "angle": 0, "stops": [[0, "#ffffff88"], [1, "#ffffff22"]]});
    let mut faded = bar("a", 40.0);
    faded["fill"] = fade;
    let mut host = Host::new(out(faded));
    host.make(None, 9);
    let (glass, stats) = drawn(&host, camera, direct);
    assert_eq!(stats.layers, 1);
    // It is drawn over it all the same.
    let mut clear = bar("a", 40.0);
    clear["fill"] = json!("#ffffff00");
    let mut host = Host::new(out(clear));
    host.make(None, 9);
    let clear = drawn(&host, camera, direct).0;
    let at = (54 * 200 + 100) * 4;
    assert!(glass[at] > clear[at] + 40, "{} {}", glass[at], clear[at]);
}

#[test]
fn pictures_go_with_their_scene_and_with_their_backend() {
    let mut host = Host::new(frame(vec![bar("a", 40.0), bar("b", 300.0)]));
    host.make(None, 9);
    assert!(host.prepared.picture_bytes() > 0);
    assert!(host.gpu.bin.take().is_empty());
    // A copy of the scene has none of its own; the pictures of the first one stay.
    drop(host.prepared.clone());
    assert!(host.gpu.bin.take().is_empty());

    // The device was lost and there is a new one. Nothing of the old one is drawn on it, in view
    // or not.
    let lost = std::mem::replace(&mut host.gpu, Gpu::new());
    let making = host.make(view(0.0, 0.0, 200.0, 100.0), 9);
    assert_eq!(tops(&making), [40.0]);
    assert_eq!(lost.bin.take().len(), 2);
    assert_eq!(host.gpu.puts.len(), 1);

    host.prepared.drop_pictures();
    assert_eq!(host.gpu.bin.take(), [TextureId(1)]);
    assert_eq!(host.prepared.picture_bytes(), 0);
    host.make(None, 9);
    host.prepared = Prepared::default();
    assert_eq!(host.gpu.bin.take(), [TextureId(2), TextureId(3)]);
}

/// A commit takes an effect away for no frame, and shows nothing that it took away.
#[test]
fn until_a_new_version_has_its_pictures_those_of_the_last_one_are_shown() {
    let soft = json!({"fill": "#ffffff", "effects": [{"type": "blur", "radius": 3}]});
    let nodes = || {
        vec![
            node(
                "under",
                Some("f"),
                "rectangle",
                [0.0, 30.0, 90.0, 60.0],
                json!({"fill": "#ffcc00"}),
            ),
            bar("bar", 40.0),
            node(
                "card",
                Some("f"),
                "frame",
                [20.0, 200.0, 90.0, 60.0],
                soft.clone(),
            ),
            node(
                "own",
                Some("card"),
                "rectangle",
                [30.0, 210.0, 40.0, 20.0],
                json!({"fill": "#c80000"}),
            ),
            node(
                "away",
                Some("f"),
                "rectangle",
                [120.0, 300.0, 40.0, 40.0],
                json!({"fill": "#000000"}),
            ),
        ]
    };
    // The next version of a frame with both pictures, and which of them stand in: whether the bar and the
    // card look as they did, without any new picture.
    let next = |change: &dyn Fn(&mut Vec<Value>)| {
        let mut host = Host::new(frame(nodes()));
        host.make(None, 9);
        let before = picture(&host);
        let mut new = nodes();
        change(&mut new);
        let last = std::mem::replace(&mut host.scene, frame(new));
        let old = std::mem::replace(&mut host.prepared, Prepared::new(&host.scene));
        host.prepared.follow(&host.scene.nodes, &old, &last.nodes);
        drop(old);
        let now = picture(&host);
        let same = [(100, 41), (20, 230)].map(|(x, y)| at(&now, x, y) == at(&before, x, y));
        (host, same)
    };
    let (mut host, same) = next(&|nodes| nodes[4]["fill"] = json!("#ffffff"));
    assert_eq!(same, [true, true], "something else has changed");
    assert!(host.gpu.bin.take().is_empty());
    // One after the other gets its own, and the old one is free.
    for (top, texture) in [(40.0, 1), (200.0, 2)] {
        let making = host.make(None, 1);
        assert_eq!(making.shown.len(), 1);
        assert!((tops(&making)[0] - top).abs() < 12.0);
        assert_eq!(host.gpu.bin.take(), [TextureId(texture)]);
    }
    let mut fresh = Host::new(host.scene.clone());
    fresh.make(None, 9);
    assert!(picture(&host) == picture(&fresh));

    let same = |change: &dyn Fn(&mut Vec<Value>)| next(change).1;
    assert_eq!(
        same(&|nodes| nodes[0]["fill"] = json!("#00ff00")),
        [true, true]
    );
    assert_eq!(
        same(&|nodes| nodes[3]["fill"] = json!("#00ff00")),
        [true, true]
    );
    // What is in it, or behind it, is gone; the other one stays.
    assert_eq!(same(&|nodes| drop(nodes.remove(0))), [false, true]);
    assert_eq!(
        same(&|nodes| nodes[0]["hidden"] = json!(true)),
        [false, true]
    );
    assert_eq!(same(&|nodes| drop(nodes.remove(3))), [true, false]);
    assert_eq!(same(&|nodes| nodes[3]["opacity"] = json!(0)), [true, false]);
    // Another effect, and another place.
    assert_eq!(
        same(&|nodes| nodes[2]["effects"][0]["radius"] = json!(4)),
        [true, false]
    );
    // What is behind a box goes with that. A layer in another place is another picture.
    assert_eq!(
        same(&|nodes| nodes[1]["bounds"]["height"] = json!(41)),
        [true, true]
    );
    assert_eq!(
        same(&|nodes| nodes[2]["bounds"]["height"] = json!(61)),
        [true, false]
    );

    // Not on another backend, and not once it is known that there will be no new one.
    let (mut host, _) = next(&|_| {});
    host.gpu = Gpu::new();
    host.make(None, 0);
    assert_eq!(host.prepared.picture_bytes(), 0);
    let (mut host, _) = next(&|_| {});
    host.gpu.widest = 0;
    let making = host.make(None, 9);
    assert_eq!((making.shown.len(), host.prepared.picture_bytes()), (2, 0));
}

#[test]
fn pictures_stay_small() {
    let layer_of = |[width, height]: [f32; 2], radius: f32| {
        let look = json!({"fill": "#ff0000", "effects": [{"type": "blur", "radius": radius}]});
        let nodes = vec![node(
            "a",
            None,
            "rectangle",
            [0.0, 0.0, width, height],
            look,
        )];
        let mut host = Host::new(scene(nodes, 100.0, 100.0));
        host.make(None, 9);
        assert_eq!(host.gpu.puts.len(), 1);
        host.gpu.puts[0]
    };
    let layer = |size: f32, radius: f32| layer_of([size, size / 2.0], radius);
    // 3 px for a standard deviation, over the box and 3 of them around it.
    let (width, height) = layer(400.0, 20.0);
    assert!(
        (78..=82).contains(&width) && (48..=52).contains(&height),
        "{width} × {height}"
    );
    let (width, height) = layer(9000.0, 1.0);
    assert!(
        width <= 4096 && width * height <= 1_010_000,
        "{width} × {height}"
    );
    let (width, height) = layer_of([200_000.0, 4.0], 1.0);
    assert!(width == 4096 && height >= 1, "{width} × {height}");
    let (width, _) = layer(100.0, 0.2);
    assert!(width <= 210, "never finer than 2 px for one: {width}");
}

#[test]
fn a_backdrop_that_cannot_show_has_no_picture() {
    let with = |change: &dyn Fn(&mut Vec<Value>)| {
        let look = json!({"opacity": 1.0});
        let mut nodes = vec![
            node("g", Some("f"), "group", [0.0, 0.0, 200.0, 400.0], look),
            bar("a", 40.0),
        ];
        nodes[1]["parentId"] = json!("g");
        change(&mut nodes);
        Prepared::new(&frame(nodes)).has_effects()
    };
    assert!(with(&|_| {}));
    assert!(
        !with(&|nodes| nodes[1]["fill"] = json!("#ffffff")),
        "an opaque fill"
    );
    assert!(!with(&|nodes| nodes[1]["hidden"] = json!(true)));
    assert!(
        !with(&|nodes| nodes[0]["opacity"] = json!(0)),
        "nothing of the group is seen"
    );
    assert!(
        !with(&|nodes| nodes[1]["bounds"]["y"] = json!(500)),
        "the frame cuts it"
    );
    assert!(with(&|nodes| nodes[0]["opacity"] = json!(0.5)));
    // Behind a root frame there is nothing.
    let mut root = frame(vec![]);
    root.nodes[0] = frame(vec![bar("a", 40.0)]).nodes.remove(1);
    root.nodes[0].parent_id = None;
    assert!(!Prepared::new(&root).has_effects());
}

/// `make` before a scene without effects costs nothing and changes nothing.
#[test]
fn a_scene_without_effects_asks_for_nothing() {
    let mut host = Host::new(frame(vec![node(
        "a",
        Some("f"),
        "rectangle",
        [0.0, 0.0, 9.0, 9.0],
        json!({}),
    )]));
    let making = host.make(None, 0);
    assert!(!making.left && making.shown.is_empty() && !host.prepared.has_effects());
    assert!(host.prepared.copied_images(&host.scene.nodes).is_empty());
    let making = (host.prepared).make(
        &host.scene.nodes,
        &mut host.resources,
        &mut CpuShelf,
        None,
        &mut || true,
    );
    assert!(making.shown.is_empty());
}

/// Effects one over the other at the edge of a clip add up there, also before their pictures are
/// made: `direct` drawing has to keep the clip's layer for them.
#[test]
fn blurs_that_meet_at_the_edge_of_a_clip_look_as_in_its_layer() {
    let row = |count: usize, of: &dyn Fn(usize) -> Value| {
        let look = json!({"clip": true, "fill": "#d62456"});
        let mut nodes = vec![node(
            "row",
            Some("f"),
            "frame",
            [20.0, 40.0, 120.0, 200.0],
            look,
        )];
        nodes.extend((0..count).map(of));
        nodes
    };
    // They end inside the clip, and their blur goes on beyond it.
    let layers = row(5, &|i| {
        let look = json!({"fill": "#000000", "effects": [{"type": "blur", "radius": 6}]});
        node(
            &format!("b{i}"),
            Some("row"),
            "rectangle",
            [40.0, 60.0, 98.0, 120.0],
            look,
        )
    });
    let glass = row(3, &|i| {
        let look = json!({"fill": "#ffffff08",
            "effects": [{"type": "backdrop-blur", "radius": 6}]});
        node(
            &format!("g{i}"),
            Some("row"),
            "rectangle",
            [60.0, 60.0, 200.0, 120.0],
            look,
        )
    });
    // One layer over the edge with much in it.
    let mut full = row(5, &|i| {
        let look = json!({"fill": "#000000"});
        node(
            &format!("b{i}"),
            Some("soft"),
            "rectangle",
            [90.0, 70.0, 90.0, 60.0],
            look,
        )
    });
    let look = json!({"effects": [{"type": "blur", "radius": 2}]});
    full.insert(
        2,
        node(
            "soft",
            Some("row"),
            "group",
            [80.0, 60.0, 110.0, 80.0],
            look,
        ),
    );
    for (name, nodes) in [("layers", layers), ("glass", glass), ("full", full)] {
        for made in [true, false] {
            let mut host = Host::new(frame(nodes.clone()));
            if made {
                host.make(None, 99);
            }
            for off in [0.2, 0.5, 0.8] {
                let camera = Affine::translate((off, 0.0));
                let draw = |direct| {
                    let options = EncodeOptions {
                        viewport: Some(Rect::new(0.0, 0.0, 200.0, 400.0)),
                        direct,
                        ..EncodeOptions::default()
                    };
                    pixels(&host, camera, options)
                };
                let pairs = draw(false).into_iter().zip(draw(true));
                let most = pairs.map(|(a, b)| a.abs_diff(b)).max().unwrap();
                assert!(most <= 8, "{name}, {made}, {off}: {most}");
            }
        }
    }
}

/// A frame with a box `user` that repeats `tile`, which is beside the frame and not drawn itself.
fn tiled(tile: Value, children: Vec<Value>, paint: Value) -> PaintScene {
    let mut own = node("tile", Some("f"), "frame", [300.0, 0.0, 20.0, 20.0], tile);
    own["opacity"] = json!(0);
    let look = json!({"extraFills": [paint]});
    let user = node(
        "user",
        Some("f"),
        "rectangle",
        [10.0, 10.0, 100.0, 100.0],
        look,
    );
    let mut nodes = vec![own];
    nodes.extend(children.into_iter().map(|mut child| {
        child["parentId"] = json!("tile");
        child
    }));
    nodes.push(user);
    frame(nodes)
}

fn pattern() -> Value {
    json!({"type": "pattern", "nodeId": "tile"})
}

fn at(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    pixels[(y * 200 + x) * 4..][..4].try_into().unwrap()
}

const GROUND: [u8; 4] = [0x3d, 0x6b, 0xd9, 255];
const RED: [u8; 4] = [200, 0, 0, 255];

#[test]
fn a_tile_shows_its_node_as_it_is_now_and_nothing_when_that_is_gone() {
    let shown = |change: &dyn Fn(&mut PaintScene)| {
        let mut scene = tiled(json!({"fill": "#c80000"}), vec![], pattern());
        change(&mut scene);
        let mut host = Host::new(scene);
        host.make(None, 9);
        at(&picture(&host), 50, 50)
    };
    assert_eq!(shown(&|_| {}), RED);
    let green = |scene: &mut PaintScene| scene.nodes[1].fill = "#00c800".into();
    assert_eq!(shown(&green), [0, 200, 0, 255]);
    assert_eq!(shown(&|scene| scene.nodes[1].hidden = true), GROUND);
    assert_eq!(shown(&|scene| drop(scene.nodes.remove(1))), GROUND);
    assert_eq!(shown(&|scene| scene.nodes[1].bounds.width = 0.0), GROUND);
    // Its own opacity does not count, whatever it is.
    assert_eq!(shown(&|scene| scene.nodes[1].opacity = 0.5), RED);
    // One that needs itself, which no commit has, ends there.
    let own = |scene: &mut PaintScene| {
        let paint = serde_json::from_value(json!([pattern()])).unwrap();
        scene.nodes[1].extra_fills = paint;
    };
    assert_eq!(shown(&own), RED);
    let mut scene = tiled(json!({"fill": "#c80000"}), vec![], pattern());
    own(&mut scene);
    assert_eq!(Prepared::new(&scene).effects.items.len(), 1);
    // A tile may have tiles.
    let chain = |scene: &mut PaintScene| {
        let paint = json!([{"type": "pattern", "nodeId": "deep"}]);
        scene.nodes[1].extra_fills = serde_json::from_value(paint).unwrap();
        let look = json!({"fill": "#00c800"});
        let deep = node("deep", Some("f"), "rectangle", [400.0, 0.0, 9.0, 9.0], look);
        scene.nodes.push(serde_json::from_value(deep).unwrap());
    };
    assert_eq!(shown(&chain), [0, 200, 0, 255]);
}

#[test]
fn a_tile_is_made_again_for_an_image_that_comes_late_and_noise_is_not() {
    let noise = json!({"type": "noise", "size": 2});
    let mut scene = tiled(json!({}), vec![photo("rectangle", "late", 0.0)], pattern());
    let look = json!({"extraFills": [noise]});
    let grain = node(
        "grain",
        Some("f"),
        "rectangle",
        [10.0, 200.0, 50.0, 50.0],
        look,
    );
    scene.nodes.push(serde_json::from_value(grain).unwrap());
    scene.nodes[2].bounds.x = 300.0;
    let mut host = Host::new(scene);
    let wanted = host.prepared.copied_images(&host.scene.nodes);
    assert_eq!(wanted, ["late"], "that is in the tile");
    host.make(None, 9);
    let before = picture(&host);
    assert_eq!(at(&before, 50, 50), [255, 0xe4, 0xe6, 255], "a placeholder");
    let red = pixmap_source([200, 0, 0, 255].repeat(16), 4, 4).unwrap();
    host.resources.add_copy("late", red);
    let making = host.make(None, 9);
    assert_eq!(tops(&making), [10.0], "only the tile, where it is seen");
    assert_eq!(at(&picture(&host), 50, 50), RED);
}

/// Equal paints are one picture; what is in a tile is made for it, wherever its node is.
#[test]
fn a_picture_of_a_paint_is_shared_and_only_made_when_it_is_seen() {
    let soft = json!({"fill": "#c80000", "effects": [{"type": "blur", "radius": 2}]});
    let dot = node("dot", None, "rectangle", [304.0, 4.0, 8.0, 8.0], soft);
    let mut scene = tiled(json!({"fill": "#ffffff"}), vec![dot], pattern());
    let mut again = scene.nodes[3].clone();
    (again.id, again.bounds.y) = ("again".into(), 300.0);
    let mut stroked = scene.nodes[3].clone();
    (stroked.id, stroked.bounds.y) = ("noise".into(), 200.0);
    let noise = json!([{"type": "noise", "size": 1}]);
    stroked.extra_fills = serde_json::from_value(noise).unwrap();
    scene.nodes.extend([again, stroked]);

    let mut host = Host::new(scene);
    // Where only the node is that is repeated, nobody sees the tile.
    assert!(tops(&host.make(view(300.0, 0.0, 320.0, 9.0), 9)).is_empty());
    // The blur in the tile, though the tile itself is far out of view, then the tile.
    let making = host.make(view(0.0, 0.0, 200.0, 100.0), 9);
    assert_eq!(making.shown.len(), 2, "{making:?}");
    assert!(
        tops(&host.make(view(0.0, 310.0, 200.0, 390.0), 9)).is_empty(),
        "it is there already"
    );
    assert_eq!(tops(&host.make(None, 9)), [200.0], "the noise is left");
    // With another opacity it is the same picture, with another gap it is not.
    let mut scene = host.scene.clone();
    let (user, again) = (3, 4);
    let change = |key: &str, value: Value| {
        let mut paint = pattern();
        paint[key] = value;
        serde_json::from_value(json!([paint])).unwrap()
    };
    scene.nodes[user].extra_fills = change("opacity", json!(0.5));
    let made = |scene: &PaintScene| Host::new(scene.clone()).make(None, 9).shown.len();
    assert_eq!(made(&scene), 3);
    scene.nodes[again].extra_fills = change("gap", json!(3));
    assert_eq!(made(&scene), 4);

    // Grains that nobody can see need no picture, and nor does what is a stand-in.
    let far = |scale: f64, collapse: f64| {
        let options = EncodeOptions {
            collapse_below_px: collapse,
            lod_scale: scale,
            ..EncodeOptions::default()
        };
        Some((Affine::scale(scale), options))
    };
    host.prepared.drop_pictures();
    assert_eq!(host.make(far(0.45, 0.0), 9).shown.len(), 2);
    host.prepared.drop_pictures();
    assert!(host.make(far(0.45, 60.0), 9).shown.is_empty());
}

#[test]
fn a_backdrop_in_a_tile_sees_only_the_tile() {
    // The tile lies over something red, which a bar in it blurs where the tile itself is.
    let look = json!({"fill": "#ffffff01", "effects": [{"type": "backdrop-blur", "radius": 4}]});
    let bar = node("bar", None, "frame", [300.0, 0.0, 20.0, 20.0], look);
    let mut scene = tiled(json!({"fill": "#00c80080"}), vec![bar], pattern());
    scene.nodes[1].opacity = 1.0;
    let red = json!({"fill": "#c80000"});
    let under = node(
        "under",
        Some("f"),
        "rectangle",
        [280.0, 0.0, 60.0, 60.0],
        red,
    );
    scene
        .nodes
        .insert(1, serde_json::from_value(under).unwrap());
    let mut host = Host::new(scene);
    host.make(None, 9);
    // Only the ground of the frame shows through its green.
    let [r, g, b, _] = at(&picture(&host), 50, 50);
    assert!(r < 24 && g > 160 && b < 70, "{r} {g} {b}");
}

#[test]
fn large_textures_stay_within_the_limits() {
    let rough = |id: &str, size: [f32; 2]| {
        let look = json!({"fill": "#c80000",
            "effects": [{"type": "dither", "size": 4}, {"type": "texture", "size": 5, "radius": 5}]});
        node(id, None, "rectangle", [0.0, 0.0, size[0], size[1]], look)
    };
    let puts = |nodes: Vec<Value>| {
        let mut host = Host::new(scene(nodes, 100.0, 100.0));
        host.make(None, usize::MAX);
        host.gpu.puts
    };
    let pixels = |puts: &[(u32, u32)]| puts.iter().map(|(w, h)| w * h).sum::<u32>();
    for size in [[3000.0, 2000.0], [40_000.0, 30.0], [100_000.0, 100_000.0]] {
        let puts = puts(vec![rough("a", size)]);
        let (width, height) = puts[0];
        assert!(
            width.max(height) <= 4096 && width * height <= 1_030_000,
            "{width} × {height}"
        );
        // The smaller ones add a third.
        assert!(pixels(&puts) < 1_380_000, "{puts:?}");
        assert!(puts
            .windows(2)
            .all(|two| two[1].0 <= two[0].0.div_ceil(2) + 1));
    }
    // At their size, two pixels for one px.
    let (width, height) = puts(vec![rough("a", [100.0, 50.0])])[0];
    assert_eq!(
        (width, height),
        (232, 128),
        "100 × 50 px and 6 around them, from and to a multiple of 4 px"
    );
    let many: Vec<Value> = (0..40)
        .map(|i| rough(&format!("n{i}"), [900.0, 900.0]))
        .collect();
    assert!(pixels(&puts(many)) < 45_000_000, "all of them together");

    let tile = |scale: f32| {
        let mut paint = pattern();
        paint["scale"] = json!(scale);
        let mut scene = tiled(json!({"fill": "#c80000"}), vec![], paint);
        scene.nodes[1].bounds.width = 5000.0;
        let mut host = Host::new(scene);
        host.make(None, 9);
        host.gpu.puts
    };
    let (width, height) = tile(100.0)[0];
    assert!(
        width * height <= 1_010_000 && width <= 4096,
        "{width} × {height}"
    );
    assert_eq!(tile(1.0).last(), Some(&(1, 1)), "down to its mean color");
}

/// Whatever they are of, all pictures of a scene together have no more pixels than it may have, and small ones
/// keep theirs.
#[test]
fn many_large_pictures_share_what_there_is() {
    let look = |kind: usize, i: usize| match kind {
        0 => json!({"effects": [{"type": "blur", "radius": 1}]}),
        1 => json!({"effects": [{"type": "texture", "size": 5, "radius": 5}]}),
        2 => json!({"extraFills": [{"type": "noise", "size": 8, "seed": i}]}),
        _ => json!({"extraFills": [{"type": "mesh", "points": [[0, 0, "#f00"],
            [1, 0.001 * i as f64, "#0f0"], [0, 1, "#00f"]]}]}),
    };
    // The sizes of the first pictures, and of all with `usize::MAX`.
    let puts = |kinds: &[usize], count: usize, side: f32, first: usize| {
        let mut nodes = vec![node(
            "first",
            None,
            "frame",
            [0.0, 0.0, side, side],
            look(kinds[0], 0),
        )];
        for i in 1..count {
            let look = look(kinds[i % kinds.len()], i);
            nodes.push(node(
                &format!("n{i}"),
                None,
                "frame",
                [0.0, 0.0, 700.0, 700.0],
                look,
            ));
        }
        let mut host = Host::new(scene(nodes, 100.0, 100.0));
        host.make(None, first);
        host.gpu.puts
    };
    // Those with edges have a third more in smaller ones of themselves.
    for (kinds, count, most) in [
        (&[0][..], 60, 33_000_000),
        (&[0, 1, 2, 3], 100, 45_000_000),
        (&[3], 700, 33_000_000),
    ] {
        let puts = puts(kinds, count, 700.0, usize::MAX);
        let all: u32 = puts.iter().map(|(width, height)| width * height).sum();
        assert!(
            (10_000_000..most).contains(&all),
            "{kinds:?} × {count}: {all}"
        );
    }
    // As many as there is room for have what they have alone, and so has a small one among many.
    let first = |count: usize, side: f32| puts(&[0], count, side, 1)[0];
    let alone = first(1, 700.0);
    assert_eq!(first(32, 700.0), alone);
    assert!(first(40, 700.0).0 < alone.0);
    assert_eq!(first(2000, 50.0), first(1, 50.0));
}

/// A tile much larger than the box that shows its corner is as sharp there as any other.
#[test]
fn of_a_large_tile_only_what_shows_is_made() {
    // Stripes 3 px wide, from the first column on, 24 px in the pattern.
    let stripes = (0..50).map(|i| {
        let bounds = [300.0 + 6.0 * i as f32, 0.0, 3.0, 300.0];
        node(
            &format!("s{i}"),
            None,
            "rectangle",
            bounds,
            json!({"fill": "#000000"}),
        )
    });
    let with = |scale: f32, offset: Option<&str>, change: &dyn Fn(&mut Value)| {
        let mut paint = pattern();
        (paint["scale"], paint["offset"]) = (json!(scale), json!(offset));
        let mut scene = tiled(json!({"fill": "#ffffff"}), stripes.clone().collect(), paint);
        (scene.nodes[1].bounds.width, scene.nodes[1].bounds.height) = (300.0, 300.0);
        let mut user = serde_json::to_value(scene.nodes.last().unwrap()).unwrap();
        change(&mut user);
        *scene.nodes.last_mut().unwrap() = serde_json::from_value(user).unwrap();
        Host::new(scene)
    };
    for offset in [None, Some("row"), Some("column")] {
        let mut host = with(8.0, offset, &|_| {});
        host.make(None, 9);
        let (width, height) = host.gpu.puts[0];
        assert!(
            (200..=208).contains(&width) && (200..=208).contains(&height),
            "{width} × {height}"
        );
        let drawn = picture(&host);
        for x in 11..109 {
            let expected = if (x - 10) / 24 % 2 == 0 { 0 } else { 255 };
            let is_edge = (x - 10) % 24 == 0 || (x - 10) % 24 == 23;
            let red = at(&drawn, x, 60)[0];
            assert!(
                is_edge || red == expected,
                "{offset:?}, {x}: {red}, not {expected}"
            );
        }
    }
    // One that fits is made whole, as are those that something else than a box shows, and those for a preview.
    let whole = |host: &mut Host| {
        host.make(None, 9);
        host.gpu.puts[0]
    };
    assert_eq!(whole(&mut with(1.0, None, &|_| {})), (600, 600));
    let line = |user: &mut Value| {
        let paint = user["extraFills"][0].clone();
        user["stroke"] = json!({"color": ["#000", "#000", "#000", "#000"], "width": [4, 4, 4, 4],
            "align": "outside", "paint": paint});
    };
    assert_eq!(whole(&mut with(8.0, None, &line)), (1000, 1000));
    let mut preview = with(8.0, None, &|_| {});
    preview.prepared.effects.whole_tiles = true;
    assert_eq!(whole(&mut preview), (1000, 1000));
    // Of a wide box all that repeats across, and what shows down.
    let wide = |user: &mut Value| user["bounds"]["width"] = json!(5000);
    let (width, height) = whole(&mut with(8.0, None, &wide));
    assert!(
        width > 3000 && (120..260).contains(&height),
        "{width} × {height}"
    );
}

/// An export has all pixels of an image, also in a picture that is much smaller than that.
#[test]
fn a_large_photo_in_an_effect_keeps_its_detail() {
    let look = json!({"assetId": "photo", "fit": "fill",
        "effects": [{"type": "texture", "size": 5, "radius": 0.05}]});
    let photo = node("photo", Some("f"), "image", [0.0, 0.0, 512.0, 16.0], look);
    let mut host = Host::new(frame(vec![photo]));
    // Stripes of 2 pixels, which are half a px wide.
    let stripes = (0..2048 * 64).flat_map(|i| {
        let v = if i % 4 < 2 { 0 } else { 255 };
        [v, v, v, 255]
    });
    let stripes = pixmap_source(stripes.collect(), 2048, 64).unwrap();
    host.resources.add_image("photo", stripes);
    host.make(None, 9);
    let drawn = pixels(&host, Affine::scale(2.0), EncodeOptions::default());
    for x in 8..190 {
        let red = at(&drawn, x, 16)[0];
        assert!(if x % 2 == 0 { red < 40 } else { red > 215 }, "{x}: {red}");
    }
}

/// Too small to be drawn itself, a node has the mean color of what it is painted with, a pattern that
/// of the node it repeats, which may have a pattern too.
#[test]
fn the_stand_in_of_a_made_paint_is_its_mean_color() {
    let color = |scene: PaintScene, id: &str| {
        let i = scene.nodes.iter().position(|n| n.id == id).unwrap();
        let color = Prepared::new(&scene).lod.color(i).to_rgba8();
        [color.r, color.g, color.b, color.a]
    };
    let of = |paint: Value| color(tiled(json!({"fill": "#c80000"}), vec![], paint), "user");
    assert_eq!(of(pattern()), RED);
    // A tile of 20 px with a gap of 20 is a quarter of its cell.
    let mut thin = pattern();
    (thin["gap"], thin["opacity"]) = (json!(20), json!(0.5));
    let [r, g, b, a] = of(thin);
    assert!(
        r.abs_diff(200) < 2 && (g, b, a) == (0, 0, 32),
        "{r} {g} {b} {a}"
    );
    let noise = json!({"type": "noise", "density": 0.5, "colors": ["#ff0000", "#0000ff"]});
    let [r, g, b, a] = of(noise);
    assert!(
        r.abs_diff(128) < 3 && g == 0 && b.abs_diff(128) < 3 && a == 128,
        "{r} {g} {b} {a}"
    );
    let mesh = json!({"type": "mesh", "points": [[0, 0, "#f00"], [1, 0, "#0f0"], [0, 1, "#00f"]]});
    assert_eq!(of(mesh), [85, 85, 85, 255]);

    // `tile` repeats `deep`, and a vector and a stroke have the pattern.
    let paint = json!({"type": "pattern", "nodeId": "deep"});
    let mut scene = tiled(json!({"extraFills": [paint]}), vec![], pattern());
    let deep = json!({"fill": "#00c800"});
    let deep = node("deep", Some("f"), "rectangle", [400.0, 0.0, 9.0, 9.0], deep);
    let icon = json!({"vector": {"viewBox": [0, 0, 10, 10], "fill": pattern(),
        "parts": [{"d": "M0 0h10v10h-10z"}]}});
    let icon = node("icon", Some("f"), "vector", [0.0, 0.0, 10.0, 10.0], icon);
    scene.nodes.push(serde_json::from_value(deep).unwrap());
    scene.nodes.push(serde_json::from_value(icon).unwrap());
    for id in ["user", "icon"] {
        assert_eq!(color(scene.clone(), id), [0, 200, 0, 255], "{id}");
    }

    // A line that is seen by its stroke alone has no area to repeat, with a gap or without.
    let line = json!({"fill": "#c80000", "stroke": {"align": "center", "width": [4, 4, 4, 4],
        "color": ["#c80000", "#c80000", "#c80000", "#c80000"]}});
    for gap in [0, 8] {
        let mut lines = pattern();
        lines["gap"] = json!(gap);
        let mut scene = tiled(line.clone(), vec![], lines);
        let tile = scene.nodes.iter_mut().find(|n| n.id == "tile").unwrap();
        tile.bounds.height = 0.0;
        let user = scene.nodes.iter_mut().find(|n| n.id == "user").unwrap();
        user.fill = "#111111".into();
        assert_eq!(color(scene, "user"), [0x11, 0x11, 0x11, 255], "{gap}");
    }
}

/// As fine as pixels, with halves of themselves, and made again for an image that comes late.
#[test]
fn glass_and_blurs_that_grow_are_pictures_like_the_others() {
    let pane = |effect: Value| {
        let mut pane = bar("a", 60.0);
        pane["effects"] = json!([effect]);
        pane
    };
    for effect in [
        json!({"type": "glass"}),
        json!({"type": "glass", "radius": 0}),
        json!({"type": "backdrop-blur", "radius": [0, 6]}),
    ] {
        let nodes = vec![photo("image", "behind", 40.0), pane(effect.clone())];
        let mut host = Host::new(frame(nodes));
        let wanted = host.prepared.copied_images(&host.scene.nodes);
        assert_eq!(wanted, ["behind"], "{effect}");
        assert_eq!(tops(&host.make(None, 9)), [60.0]);
        // 200 × 40 px, and pixels around that where the frame goes on.
        let puts = host.gpu.puts.clone();
        assert!(
            (400..=416).contains(&puts[0].0) && (80..=96).contains(&puts[0].1),
            "{puts:?}"
        );
        assert!(
            puts.windows(2).all(|two| two[0].0 / 2 == two[1].0),
            "{puts:?}"
        );
        assert!(puts.last().unwrap().0 <= 8, "{puts:?}");

        let before = picture(&host);
        let red = pixmap_source([200, 0, 0, 255].repeat(16), 4, 4).unwrap();
        host.resources.add_copy("behind", red);
        assert_eq!(tops(&host.make(None, 9)), [60.0], "{effect}");
        assert_eq!(host.gpu.bin.take().len(), puts.len(), "the old one is free");
        assert!(picture(&host) != before, "{effect}");
        assert!(host.make(None, 9).shown.is_empty());
    }
    // A large one is coarser, and a wide blur at both ends needs no more than its finer end.
    let size = |effect: Value| {
        let look = json!({"effects": [effect]});
        let big = node("a", Some("f"), "frame", [0.0, 0.0, 3000.0, 2000.0], look);
        let ground = node(
            "f",
            None,
            "frame",
            [0.0, 0.0, 3000.0, 2000.0],
            json!({"fill": "#3d6bd9"}),
        );
        let mut host = Host::new(scene(vec![ground, big], 100.0, 100.0));
        host.make(None, 9);
        host.gpu.puts[0]
    };
    let (width, height) = size(json!({"type": "glass"}));
    assert!(width * height <= 1_050_000, "{width} × {height}");
    let (width, _) = size(json!({"type": "backdrop-blur", "radius": [60, 90]}));
    assert!((300..=316).contains(&width), "{width}");
}

/// A picture is drawn on a canvas that is a little larger than what it needs. What lies there has a picture that
/// it does not show, and of which the CPU has no pixels.
#[test]
fn a_picture_just_beyond_the_reach_of_another_is_no_part_of_it() {
    let look = json!({"fill": "#ffffff40", "effects": [{"type": "backdrop-blur", "radius": 40}]});
    let soft = json!({"fill": "#c80000", "effects": [{"type": "blur", "radius": 10}]});
    for step in 0..60 {
        let y = 192.0 + 0.2 * step as f32;
        let nodes = vec![
            node(
                "soft",
                Some("f"),
                "rectangle",
                [40.0, y, 120.0, 120.0],
                soft.clone(),
            ),
            node(
                "bar",
                Some("f"),
                "frame",
                [0.0, 0.0, 200.0, 40.0],
                look.clone(),
            ),
        ];
        let mut host = Host::new(frame(nodes));
        host.gpu.textures = true;
        assert_eq!(host.make(None, 9).shown.len(), 2, "{y}");
    }
}

/// The same with every effect, in random designs.
#[test]
fn pictures_of_random_designs_are_made_from_pixels_alone() {
    use crate::direct_random_tests::*;
    // Without the first ones nothing lay just beyond the reach of another picture.
    let mut made = 0;
    let near = [181, 314, 332, 470, 526, 559, 595, 995, 1169, 1318];
    for seed in near.into_iter().chain(0..10) {
        let mut rng = crate::lod_tests::Rng::new(700_000 + seed);
        let mut nodes = design(&mut rng, 1.0, true, true, crate::vector::tests::icons());
        soften(&mut rng, &mut nodes, 1.0);
        roughen(&mut nodes, seed);
        if seed % 2 == 0 {
            glaze(&mut nodes, seed);
        }
        if seed % 3 == 0 {
            mask_some(&mut nodes, seed);
        }
        if seed % 4 == 0 {
            turn_some(&mut nodes, seed);
        }
        let mut host = Host::new(scene(nodes, 400.0, 300.0));
        (host.resources, host.gpu.textures) = (resources(), true);
        made += host.make(None, usize::MAX).shown.len();
    }
    assert!(made > 200, "{made}");
}

/// Bars that are faded out, or in something that is, take no room among those that are drawn.
#[test]
fn only_bars_that_show_count_for_the_limit() {
    let made = |faded: bool| {
        let mut all: Vec<Value> = (0..34)
            .map(|k| bar(&format!("b{k}"), 11.0 * k as f32))
            .collect();
        if faded {
            all[0]["opacity"] = json!(0);
            all[7]["parentId"] = json!("b0");
        }
        let tops = tops(&Host::new(frame(all)).make(None, 99));
        (tops.len(), tops.last().copied())
    };
    assert_eq!(made(false), (32, Some(11.0 * 31.0)));
    assert_eq!(made(true), (32, Some(11.0 * 33.0)));
}

/// Frames that come into view and go do not change what the pictures of the others may have.
#[test]
fn room_on_a_board_goes_in_steps() {
    let mut room = Room::default();
    let mut fit = |count: usize| {
        room.fit(vec![1e6; count]);
        room
    };
    let all = fit(1);
    assert_eq!(fit(32), all, "there is enough");
    let some = fit(33);
    assert_ne!(some, all);
    for count in [60, 33, 20, 61, 17, 40] {
        assert_eq!(fit(count), some, "{count}");
    }
    let few = fit(100);
    assert_ne!(few, some);
    for count in [120, 70, 100, 122, 65] {
        assert_eq!(fit(count), few, "{count}");
    }
    assert_eq!(fit(30), some);
    assert_eq!(fit(16), all);
}

/// With less room only the pictures that have too much are made anew, and once.
#[test]
fn a_picture_follows_the_room_there_is() {
    let paint = |kind: &str, more: Value| {
        let mut paint = json!({"type": kind});
        paint
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"extraFills": [paint]})
    };
    let grain = json!({"size": 8, "density": 1, "colors": ["#c80000"], "seed": 1});
    let red = json!({"points": [[0, 0, "#c80000"], [1, 0, "#c80000"], [0, 1, "#c80000"]]});
    let place = [0.0, 0.0, 200.0, 100.0];
    let scene = frame(vec![
        node(
            "large",
            Some("f"),
            "rectangle",
            place,
            paint("noise", grain),
        ),
        node("small", Some("f"), "rectangle", place, paint("mesh", red)),
    ]);
    let mut host = Host::new(scene);
    assert_eq!(host.make(None, 9).shown.len(), 2);
    let whole = host.prepared.picture_bytes();
    let mut room = Room::default();
    room.fit(vec![1e6; 100]);
    host.prepared.give(room);
    assert_eq!(host.prepared.picture_bytes(), whole, "it is still there");
    assert_eq!(host.make(None, 9).shown.len(), 1);
    assert!(host.prepared.picture_bytes() < whole / 2);
    assert!(host.make(None, 9).shown.is_empty());
    host.prepared.give(Room::default());
    assert_eq!(host.make(None, 9).shown.len(), 1);
    assert_eq!(host.prepared.picture_bytes(), whole);
}
