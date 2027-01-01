//! Pictures made by a thread of its own ([`Prepared::wanted`] and what follows on that), against those that are made
//! at once and as fine as any ([`Prepared::make`]).
use crate::direct_random_tests::as_the_board;
use crate::tests::{node, scene};
use crate::{
    encode_prepared, CpuShelf, EncodeOptions, Image, Keep, Making, PaintScene, Prepared, Resources,
    Room, Shelf, Wanted,
};
use serde_json::{json, Value};
use std::borrow::Cow;
use vello_common::kurbo::{Affine, Rect};
use vello_common::paint::{ImageSource, TextureRegion};
use vello_common::peniko::ImageAlphaType;
use vello_common::TextureId;
use vello_cpu::{Pixmap, RenderContext};

const SIDE: f32 = 200.0;

/// A frame of 200 × 200 with stripes of several colors, and `over` in it.
fn page(over: Vec<Value>) -> PaintScene {
    let whole = [0.0, 0.0, SIDE, SIDE];
    let look = json!({"fill": "#6b7fa8", "clip": true});
    let mut nodes = vec![node("f", None, "frame", whole, look)];
    let colors = [
        "#e8734a", "#101418", "#ffffff", "#2f9e77", "#ffcc00", "#8f5fd0",
    ];
    nodes.extend(
        colors
            .iter()
            .cycle()
            .take(12)
            .enumerate()
            .map(|(i, color)| {
                let at = [4.0 + 16.0 * i as f32, 10.0, 9.0, 180.0];
                let look = json!({"fill": color});
                node(&format!("stripe{i}"), Some("f"), "rectangle", at, look)
            }),
    );
    nodes.extend(over);
    scene(nodes, SIDE.into(), SIDE.into())
}

fn glass(id: &str, parent: &str, at: [f32; 4], radius: f32) -> Value {
    let effect = json!({"type": "glass", "radius": radius, "depth": 12});
    let look = json!({"fill": "#ffffff30", "radius": 14, "effects": [effect]});
    node(id, Some(parent), "frame", at, look)
}

/// Two of them, of which the second one shows the first one.
fn stacked() -> PaintScene {
    page(vec![
        glass("under", "f", [20.0, 30.0, 120.0, 100.0], 3.0),
        glass("over", "f", [50.0, 60.0, 130.0, 110.0], 2.0),
    ])
}

struct Board {
    scene: PaintScene,
    prepared: Prepared,
    resources: Resources,
    room: Room,
}

impl Board {
    fn new(scene: &PaintScene) -> Self {
        Self {
            scene: scene.clone(),
            prepared: Prepared::for_board(scene),
            resources: Resources::new(),
            room: Room::default(),
        }
    }

    /// With pictures that no thread has made.
    fn at_once(scene: &PaintScene) -> Self {
        let mut board = Self::new(scene);
        let all = &mut || true;
        let nodes = &board.scene.nodes;
        (board.prepared).make(nodes, &mut board.resources, &mut CpuShelf, None, all);
        board
    }

    fn wanted(&mut self, per_px: f64) -> Vec<Wanted> {
        let options = EncodeOptions::default();
        let (seen, nodes) = ((Affine::IDENTITY, &options), &self.scene.nodes);
        let how = (self.room, per_px);
        (self.prepared).wanted(nodes, &mut self.resources, seen, how)
    }

    /// As the other thread does it.
    fn make(&self, wanted: &Wanted) -> bool {
        let begins = self.prepared.begin(wanted);
        if begins {
            let nodes = &self.scene.nodes;
            (self.prepared).make_wanted(nodes, &mut Resources::new(), wanted);
        }
        begins
    }

    fn take(&self) -> Making {
        self.prepared.take(&mut CpuShelf, &mut |_| true)
    }

    /// Until nothing is wanted any more; how many were made.
    fn rest(&mut self, per_px: f64) -> usize {
        let mut made = 0;
        for _ in 0..20 {
            self.take();
            let wanted = self.wanted(per_px);
            if wanted.is_empty() {
                return made;
            }
            made += wanted.iter().filter(|wanted| self.make(wanted)).count();
        }
        panic!("it never rests");
    }

    fn drawn(&mut self, zoom: f64) -> Vec<u8> {
        let side = (f64::from(SIDE) * zoom).round() as u16;
        let options = EncodeOptions {
            viewport: Some(Rect::new(0.0, 0.0, side.into(), side.into())),
            direct: true,
            // Everything is drawn as itself, however small.
            collapse_below_px: 0.0,
            ..as_the_board(zoom)
        };
        let mut context = RenderContext::new(side, side);
        let Self {
            scene,
            prepared,
            resources,
            ..
        } = self;
        let camera = Affine::scale(zoom);
        encode_prepared(&mut context, scene, prepared, resources, camera, options);
        context.flush();
        let mut pixmap = Pixmap::new(side, side);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        pixmap.take_rgba8(ImageAlphaType::Alpha)
    }
}

/// How far they are apart at most, and in how many pixels by more than 8.
fn apart(a: &[u8], b: &[u8]) -> (u8, usize) {
    let pixels = a.chunks(4).zip(b.chunks(4));
    let far = pixels.map(|(a, b)| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap());
    far.fold((0, 0), |(most, count), far| {
        (far.max(most), count + usize::from(far > 8))
    })
}

/// While it takes a picture, the thread goes on with the next one.
struct Slow<'a> {
    board: &'a Board,
    next: Vec<Wanted>,
}

impl Shelf for Slow<'_> {
    fn id(&self) -> u64 {
        CpuShelf.id()
    }

    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String> {
        for wanted in self.next.drain(..) {
            assert!(self.board.make(&wanted));
        }
        CpuShelf.put(rgba, width, height)
    }
}

#[test]
fn a_picture_finds_those_in_it_wherever_they_are() {
    let scene = stacked();
    let whole = Board::at_once(&scene).drawn(1.0);
    // The first one is taken while the second one is made.
    let mut board = Board::new(&scene);
    let wanted = board.wanted(2.0);
    assert_eq!(wanted.len(), 2);
    assert!(board.make(&wanted[0]));
    let next = wanted[1..].to_vec();
    let mut shelf = Slow {
        board: &board,
        next,
    };
    let making = board.prepared.take(&mut shelf, &mut |_| true);
    assert_eq!((making.shown.len(), making.failed), (2, None));
    assert_eq!(board.rest(2.0), 0, "both are there");
    assert_eq!(apart(&board.drawn(1.0), &whole), (0, 0));
}

#[test]
fn a_picture_is_not_made_once_those_in_it_are_dropped() {
    let scene = stacked();
    let whole = Board::at_once(&scene).drawn(1.0);
    for begun in [false, true] {
        let mut board = Board::new(&scene);
        let wanted = board.wanted(2.0);
        assert!(board.make(&wanted[0]));
        if begun {
            assert!(board.prepared.begin(&wanted[1]));
        }
        // Its frame was out of view for a moment, or its tab was not in front.
        board.prepared.drop_pictures();
        if begun {
            let nodes = &board.scene.nodes;
            (board.prepared).make_wanted(nodes, &mut Resources::new(), &wanted[1]);
        } else {
            assert!(!board.make(&wanted[1]));
        }
        assert_eq!(board.prepared.picture_bytes(), 0, "it would be without one");
        assert_eq!(board.rest(2.0), 2);
        assert_eq!(apart(&board.drawn(1.0), &whole), (0, 0), "begun: {begun}");
    }
}

/// With a new GPU there is a new thread as well, and the old one ends after what it is at.
#[test]
fn a_picture_waits_for_one_in_it_that_another_thread_is_at() {
    let mut board = Board::new(&stacked());
    let first = board.wanted(2.0);
    assert!(board.prepared.begin(&first[0]));
    let second = board.wanted(2.0);
    assert_eq!(second.len(), 1, "one is begun");
    assert!(!board.make(&second[0]));
    let nodes = &board.scene.nodes;
    (board.prepared).make_wanted(nodes, &mut Resources::new(), &first[0]);
    assert!(board.make(&second[0]));
    // One that cannot be made holds up no other.
    let mut board = Board::new(&stacked());
    let wanted = board.wanted(2.0);
    assert!(board.prepared.begin(&wanted[0]));
    board.prepared.give_up(&wanted[0]);
    assert!(board.make(&wanted[1]));
    assert_eq!(board.rest(2.0), 0, "it is not tried again");
}

/// A thread that is at a picture when the GPU is lost brings it to the next one, unless something in it was on the old
/// one alone.
#[test]
fn what_was_on_another_shelf_is_made_again() {
    struct Other(CpuShelf);
    impl Shelf for Other {
        fn id(&self) -> u64 {
            7
        }
        fn put(
            &mut self,
            rgba: Cow<'_, [u8]>,
            width: u32,
            height: u32,
        ) -> Result<(Image, Keep), String> {
            self.0.put(rgba, width, height)
        }
    }
    let scene = stacked();
    let mut board = Board::new(&scene);
    let wanted = board.wanted(2.0);
    assert!(board.make(&wanted[0]));
    board.prepared.take(&mut Other(CpuShelf), &mut |_| true);
    assert!(board.prepared.begin(&wanted[1]));
    // The new one.
    board.take();
    let nodes = &board.scene.nodes;
    (board.prepared).make_wanted(nodes, &mut Resources::new(), &wanted[1]);
    assert_eq!(board.prepared.picture_bytes(), 0);
    assert_eq!(board.rest(2.0), 2);
    let whole = Board::at_once(&scene).drawn(1.0);
    assert_eq!(apart(&board.drawn(1.0), &whole), (0, 0));
}

/// Scenes with a glass in another picture, by what that is.
fn nested() -> Vec<(&'static str, PaintScene)> {
    let place = [20.0, 20.0, 160.0, 160.0];
    let inner = || glass("inner", "g", [40.0, 40.0, 110.0, 110.0], 2.0);
    let within = |look: Value| vec![node("g", Some("f"), "frame", place, look), inner()];
    let effect = |effect: Value| within(json!({"fill": "#ffffff20", "effects": [effect]}));
    let over = |effect: Value| {
        let look = json!({"fill": "#ffffff10", "effects": [effect]});
        let below = glass("below", "f", [30.0, 30.0, 120.0, 120.0], 2.0);
        vec![below, node("g", Some("f"), "frame", place, look)]
    };
    let tiles = json!({"fill": {"type": "pattern", "nodeId": "g", "scale": 0.5}});
    let mut repeated = within(json!({"fill": "#e8a15e"}));
    let below = [0.0, 100.0, 200.0, 100.0];
    repeated.push(node("tiles", Some("f"), "rectangle", below, tiles));
    let mut masking = within(json!({"isMask": "luminance", "fill": "#808080"}));
    let photo = json!({"fill": "#2456d6"});
    masking.push(node("photo", Some("f"), "rectangle", place, photo));
    let texture = json!({"type": "texture", "size": 4, "radius": 3});
    let cases = [
        ("texture", effect(texture)),
        ("dither", effect(json!({"type": "dither", "size": 2}))),
        ("halftone", effect(json!({"type": "halftone", "size": 4}))),
        ("blur", effect(json!({"type": "blur", "radius": 1.5}))),
        ("pattern", repeated),
        ("mask", masking),
        (
            "backdrop blur",
            over(json!({"type": "backdrop-blur", "radius": 1})),
        ),
        (
            "glass",
            over(json!({"type": "glass", "radius": 1, "depth": 8})),
        ),
    ];
    let cases = cases.into_iter();
    cases.map(|(name, nodes)| (name, page(nodes))).collect()
}

/// Whatever shows a glass has the same pixels at every zoom, or is made anew for another one.
#[test]
fn a_glass_in_another_picture_is_as_sharp_as_if_it_were_seen_from_near_at_once() {
    for (name, scene) in nested() {
        let mut at_once = Board::at_once(&scene);
        let whole = at_once.drawn(2.0);
        for first in [1.0 / 16.0, 0.125, 0.25, 0.5] {
            let mut board = Board::new(&scene);
            assert!(board.rest(first) > 1, "{name} shows no other picture");
            // From afar it is the same picture. The glass that a pattern repeats is on the board as well.
            if !matches!(name, "glass" | "pattern") {
                let found = apart(&board.drawn(1.0), &at_once.drawn(1.0));
                assert_eq!(found, (0, 0), "{name}, seen at {first}");
            }
            board.rest(2.0);
            let found = apart(&board.drawn(2.0), &whole);
            assert_eq!(found, (0, 0), "{name}, first seen at {first}");
            let again = board.rest(first) + board.rest(2.0);
            assert_eq!(again, 0, "{name}: on the way back");
        }
    }
}

/// A large one has all the pixels that it can have long before those in it do.
#[test]
fn a_picture_is_made_anew_when_one_in_it_gets_finer() {
    let look =
        json!({"fill": "#ffffff10", "effects": [{"type": "glass", "radius": 1, "depth": 8}]});
    let scene = page(vec![
        glass("small", "f", [40.0, 40.0, 40.0, 40.0], 1.0),
        node("over", Some("f"), "frame", [10.0, 10.0, 180.0, 180.0], look),
    ]);
    let seen = |views: &[f64]| {
        let mut board = Board::new(&scene);
        // Room for 2,000 pixels each.
        board.room.fit_in(vec![2000.0; 8], 15_999.0);
        for &per_px in views {
            board.rest(per_px);
        }
        board.drawn(2.0)
    };
    let (first, whole) = (seen(&[0.25]), seen(&[2.0]));
    assert!(apart(&first, &whole).0 > 4, "it makes no difference");
    assert_eq!(apart(&seen(&[0.25, 2.0]), &whole), (0, 0));
}

/// What is made ahead relies on that: a frame must not be dropped for it.
#[test]
fn a_picture_takes_no_more_bytes_than_are_counted_for_it() {
    /// Has textures, so what others show is kept as pixels as well.
    struct Textures;
    impl Shelf for Textures {
        fn id(&self) -> u64 {
            3
        }
        fn put(
            &mut self,
            _: Cow<'_, [u8]>,
            width: u32,
            height: u32,
        ) -> Result<(Image, Keep), String> {
            let source = ImageSource::external_texture(TextureId(1), TextureRegion::Full, true);
            let image = Image {
                source,
                width,
                height,
            };
            Ok((image, Keep::default()))
        }
    }
    let mut scenes = nested();
    let mesh = json!({"type": "mesh", "points": [[0, 0, "#ff0000"], [1, 1, "#0000ff"]]});
    for size in [0.5, 1.0, 3.0, 9.0] {
        let noise = json!({"type": "noise", "size": size});
        let look = json!({"fill": noise, "extraFills": [mesh]});
        let whole = [0.0, 0.0, 200.0, 200.0];
        scenes.push((
            "paints",
            page(vec![node("p", Some("f"), "rectangle", whole, look)]),
        ));
    }
    let (mut counted, mut taken) = (0, 0);
    for (name, scene) in scenes {
        for per_px in [1.0 / 64.0, 0.125, 0.5, 1.0, 2.0] {
            let mut board = Board::new(&scene);
            for wanted in board.wanted(per_px) {
                let most = board.prepared.bytes_wanted(&scene.nodes, &wanted);
                let before = board.prepared.picture_bytes();
                assert!(board.make(&wanted));
                let waiting = board.prepared.picture_bytes() - before;
                board.prepared.take(&mut Textures, &mut |_| true);
                let there = board.prepared.picture_bytes() - before;
                assert!(
                    waiting <= there && there <= most,
                    "{name} at {per_px}: {there}, {most}"
                );
                (counted, taken) = (counted + most, taken + there);
            }
        }
    }
    println!("{taken} of {counted}");
    assert!(counted < taken * 3 / 2, "{taken} of {counted}");
}

/// The light of a glass as a view from afar shows it: against the finest picture, averaged down.
#[test]
fn a_glass_from_afar_has_its_light_on_all_sides() {
    let lit = |size: f32| {
        let effect = json!({"type": "glass", "radius": 3, "depth": 16, "lightAngle": -45,
            "lightIntensity": 1, "splay": 0.3});
        let look = json!({"fill": "#ffffff00", "radius": 18, "effects": [effect]});
        let at = [23.0, 23.0, size, size];
        let ground = json!({"fill": "#101418", "clip": true});
        let nodes = vec![
            node("f", None, "frame", [0.0, 0.0, SIDE, SIDE], ground),
            node("glass", Some("f"), "frame", at, look),
        ];
        scene(nodes, SIDE.into(), SIDE.into())
    };
    for (zoom, per_px) in [
        (0.0625, 0.0625),
        (0.125, 0.125),
        (0.25, 0.25),
        (0.29, 0.25),
        (0.5, 0.5),
        (0.9, 1.0),
    ] {
        for size in [101.0, 128.0, 150.0] {
            let scene = lit(size);
            let whole = Board::at_once(&scene).drawn(zoom);
            let mut board = Board::new(&scene);
            board.rest(per_px);
            let seen = board.drawn(zoom);
            let side = (f64::from(SIDE) * zoom).round() as usize;
            let middle = ((23.0 + f64::from(size) / 2.0) * zoom) as usize;
            // The brightest pixel of each side, half way along that.
            let sides = |pixels: &[u8]| -> [u8; 4] {
                let at = |x: usize, y: usize| pixels[4 * (y * side + x)];
                let most = |range: std::ops::Range<usize>, of: &dyn Fn(usize) -> u8| {
                    range.map(of).max().unwrap()
                };
                [
                    most(0..middle, &|x| at(x, middle)),
                    most(0..middle, &|y| at(middle, y)),
                    most(middle..side, &|x| at(x, middle)),
                    most(middle..side, &|y| at(middle, y)),
                ]
            };
            let (seen_sides, whole_sides) = (sides(&seen), sides(&whole));
            let (most, _) = apart(&seen, &whole);
            println!("{size} at {zoom}: {seen_sides:?} as {whole_sides:?}, {most}");
            // At a sixteenth all of it are nine pixels, and those at the far end are half beyond it.
            let near = if zoom < 0.1 { 14 } else { 6 };
            for (seen, whole) in seen_sides.iter().zip(whole_sides) {
                assert!(seen.abs_diff(whole) <= near, "{size} at {zoom}");
            }
            assert!(most <= 16, "{size} at {zoom}: {most}");
        }
    }
}
