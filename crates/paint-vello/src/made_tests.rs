//! When pictures are made, which, in what order, and when they are gone again. What they look like
//! is in `tests/backends/blur.rs`.
use crate::tests::{node, scene};
use crate::{
    encode_prepared, pixmap_source, shelf_id, Bin, CpuShelf, EncodeOptions, EncodeStats, Image,
    Keep, Making, PaintScene, Prepared, Resources, Shelf,
};
use serde_json::{json, Value};
use std::sync::Arc;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_common::TextureId;
use vello_cpu::{Pixmap, RenderContext};

/// A backend that keeps nothing but the count.
struct Gpu {
    id: u64,
    bin: Arc<Bin>,
    /// Width and height of every picture that was put there.
    puts: Vec<(u32, u32)>,
}

impl Gpu {
    fn new() -> Self {
        Self {
            id: shelf_id(),
            bin: Arc::default(),
            puts: Vec::new(),
        }
    }
}

impl Shelf for Gpu {
    fn id(&self) -> u64 {
        self.id
    }
    fn put(&mut self, rgba: Vec<u8>, width: u32, height: u32) -> Result<(Image, Keep), String> {
        self.puts.push((width, height));
        let keep = self.bin.keep(TextureId(self.puts.len() as u64));
        Ok((pixmap_source(rgba, width, height)?, keep))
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
