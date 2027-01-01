//! Random designs, drawn directly and with their layers, on `vello_cpu`. `SEEDS=1000..9000`
//! tries more of them than the test does by itself, `SHOW=1` names the ones that are far apart.
use crate::direct_tests::assert_close;
use crate::lod_tests::Rng;
use crate::nesting_tests::Nesting;
use crate::tests::{node, scene};
use crate::{encode_prepared, pixmap_source, CpuShelf};
use crate::{EncodeOptions, EncodeStats, PaintScene, Prepared, Resources, Shadows};
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const SIZE: (u16, u16) = (260, 200);
const FILLS: [&str; 8] = [
    "#ffffff", "#000000", "#17324d", "#e8a15e", "#f4f6fa", "#2456d6", "#d62456", "#101418",
];

pub(crate) fn resources() -> Resources {
    let font = json!({"id": "noto", "family": "FAgent Noto Sans", "weight": 400,
        "style": "normal", "url": "/resources/noto.ttf",
        "hash": "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d"});
    let bytes = include_bytes!("../../../renderer/fonts/NotoSans.ttf");
    let mut resources = Resources::new();
    let font = serde_json::from_value(font).unwrap();
    resources.add_font(&font, bytes).unwrap();
    let opaque = vec![255; 8 * 8 * 4];
    let half: Vec<u8> = (0..64).flat_map(|i| [i, i, 120, 120 + i]).collect();
    resources.add_image("white", pixmap_source(opaque, 8, 8).unwrap());
    resources.add_image("half", pixmap_source(half, 8, 8).unwrap());
    resources
}

struct Design<'a> {
    rng: &'a mut Rng,
    nodes: Vec<Value>,
    /// The side of a device pixel.
    pixel: f64,
    /// Drawn last.
    faint: Vec<Value>,
    /// Also with texts that run over themselves, and boxes that meet near the corner of a clip.
    tight: bool,
    /// Also with nodes that are faint by their opacity, and in frames with [`Design::add_case`].
    wide: bool,
    /// Icons in place of some boxes.
    icons: Vec<Value>,
}

impl Design<'_> {
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.rng.next() as usize % from.len()]
    }

    fn color(&mut self) -> String {
        let alpha = self.pick(&["", "", "", "", "ff", "80", "33", "0d", "01"]);
        format!("{}{alpha}", self.pick(&FILLS))
    }

    /// From where to where a child goes along one side of its parent, as designs place them: over
    /// all of it, from one edge, a little inside, over the edge, or anywhere.
    fn span(&mut self, side: f64) -> (f64, f64) {
        let part = self.rng.range(0.2, 0.8) * side;
        let pixel = self.pixel;
        let near = self.pick(&[
            0.0,
            0.0,
            0.3 * pixel,
            0.8 * pixel,
            1.2 * pixel,
            1.0,
            5.0,
            16.0,
        ]);
        match self.rng.next() % 8 {
            0 | 1 => (0.0, side),
            2 => (near, part),
            3 => (side - part - near, part),
            4 => (near, (side - 2.0 * near).max(1.0)),
            5 => (-self.rng.range(0.0, 0.5) * side, part),
            6 => (side - self.rng.range(0.1, 0.9) * part, part),
            _ => (self.rng.range(-0.1, 0.7) * side, part),
        }
    }

    fn shadows(&mut self) -> Value {
        let count = self.pick(&[1, 1, 1, 2, 2, 8]);
        let shadows: Vec<Value> = (0..count)
            .map(|_| {
                let alpha = self.pick(&["0d", "1f", "26", "40", "4d", "80", "ff"]);
                json!({"x": self.pick(&[0, 0, 0, 3, -6]), "y": self.pick(&[0, 1, 4, 8, 20]),
                    "blur": self.pick(&[0, 1, 2, 4, 12, 24, 60]),
                    "spread": self.pick(&[0, 0, 0, 1, 4, -3]),
                    "inset": self.rng.chance(0.25), "color": format!("{}{alpha}", self.pick(&FILLS))})
            })
            .collect();
        json!(shadows)
    }

    fn stroke(&mut self) -> Value {
        let color = self.color();
        let width = self.pick(&[1, 1, 2, 5]);
        let align = self.pick(&["inside", "inside", "center", "outside"]);
        let mut stroke = json!({"color": [color, color, color, color], "width": [width, width, width, width],
            "align": align});
        match self.rng.next() % 6 {
            0 => stroke["color"][0] = json!("#22c55e"),
            1 => stroke["width"] = json!([0, 0, width, 0]),
            2 => stroke["dash"] = json!([6, 3]),
            _ => {}
        }
        stroke
    }

    /// One of the icons, or a shape that covers its box and more, in one paint or several.
    fn vector(&mut self) -> Value {
        const SHAPES: [&str; 4] = [
            "M0 0h24v24H0z",
            "M-6-6h36v36H-6zM6 6h12v12H6z",
            "M12 0a12 12 0 1 0 0 24 12 12 0 1 0 0-24",
            "M0 12h24M12 0v24",
        ];
        let mut own = json!({"viewBox": [0, 0, 24, 24], "parts": [{"d": self.pick(&SHAPES)}]});
        if self.rng.chance(0.6) {
            let at = self.rng.next() as usize % self.icons.len();
            own = self.icons[at].clone();
        }
        let width = own["viewBox"][2].as_f64().unwrap() / self.pick(&[24.0, 12.0, 4.0]);
        let stroke = json!({"color": self.color(), "width": width,
            "cap": self.pick(&["round", "butt", "square"]), "join": self.pick(&["round", "miter"])});
        match self.rng.next() % 6 {
            0 => own["fill"] = json!(self.color()),
            1 => own["stroke"] = stroke,
            2 => (own["fill"], own["stroke"]) = (json!(self.color()), stroke),
            3 => {
                let stops = json!([[0, self.color()], [1, self.color()]]);
                own["fill"] = json!({"type": "linear", "angle": 30, "stops": stops});
            }
            4 => {
                let mut over = own["parts"][0].clone();
                over["fill"] = json!(self.color());
                over["opacity"] = json!(self.pick(&[0.1, 0.5, 1.0]));
                own["parts"].as_array_mut().unwrap().push(over);
            }
            _ => {}
        }
        if self.rng.chance(0.3) {
            own["parts"][0]["fillRule"] = json!("evenodd");
        }
        let opacity = self.pick(&[1.0, 1.0, 1.0, 0.5]);
        json!({"vector": own, "opacity": opacity})
    }

    fn add(&mut self, parent: Option<(usize, [f64; 4])>, depth: usize) {
        let (x, y, w, h) = match parent {
            None => (
                0.0,
                0.0,
                self.rng.range(120.0, 500.0),
                self.rng.range(100.0, 400.0),
            ),
            Some((_, [px, py, pw, ph])) => {
                let ((x, w), (y, h)) = (self.span(pw), self.span(ph));
                // Layouts leave parts of a pixel here and there.
                let off = if self.rng.chance(0.2) {
                    self.rng.range(0.0, 1.0)
                } else {
                    0.0
                };
                (px + x + off, py + y + off, w, h)
            }
        };
        let mut kind = match self.rng.next() % 10 {
            _ if depth == 0 => "frame",
            0 | 1 => "text",
            2 => "image",
            3 | 4 => "rectangle",
            _ => "frame",
        };
        let fill = match self.rng.next() % 6 {
            0 => json!("transparent"),
            1 => json!({"type": "linear", "angle": 30,
                "stops": [[0, self.color()], [1, self.color()]]}),
            _ => json!(self.color()),
        };
        let radius = match self.rng.next() % 8 {
            0 => json!(8),
            1 => json!(16),
            2 => json!(400),
            3 => json!([20, 20, 0, 0]),
            _ => json!(0),
        };
        let mut look = json!({"fill": fill, "radius": radius, "clip": self.rng.chance(0.65)});
        if self.rng.chance(0.15) {
            look["opacity"] = json!(self.pick(&[0.1, 0.5, 0.9]));
        }
        if self.rng.chance(0.3) {
            look["shadow"] = self.shadows();
        }
        if self.rng.chance(0.3) {
            look["stroke"] = self.stroke();
        }
        match kind {
            "image" => {
                look["assetId"] = json!(self.pick(&["white", "white", "half", "missing"]));
                look["fit"] = json!(self.pick(&["cover", "contain", "fill"]));
            }
            "text" => {
                let size = self.pick(&[9.0, 14.0, 24.0, 60.0]);
                look = json!({"fill": self.color(), "fontId": "noto", "fontSize": size,
                    "lineHeight": size * 1.3, "lines": [
                        {"text": "Words over", "x": 0, "y": size, "width": size * 5.4},
                        {"text": "the edge", "x": 0, "y": size * 2.3, "width": size * 4.2}]});
                if self.rng.chance(0.3) {
                    look["decoration"] = json!({"line": "underline", "offset": 2, "thickness": 2});
                }
            }
            _ => {}
        }
        if self.tight && kind == "text" {
            let size = look["fontSize"].as_f64().unwrap();
            look["letterSpacing"] = json!(size * self.pick(&[0.0, 0.0, -0.03, -0.1, -0.4]));
            let line = size * self.pick(&[1.3, 1.3, 1.0, 0.6, 0.1]);
            look["lines"][1]["y"] = json!(size + line);
        }
        if !self.icons.is_empty() && matches!(kind, "rectangle" | "text" | "image") {
            kind = "vector";
            look = self.vector();
        }
        if self.wide && self.rng.chance(0.2) {
            look["opacity"] = json!(self.pick(&[0.01, 0.02, 0.05, 0.12, 0.3]));
        }
        let id = self.nodes.len();
        let name = parent.map(|(parent, _)| format!("n{parent}"));
        let bounds = [x, y, w, h].map(|v| v as f32);
        let new = node(&format!("n{id}"), name.as_deref(), kind, bounds, look);
        self.nodes.push(new);
        // Many of one, too faint to show alone.
        if parent.is_some() && kind == "rectangle" && self.rng.chance(0.08) {
            let mut faint = self.nodes[id].clone();
            faint["fill"] = json!(format!(
                "{}{}",
                self.pick(&FILLS),
                self.pick(&["01", "02", "05"])
            ));
            faint["shadow"] = json!([]);
            for copy in 0..self.pick(&[6, 12, 40]) {
                faint["id"] = json!(format!("n{id}-{copy}"));
                self.faint.push(faint.clone());
            }
        }
        if self.tight && kind == "frame" && self.rng.chance(0.3) {
            self.add_meeting(id, [x, y, w, h]);
        }
        if self.wide && kind == "frame" && self.rng.chance(0.5) {
            self.add_case(id, [x, y, w, h]);
        }
        if kind == "frame" && depth < 5 {
            for _ in 0..self.pick(&[1, 2, 2, 3, 4]) {
                if self.nodes.len() < 40 {
                    self.add(Some((id, [x, y, w, h])), depth + 1);
                }
            }
        }
    }

    /// In frame `parent`: many nodes on one spot that are faint by their opacity, letters that are
    /// taller than their line under its upper edge, or a card at its lower one with corners that are
    /// almost the same and with a small and a large shadow in either order.
    fn add_case(&mut self, parent: usize, [x, y, w, h]: [f64; 4]) {
        let any = |rng: &mut Rng| format!("#{:06x}", rng.next() >> 40);
        let (at, step) = (
            self.rng.range(0.1, 0.6),
            self.rng.range(0.0, 6.0) * self.pixel,
        );
        let mut add = |part: usize, kind: &str, bounds: [f64; 4], look: Value| {
            let (id, parent) = (format!("c{parent}-{part}"), format!("n{parent}"));
            let bounds = bounds.map(|v| v as f32);
            self.faint
                .push(node(&id, Some(&parent), kind, bounds, look));
        };
        match self.rng.next() % 3 {
            0 => {
                let opacity = 0.01 * (1 + self.rng.next() % 12) as f64;
                let mut look = json!({"fill": any(self.rng), "opacity": opacity});
                let mut kind = "rectangle";
                if !self.icons.is_empty() {
                    kind = "vector";
                    let parts = json!([{"d": "M0 0h24v24H0z"}]);
                    look = json!({"opacity": opacity, "vector": {"viewBox": [0, 0, 24, 24],
                        "fill": look["fill"], "parts": parts}});
                }
                let count = [14, 20, 30][self.rng.next() as usize % 3];
                for part in 0..count {
                    let less = 0.01 * part as f64;
                    let (left, top) = (x + (at + less) * w, y + (at + less) * h);
                    let bounds = [left, top, (0.9 - at - 2.0 * less) * w, (0.4 - less) * h];
                    add(part, kind, bounds, look.clone());
                }
            }
            1 => {
                // All that culling takes it to cover is in the frame, but not always its marks.
                let size = self.rng.range(0.3, 1.0) * (0.2 * w).min(0.3 * h);
                let line = size * self.rng.range(0.9, 1.05);
                let under = y + self.rng.range(0.0, 0.08) * size;
                let letters = ["ẪM Ỗ", "Ỗ Ẫ", "Ễ"][self.rng.next() as usize % 3];
                let lines = json!([{"text": letters, "x": 0, "y": size, "width": 2.0 * size}]);
                let look = json!({"fill": any(self.rng), "fontId": "noto", "fontSize": size,
                    "lineHeight": line, "lines": lines});
                let bounds = [x + 1.2 * size, under, 2.0 * size, line];
                add(0, "text", bounds, look);
            }
            _ => {
                let of = |rng: &mut Rng, from: &[f64]| from[rng.next() as usize % from.len()];
                let alpha = ["12", "1f", "33"][self.rng.next() as usize % 3];
                let color = format!("{}{alpha}", any(self.rng));
                let small = json!({"x": 0, "y": 1, "blur": of(self.rng, &[0.0, 0.0, 3.0]),
                    "spread": 0, "color": color});
                let large = json!({"x": 0, "y": of(self.rng, &[4.0, 12.0, 30.0]),
                    "blur": of(self.rng, &[12.0, 24.0, 60.0]),
                    "spread": of(self.rng, &[0.0, -4.0, 12.0, 40.0]), "color": color});
                let shadow = match self.rng.chance(0.5) {
                    true => json!([small, large]),
                    false => json!([large, small]),
                };
                let (r, more) = (
                    of(self.rng, &[4.0, 8.0]),
                    of(self.rng, &[0.0, 0.0005, 0.0009]),
                );
                let look = json!({"fill": any(self.rng), "radius": [r, r + more, r, r],
                    "shadow": shadow});
                let bounds = [x + at * w, y + 0.6 * h - step, 0.3 * w, 0.4 * h];
                add(0, "rectangle", bounds, look);
            }
        }
    }

    /// Two boxes over the left or right edge of frame `parent`, which meet within a few pixels of
    /// its corner.
    fn add_meeting(&mut self, parent: usize, [x, y, w, h]: [f64; 4]) {
        let step = self.rng.range(0.0, 5.0) * self.pixel;
        let at = if self.rng.chance(0.5) {
            y + step
        } else {
            y + h - step
        };
        let x = if self.rng.chance(0.5) { x } else { x + w } - 0.2 * w;
        for (part, (y0, y1)) in [(y - 0.1 * h, at), (at, y + 1.1 * h)]
            .into_iter()
            .enumerate()
        {
            let bounds = [x, y0, 0.4 * w, y1 - y0].map(|v| v as f32);
            let id = format!("m{parent}-{part}");
            let look = json!({"fill": self.color()});
            let parent = format!("n{parent}");
            let new = node(&id, Some(&parent), "rectangle", bounds, look);
            self.faint.push(new);
        }
    }
}

/// `tight` and `wide` ones have cases that were added later, and so have those with `icons`. The
/// others are still what they were, for the seeds that found something.
pub(crate) fn design(
    rng: &mut Rng,
    scale: f64,
    tight: bool,
    wide: bool,
    icons: Vec<Value>,
) -> Vec<Value> {
    let mut design = Design {
        rng,
        nodes: Vec::new(),
        pixel: 1.0 / scale,
        faint: Vec::new(),
        tight,
        wide,
        icons,
    };
    design.add(None, 0);
    design.nodes.extend(design.faint);
    design.nodes
}

/// The level of detail of the desktop's board at `scale` (`View::lod`).
pub(crate) fn as_the_board(scale: f64) -> EncodeOptions {
    let band = (2.0 * scale.log2()).floor();
    let ramp = 0.5_f64.powf((4.0 - (-2.0 - band).max(1.0)).max(0.0));
    EncodeOptions {
        shadows: if scale < 0.5 {
            Shadows::Analytic
        } else {
            Shadows::Filter
        },
        greek_below_px: 4.0,
        collapse_below_px: if scale < 0.5 { 41.0 * ramp } else { 0.0 },
        lod_scale: if scale < 0.5 {
            2.0_f64.powf(band / 2.0)
        } else {
            0.0
        },
        elide_clips: true,
        widest_blur: 400.0,
        whole_labels: true,
        ..EncodeOptions::default()
    }
}

struct Look<'a> {
    scene: &'a PaintScene,
    prepared: &'a Prepared,
    camera: Affine,
    options: EncodeOptions,
}

impl Look<'_> {
    /// The part of the view `at`, a rect of whole cells of 4 px, with a plan, or with every layer and the
    /// shadows that a plan has.
    fn draw(
        &self,
        direct: bool,
        at: [u16; 4],
        resources: &mut Resources,
    ) -> (EncodeStats, Vec<u8>) {
        let options = EncodeOptions {
            direct,
            direct_shadows: true,
            ..self.options
        };
        self.draw_with(options, at, resources)
    }

    fn draw_with(
        &self,
        options: EncodeOptions,
        [x, y, w, h]: [u16; 4],
        resources: &mut Resources,
    ) -> (EncodeStats, Vec<u8>) {
        let options = EncodeOptions {
            viewport: Some(Rect::new(0.0, 0.0, w.into(), h.into())),
            ..options
        };
        let camera = Affine::translate((-f64::from(x), -f64::from(y))) * self.camera;
        let mut context = RenderContext::new(w, h);
        let (scene, prepared) = (self.scene, self.prepared);
        let stats = encode_prepared(&mut context, scene, prepared, resources, camera, options);
        context.flush();
        let mut pixmap = Pixmap::new(w, h);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        (stats, pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied))
    }

    /// Fails when a layer is inside a clip path.
    fn check_nesting(&self, resources: &mut Resources) {
        for direct in [true, false] {
            let options = EncodeOptions {
                viewport: Some(Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into())),
                direct,
                ..self.options
            };
            let mut nesting = Nesting::default();
            let (scene, prepared, camera) = (self.scene, self.prepared, self.camera);
            encode_prepared(&mut nesting, scene, prepared, resources, camera, options);
            nesting.finish();
        }
    }
}

/// By how much the furthest channel of each pixel differs.
fn apart(a: &[u8], b: &[u8]) -> impl Iterator<Item = u8> {
    let pixels = a.chunks(4).zip(b.chunks(4));
    let far = pixels.map(|(a, b)| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap());
    far.collect::<Vec<_>>().into_iter()
}

/// Designs from this seed on are tight ([`design`]).
const TIGHT: u64 = 1_000_000;

/// From here on they are tight and wide.
const WIDE: u64 = 2_000_000;

/// From here on they are tight and have vectors, but are not wide. The random numbers are those of
/// the seeds from [`WIDE`] on.
const ICONS: u64 = 3_000_000;

/// From here on they are all of it.
const WIDE_ICONS: u64 = 4_000_000;

/// From here on they have effects as well ([`soften`]).
const SOFT: u64 = 5_000_000;

/// Gives some of the nodes blurs of themselves and of what is behind them.
pub(crate) fn soften(rng: &mut Rng, nodes: &mut [Value], scale: f64) {
    for n in nodes.iter_mut() {
        let radius = rng.range(1.0, 14.0) / scale.min(1.0);
        let boxed = n["kind"] != "text" && n["kind"] != "vector";
        let mut effects = Vec::new();
        if boxed && rng.chance(0.3) {
            effects.push(json!({"type": "backdrop-blur", "radius": radius}));
            if rng.chance(0.7) {
                n["fill"] = json!("#ffffff40");
            }
        }
        if rng.chance(0.12) {
            effects.push(json!({"type": "blur", "radius": radius / 2.0}));
        }
        n["effects"] = json!(effects);
    }
}

fn seeds() -> Vec<u64> {
    let Ok(range) = std::env::var("SEEDS") else {
        // Those named were off once.
        return (0..150)
            .chain([5250, 15615, 38650, 85421, 196447, 258699])
            .chain(TIGHT..TIGHT + 100)
            .chain([498, 2004, 2549, 5841, 6131, 7114, 7744].map(|seed| TIGHT + seed))
            .chain(WIDE..WIDE + 60)
            .chain([307, 381, 480, 542].map(|seed| WIDE + seed))
            .chain(ICONS..ICONS + 80)
            // These are off when the pieces of an icon are cut one by one.
            .chain([332, 466, 529, 537, 693, 761, 865].map(|seed| ICONS + seed))
            .chain(WIDE_ICONS..WIDE_ICONS + 40)
            .chain(SOFT..SOFT + 120)
            .collect();
    };
    let (from, to) = range.split_once("..").expect("SEEDS=from..to");
    (from.parse().unwrap()..to.parse().unwrap()).collect()
}

/// Paints of the other kinds (Task 65, P1) for a third of the boxes and vectors, as a scene has them.
fn repaint(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(90_000 + seed);
    let boxes = nodes.iter_mut().filter(|n| n["kind"] != "text");
    for node in boxes {
        if !rng.chance(0.35) {
            continue;
        }
        let mut color = || {
            let alpha = ["", "", "ff", "80", "33", "00"][rng.next() as usize % 6];
            json!(format!(
                "{}{alpha}",
                FILLS[rng.next() as usize % FILLS.len()]
            ))
        };
        let stops = json!([[0, color()], [0.4, color()], [1, color()]]);
        let center = [rng.range(-0.2, 1.2), rng.range(-0.2, 1.2)];
        let angle = rng.range(-90.0, 90.0);
        let paint = match rng.next() % 7 {
            0 => json!({"type":"conic","angle":angle,"center":center,"stops":stops}),
            1 | 2 => json!({"type":"diamond","angle":angle,"center":center,"stops":stops}),
            3 => json!({"type":"radial","angle":angle,"radius":[80, 30],"stops":stops}),
            4 => json!({"type":"linear","from":center,"to":[0.5, 0.4],"stops":stops}),
            5 => json!({"type":"image","assetId":"half","fit":"tile","scale":3}),
            _ => {
                let asset = ["white", "half", "missing"][rng.next() as usize % 3];
                let fit = ["cover", "contain", "fit"][rng.next() as usize % 3];
                json!({"type":"image","assetId":asset,"fit":fit})
            }
        };
        if node["kind"] == "vector" {
            node["vector"]["fill"] = paint;
            continue;
        }
        node["fill"] = json!("transparent");
        node["extraFills"] = json!([paint]);
    }
}

/// Smooths the corners of most boxes that have round ones, and paints with every kind.
fn smooth(nodes: &mut [Value], seed: u64) {
    repaint(nodes, seed);
    let mut rng = Rng::new(70_000 + seed);
    for node in nodes.iter_mut().filter(|node| node["radius"] != 0) {
        let amount = [0.0, 0.3, 0.6, 0.6, 1.0, 1.0][rng.next() as usize % 6];
        node["cornerSmoothing"] = json!(amount);
    }
}

/// Paints, outlines and shadows for most texts, and paints for half of the strokes (Task 65, P3).
pub(crate) fn dress(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(130_000 + seed);
    for node in nodes {
        let paint = |rng: &mut Rng| {
            let color = |rng: &mut Rng| {
                let alpha = ["", "", "", "80", "33", "00"][rng.next() as usize % 6];
                json!(format!(
                    "{}{alpha}",
                    FILLS[rng.next() as usize % FILLS.len()]
                ))
            };
            let stops = json!([[0, color(rng)], [1, color(rng)]]);
            match rng.next() % 8 {
                0 | 1 => json!({"type":"linear","angle":rng.range(-90.0, 90.0),"stops":stops}),
                2 => json!({"type":"conic","stops":stops}),
                3 => json!({"type":"diamond","center":[0.3, 0.4],"stops":stops}),
                4 => json!({"type":"image","assetId":"half","fit":"contain"}),
                _ => color(rng),
            }
        };
        if node["stroke"].is_object() && rng.chance(0.5) {
            node["stroke"]["paint"] = paint(&mut rng);
            let first = node["stroke"]["color"][3].clone();
            node["stroke"]["color"] = json!([first, first, first, first]);
        }
        if node["radius"] != 0 && rng.chance(0.5) {
            node["cornerSmoothing"] = json!(0.6);
        }
        if node["kind"] != "text" {
            continue;
        }
        if rng.chance(0.6) {
            node["fill"] = paint(&mut rng);
        }
        if rng.chance(0.1) {
            node["fill"] = json!("transparent");
        }
        if rng.chance(0.6) {
            let align = ["outside", "outside", "center", "inside"][rng.next() as usize % 4];
            let width = [0.5, 1.0, 2.0, 6.0][rng.next() as usize % 4];
            node["textStroke"] = json!({"paint":paint(&mut rng),"width":width,"align":align});
        }
        if rng.chance(0.5) {
            let shadow = |rng: &mut Rng| {
                let pick = |rng: &mut Rng, from: &[f64]| from[rng.next() as usize % from.len()];
                let color = ["#000000", "#d6245680", "#17324d33"][rng.next() as usize % 3];
                json!({"x":pick(rng, &[0.0, 2.0, -5.0]),"y":pick(rng, &[0.0, 3.0, 40.0]),
                    "blur":pick(rng, &[0.0, 0.0, 2.0, 8.0, 60.0]),"color":color})
            };
            let count = 1 + rng.next() % 3;
            let shadows: Vec<_> = (0..count).map(|_| shadow(&mut rng)).collect();
            node["textShadow"] = json!(shadows);
        }
        if rng.chance(0.2) {
            node["opacity"] = json!(rng.range(0.05, 0.95));
        }
    }
}

/// Underlines of every look for most texts, with features and axes for some (Task 65, P6).
fn underline(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(170_000 + seed);
    for node in nodes.iter_mut().filter(|node| node["kind"] == "text") {
        if rng.chance(0.3) {
            node["fontVariations"] = json!({"wdth": rng.range(62.5, 100.0) as f32});
        }
        if rng.chance(0.3) {
            node["fontFeatures"] = json!({"smcp": 1, "liga": rng.next() % 2});
        }
        if rng.chance(0.2) {
            continue;
        }
        let size = node["fontSize"].as_f64().unwrap();
        let line = ["underline", "underline", "line-through"][rng.next() as usize % 3];
        let thickness = [0.5, 1.0, 2.0, 5.0, 14.0][rng.next() as usize % 5];
        let mut look = json!({"line": line, "offset": size * rng.range(-0.4, 0.6),
            "thickness": thickness});
        if let Some(style) = ["double", "dotted", "dashed", "wavy"].get(rng.next() as usize % 5) {
            look["style"] = json!(style);
        }
        if rng.chance(0.6) {
            let alpha = ["", "80", "33", "00"][rng.next() as usize % 4];
            let own = FILLS[rng.next() as usize % FILLS.len()];
            look["color"] = json!(format!("{own}{alpha}"));
        }
        node["decoration"] = look;
        if rng.chance(0.5) {
            let from = size * rng.range(0.0, 2.0);
            node["lines"][0]["gaps"] = json!([[0, from / 2.0], [from, from + size]]);
        }
        if rng.chance(0.1) {
            node["fill"] = json!("transparent");
        }
        if rng.chance(0.3) {
            node["opacity"] = json!(rng.range(0.05, 0.95));
        }
    }
}

/// Long dash patterns with every cap for half of the strokes, and paints, patterns and shadows for most
/// vectors (Task 65, P5).
pub(crate) fn line(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(210_000 + seed);
    let pick = |rng: &mut Rng, from: &[f64]| from[rng.next() as usize % from.len()];
    let dashes = |rng: &mut Rng, stroke: &mut Value, unit: f64| {
        let count = 2 * (1 + rng.next() as usize % 4);
        let lengths = (0..count).map(|_| unit * pick(rng, &[0.1, 1.0, 2.0, 4.0, 9.0]));
        let lengths: Vec<f64> = lengths.collect();
        stroke["dashOffset"] = json!(unit * pick(rng, &[0.0, 0.0, 2.5, -40.0]));
        stroke["cap"] = json!(["butt", "round", "square"][rng.next() as usize % 3]);
        lengths
    };
    for node in nodes {
        if node["stroke"].is_object() && rng.chance(0.6) {
            let stroke = &mut node["stroke"];
            let (color, width) = (stroke["color"][3].clone(), stroke["width"][2].clone());
            stroke["color"] = json!([color, color, color, color]);
            stroke["width"] = json!([width, width, width, width]);
            let lengths = dashes(&mut rng, stroke, 2.0);
            stroke["dash"] = json!(lengths[..2]);
            if lengths.len() > 2 {
                stroke["dashes"] = json!(lengths);
            }
        }
        if node["radius"] != 0 && rng.chance(0.5) {
            node["cornerSmoothing"] = json!(0.6);
        }
        if node["kind"] != "vector" {
            continue;
        }
        let vector = &mut node["vector"];
        let unit = vector["viewBox"][2].as_f64().unwrap() / 24.0;
        if rng.chance(0.4) {
            vector["stroke"] = json!({"color":"#17324d","width":2.0 * unit,"join":"miter",
                "miterLimit":pick(&mut rng, &[1.0, 4.0, 20.0])});
        }
        if vector["stroke"].is_object() {
            if rng.chance(0.6) {
                let first = FILLS[rng.next() as usize % FILLS.len()];
                let alpha = ["", "", "80", "00"][rng.next() as usize % 4];
                let stops = json!([[0, format!("{first}{alpha}")], [1, "#d62456"]]);
                vector["stroke"]["color"] = match rng.next() % 4 {
                    0 => json!({"type":"diamond","stops":stops}),
                    1 => json!({"type":"image","assetId":"half","fit":"contain"}),
                    _ => json!({"type":"linear","angle":40,"stops":stops}),
                };
            }
            if rng.chance(0.4) {
                let lengths = dashes(&mut rng, &mut vector["stroke"], unit);
                vector["stroke"]["dash"] = json!(lengths);
            }
        }
        if rng.chance(0.6) {
            let shadow = |rng: &mut Rng| {
                let color = ["#000000", "#d6245680", "#17324d33"][rng.next() as usize % 3];
                json!({"x":pick(rng, &[0.0, 2.0, -5.0]),"y":pick(rng, &[0.0, 3.0, 40.0]),
                    "blur":pick(rng, &[0.0, 0.0, 2.0, 8.0, 60.0]),"color":color})
            };
            let count = 1 + rng.next() % 4;
            let shadows: Vec<_> = (0..count).map(|_| shadow(&mut rng)).collect();
            vector["shadow"] = json!(shadows);
        }
    }
}

/// Whether a pixel is off by more than 8, in a design drawn whole and in a strip of it.
#[test]
fn random_designs_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), |_, _| {}, true);
}

#[test]
fn random_designs_with_every_paint_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), repaint, true);
}

#[test]
fn random_designs_with_smoothed_corners_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), smooth, true);
}

#[test]
fn random_designs_with_dressed_texts_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), dress, true);
}

#[test]
fn random_designs_with_underlines_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), underline, true);
}

/// Gives some of the nodes, their fills and their shadows blend modes, and boxes several fills.
pub(crate) fn mix(nodes: &mut [Value], seed: u64) {
    const MODES: [&str; 16] = [
        "multiply",
        "screen",
        "overlay",
        "darken",
        "lighten",
        "color-dodge",
        "color-burn",
        "hard-light",
        "soft-light",
        "difference",
        "exclusion",
        "hue",
        "saturation",
        "color",
        "luminosity",
        "plus-lighter",
    ];
    let mut rng = Rng::new(30_000 + seed);
    // Some have only a few: most of a design is then drawn as without any.
    let often = [0.03, 0.12, 0.3][rng.next() as usize % 3];
    let mode = |rng: &mut Rng| MODES[rng.next() as usize % MODES.len()];
    for node in nodes.iter_mut() {
        if rng.chance(often) {
            node["blendMode"] = json!(mode(&mut rng));
        }
        let vector = node["kind"] == "vector";
        if node["kind"] != "text" && rng.chance(often) {
            let count = 1 + rng.next() % 3;
            let extra = (0..count).map(|_| {
                let color = FILLS[rng.next() as usize % FILLS.len()];
                let alpha = ["", "", "80", "33"][rng.next() as usize % 4];
                let color = json!(format!("{color}{alpha}"));
                let blend = if rng.chance(0.7) { mode(&mut rng) } else { "normal" };
                match rng.next() % 4 {
                    0 => json!({"type":"image","assetId":"half","fit":"tile","scale":3,
                        "opacity":0.6,"blendMode":blend}),
                    1 => json!({"type":"diamond","stops":[[0,color],[1,"#20c0a0"]],"blendMode":blend}),
                    _ => json!({"type":"solid","color":color,"blendMode":blend}),
                }
            });
            let extra = json!(extra.collect::<Vec<_>>());
            if vector {
                node["vector"]["extraFills"] = extra;
            } else {
                node["extraFills"] = extra;
            }
        }
        let (own, of) = match node["kind"].as_str() {
            Some("text") => ("textShadow", Some(node)),
            Some("vector") => ("vector", node.get_mut("vector")),
            _ => ("shadow", Some(node)),
        };
        let key = if own == "vector" { "shadow" } else { own };
        let shadows = of.and_then(|of| of.get_mut(key)?.as_array_mut());
        for shadow in shadows.into_iter().flatten() {
            if rng.chance(often) {
                shadow["blendMode"] = json!(mode(&mut rng));
            }
            if own == "shadow" && shadow["inset"] != true && rng.chance(often) {
                shadow["showBehind"] = json!(true);
            }
        }
    }
}

#[test]
fn random_designs_with_blend_modes_look_the_same_whole_and_in_parts() {
    let change = |nodes: &mut [Value], seed: u64| {
        if seed.is_multiple_of(2) {
            dress(nodes, seed);
        }
        if seed.is_multiple_of(3) {
            line(nodes, seed);
        }
        mix(nodes, seed);
    };
    look_the_same(&seeds(), change, false);
}

#[test]
fn random_designs_with_dashes_and_shadowed_vectors_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), line, true);
}

/// Gives some of the nodes paints and effects that are made textures (Task 65, P10). What patterns
/// repeat is the first box that is not one of those around them, wherever it is.
pub(crate) fn roughen(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(110_000 + seed);
    let parents: Vec<Option<String>> = (nodes.iter())
        .map(|n| n["parentId"].as_str().map(str::to_owned))
        .collect();
    let index = |id: &str| nodes.iter().position(|n| n["id"] == id);
    let around: Vec<Vec<usize>> = (0..nodes.len())
        .map(|i| {
            let parent = |i: &usize| index(parents[*i].as_deref()?);
            std::iter::successors(Some(i), parent).collect()
        })
        .collect();
    let ids: Vec<Value> = nodes.iter().map(|n| n["id"].clone()).collect();
    for i in 0..nodes.len() {
        if rng.chance(0.2) {
            let color = json!(FILLS[rng.next() as usize % FILLS.len()]);
            // Of nodes before it that are not around it: no two need each other then.
            let other = rng.next() as usize % (i + 1);
            let free = !around[i].contains(&other) && !around[other].contains(&i);
            let paint = match rng.next() % 4 {
                0 => json!({"type":"noise","size":rng.range(0.5, 30.0),"density":0.4,
                    "colors":[color, "#ffffff80"]}),
                1 => json!({"type":"mesh","points":[[0, 0, color], [1, 0.3, "#1d4ed8"],
                    [0.4, 1, "#ffcc0040"]]}),
                _ if free => json!({"type":"pattern","nodeId":ids[other],"opacity":0.7,
                    "scale":rng.range(0.1, 1.0),"gap":rng.range(0.0, 8.0),"offset":"row"}),
                _ => json!({"type":"noise"}),
            };
            let n = &mut nodes[i];
            match n["kind"].as_str() {
                Some("text") => n["fill"] = paint,
                Some("vector") => n["vector"]["fill"] = paint,
                _ => n["extraFills"] = json!([paint]),
            }
        }
        if rng.chance(0.1) {
            let size = rng.range(1.0, 12.0);
            let effect = match rng.next() % 3 {
                0 => json!({"type":"texture","size":size,"radius":rng.range(1.0, 20.0)}),
                1 => json!({"type":"halftone","size":size,"colors":["#13182a", "#ffffff80"]}),
                _ => json!({"type":"dither","size":size}),
            };
            nodes[i]["effects"] = json!([effect]);
        }
    }
}

/// Gives some of the nodes a mask and makes some a mask for those after them.
pub(crate) fn mask_some(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(70_000 + seed);
    let often = [0.05, 0.15, 0.3][rng.next() as usize % 3];
    for node in nodes.iter_mut() {
        if rng.chance(often) {
            let kind = ["alpha", "alpha", "luminance"][rng.next() as usize % 3];
            node["isMask"] = json!(kind);
        }
        if rng.chance(often) {
            let color = |rng: &mut Rng| {
                let alpha = ["", "", "00", "80", "33"][rng.next() as usize % 5];
                format!("{}{alpha}", FILLS[rng.next() as usize % FILLS.len()])
            };
            let stops = json!([
                [0, color(&mut rng)],
                [0.6, color(&mut rng)],
                [1, color(&mut rng)]
            ]);
            node["mask"] = match rng.next() % 6 {
                0 => json!(color(&mut rng)),
                1 => json!({"type":"image","assetId":"half","fit":"tile","scale":3}),
                2 => json!({"type":"diamond","stops":stops}),
                3 => json!({"type":"radial","stops":stops}),
                _ => json!({"type":"linear","angle":90.0 * (rng.next() % 4) as f64,"stops":stops}),
            };
        }
    }
}

/// Gives some of the boxes glass or a blur behind them that grows, and some layers one of their own
/// (Task 65, P11).
pub(crate) fn glaze(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(130_000 + seed);
    for n in nodes.iter_mut() {
        let boxed = n["kind"] != "text" && n["kind"] != "vector";
        let ends = [rng.range(0.0, 20.0), rng.range(0.0, 20.0)];
        let angle = 45.0 * (rng.next() % 8) as f64;
        let effect = match rng.next() % 12 {
            0 | 1 if boxed => json!({"type":"glass"}),
            2 if boxed => json!({"type":"glass","radius":0,"depth":rng.range(0.0, 60.0),
                "dispersion":1,"splay":1,"lightAngle":angle}),
            3 | 4 if boxed => json!({"type":"backdrop-blur","radius":ends,"angle":angle}),
            5 => json!({"type":"blur","radius":ends,"angle":angle}),
            6 => {
                n["effects"] = json!([{"type":"texture","size":4,"radius":3},
                    {"type":"blur","radius":[0, ends[1]],"angle":angle}]);
                continue;
            }
            _ => continue,
        };
        n["effects"] = json!([effect]);
        if boxed && rng.chance(0.6) {
            n["fill"] = json!("#ffffff33");
        }
    }
}

#[test]
fn random_designs_with_glass_and_growing_blurs_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), glaze, false);
}

/// On the board they are drawn without layers where that looks the same, like everything else.
#[test]
fn random_designs_with_made_textures_look_the_same_whole_and_in_parts() {
    look_the_same(&seeds(), roughen, false);
}

#[test]
fn random_designs_with_masks_look_the_same_whole_and_in_parts() {
    let change = |nodes: &mut [Value], seed: u64| {
        if seed.is_multiple_of(2) {
            dress(nodes, seed);
        }
        mask_some(nodes, seed);
        if seed.is_multiple_of(3) {
            mix(nodes, seed);
        }
    };
    look_the_same(&seeds(), change, false);
}

/// Turns and mirrors some of the nodes, and has some frames painted several times (Task 65, P8).
pub(crate) fn turn_some(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(250_000 + seed);
    let often = [0.04, 0.12, 0.35][rng.next() as usize % 3];
    let mut copied = 0;
    for node in nodes.iter_mut().filter(|node| !node["parentId"].is_null()) {
        if rng.chance(often) {
            let angle = match rng.next() % 8 {
                0 | 1 => [90.0, 180.0, 270.0, -90.0][rng.next() as usize % 4],
                2 => [45.0, 0.2, -1.0, 89.5][rng.next() as usize % 4],
                _ => rng.range(-180.0, 180.0),
            };
            node["rotate"] = json!(angle);
        }
        if rng.chance(often) {
            node["flip"] = json!(["x", "y", "xy"][rng.next() as usize % 3]);
        }
        if copied < 3 && node["kind"] == "frame" && rng.chance(0.4 * often) {
            copied += 1;
            let count = 2 + rng.next() % 4;
            let side = |rng: &mut Rng, of: &str| {
                rng.range(-1.2, 1.2) * node["bounds"][of].as_f64().unwrap()
            };
            let offset = [side(&mut rng, "width"), side(&mut rng, "height")];
            node["repeat"] = match rng.next() % 3 {
                0 => json!({"type":"linear","count":count,"offset":offset}),
                1 => json!({"type":"radial","count":count,"center":[rng.range(-0.5, 1.5), 1]}),
                _ => json!({"type":"radial","count":count,"angle":rng.range(-60.0, 60.0)}),
            };
        }
    }
}

/// Joins the parts of many vectors to one shape, tapers strokes, and puts texts of one line on a curve.
fn bend(nodes: &mut [Value], seed: u64) {
    let mut rng = Rng::new(450_000 + seed);
    let pick = |rng: &mut Rng, from: &[f64]| from[rng.next() as usize % from.len()];
    for node in nodes {
        if node["kind"] == "text" && rng.chance(0.6) {
            let side = |key: &str| node["bounds"][key].as_f64().unwrap();
            // Some go far out of their box.
            let far = pick(&mut rng, &[1.0, 1.0, 3.0]);
            let (w, h) = (far * side("width"), far * side("height"));
            let (path, [x0, y0, x1, y1]) = match rng.next() % 4 {
                0 => (
                    format!("M0 {h}Q{} {} {w} {h}", w / 2.0, -h),
                    [0.0, 0.0, w, h],
                ),
                1 => (format!("M0 0V{h}H{w}"), [0.0, 0.0, w, h]),
                2 => (format!("M{w} {h}L0 0"), [0.0, 0.0, w, h]),
                _ => (format!("M0 {}h{w}", h / 2.0), [0.0, h / 2.0, w, h / 2.0]),
            };
            let bounds = json!({"x":x0,"y":y0,"width":x1 - x0,"height":y1 - y0});
            let offset = w * pick(&mut rng, &[0.0, 0.0, 0.3, -0.2]);
            node["textPath"] = json!({"path":path,"offset":offset,"bounds":bounds});
            node["lines"] = json!(node["lines"]
                .as_array()
                .unwrap()
                .first()
                .into_iter()
                .collect::<Vec<_>>());
            node.as_object_mut().unwrap().remove("decoration");
        }
        if node["kind"] != "vector" {
            continue;
        }
        let vector = &mut node["vector"];
        let [x, y, w, h] = [0, 1, 2, 3].map(|i| vector["viewBox"][i].as_f64().unwrap());
        let stroked = vector["stroke"].is_object();
        if stroked && rng.chance(0.5) {
            let stroke = vector["stroke"].as_object_mut().unwrap();
            stroke.remove("dash");
            stroke.insert(
                "cap".into(),
                json!(["butt", "round", "square"][rng.next() as usize % 3]),
            );
            stroke.insert(
                "join".into(),
                json!(["miter", "round", "bevel"][rng.next() as usize % 3]),
            );
            stroke.insert(
                "taper".into(),
                json!([
                    pick(&mut rng, &[1.0, 0.4]),
                    pick(&mut rng, &[0.0, 0.2, 1.0])
                ]),
            );
        } else if rng.chance(0.6) {
            let vector = vector.as_object_mut().unwrap();
            let fill = vector
                .remove("stroke")
                .map(|stroke| stroke["color"].clone());
            if let (false, Some(fill)) = (vector.contains_key("fill"), fill) {
                vector.insert("fill".into(), fill);
            }
            let shape = |rng: &mut Rng| {
                let (a, b) = (x + w * rng.range(-0.1, 0.5), y + h * rng.range(-0.1, 0.5));
                let r = w * rng.range(0.1, 0.4);
                match rng.next() % 3 {
                    0 => format!("M{a} {b}h{}v{}h{}z", w / 2.0, h / 2.0, -w / 2.0),
                    1 => format!("M{a} {b}v{}h{}v{}z", h / 2.0, w / 2.0, -h / 2.0),
                    _ => format!(
                        "M{a} {}a{r} {r} 0 1 0 {} 0a{r} {r} 0 1 0 {} 0z",
                        b + r,
                        2.0 * r,
                        -2.0 * r
                    ),
                }
            };
            let count = 1 + rng.next() as usize % 3;
            let more: Vec<_> = (0..count).map(|_| json!({"d":shape(&mut rng)})).collect();
            let parts = vector["parts"].as_array_mut().unwrap();
            parts.extend(more);
            for (i, part) in parts.iter_mut().enumerate() {
                let rule = part.get("fillRule").cloned();
                *part = json!({"d":part["d"]});
                if let Some(rule) = rule {
                    part["fillRule"] = rule;
                }
                if i > 0 {
                    let op = ["union", "subtract", "intersect", "exclude"][rng.next() as usize % 4];
                    part["op"] = json!(op);
                }
            }
        }
    }
}

#[test]
fn random_designs_with_turned_nodes_look_the_same_whole_and_in_parts() {
    let change = |nodes: &mut [Value], seed: u64| {
        if seed.is_multiple_of(2) {
            dress(nodes, seed);
        }
        if seed.is_multiple_of(3) {
            line(nodes, seed);
        }
        turn_some(nodes, seed);
    };
    look_the_same(&seeds(), change, false);
}

#[test]
fn random_designs_with_joined_shapes_and_curved_texts_look_the_same_whole_and_in_parts() {
    let change = |nodes: &mut [Value], seed: u64| {
        if seed.is_multiple_of(2) {
            underline(nodes, seed);
            dress(nodes, seed);
            line(nodes, seed);
        }
        bend(nodes, seed);
        if seed.is_multiple_of(3) {
            mix(nodes, seed);
        }
    };
    look_the_same(&seeds(), change, false);
}

/// Masks over made textures, patterns of masked things, shadows of vectors in both, and what blends
/// with any of them.
#[test]
fn random_designs_with_every_look_there_is_look_the_same_whole_and_in_parts() {
    let change = |nodes: &mut [Value], seed: u64| {
        if seed.is_multiple_of(2) {
            dress(nodes, seed);
        }
        line(nodes, seed);
        roughen(nodes, seed);
        glaze(nodes, seed);
        bend(nodes, seed);
        mask_some(nodes, seed);
        if seed.is_multiple_of(3) {
            mix(nodes, seed);
        }
        if !seed.is_multiple_of(5) {
            turn_some(nodes, seed);
        }
    };
    look_the_same(&seeds(), change, false);
}

/// `gentle`: nothing in the designs makes more of a difference below it, as some blend modes do.
fn look_the_same(seeds: &[u64], change: fn(&mut [Value], u64), gentle: bool) {
    let mut resources = resources();
    let show = std::env::var_os("SHOW").is_some();
    let (mut far, mut worst, mut strips, mut coarse) = (0, 0, 0, 0);
    let (mut before, mut after) = (0, 0);
    let mut lines = (0, 0);
    for &seed in seeds {
        let number = match seed >= ICONS {
            true => seed - (ICONS - WIDE),
            false => seed,
        };
        let mut rng = Rng::new(50_000 + number);
        let scale = 0.06 * (16.0_f64 / 0.06).powf(rng.range(0.0, 1.0));
        let icons = match seed >= ICONS {
            true => crate::vector::tests::icons(),
            false => Vec::new(),
        };
        let wide = (WIDE..ICONS).contains(&seed) || seed >= WIDE_ICONS;
        let mut nodes = design(&mut rng, scale, seed >= TIGHT, wide, icons);
        change(&mut nodes, seed);
        if seed >= SOFT {
            soften(&mut rng, &mut nodes, scale);
        }
        let bounds = nodes[rng.next() as usize % nodes.len()]["bounds"].clone();
        let mut all = vec![node(
            "ground",
            None,
            "rectangle",
            [-9000.0, -9000.0, 19000.0, 19000.0],
            json!({"fill": "#b8c4d0"}),
        )];
        all.extend(nodes);
        let scene = scene(all, 400.0, 300.0);
        let prepared = Prepared::for_board(&scene);
        // Every third one is seen before there was time for its pictures.
        if seed % 3 != 0 {
            prepared.make(
                &scene.nodes,
                &mut resources,
                &mut CpuShelf,
                None,
                &mut || true,
            );
        }
        // A corner of one of the nodes near the middle.
        let side = |rng: &mut Rng, at: &str, size: &str| {
            let end = if rng.chance(0.5) {
                bounds[size].as_f64().unwrap()
            } else {
                0.0
            };
            bounds[at].as_f64().unwrap() + end
        };
        let corner = (side(&mut rng, "x", "width"), side(&mut rng, "y", "height"));
        let middle = (rng.range(60.0, 200.0), rng.range(40.0, 160.0));
        let camera = Affine::translate((middle.0 - corner.0 * scale, middle.1 - corner.1 * scale))
            * Affine::scale(scale);
        let look = Look {
            scene: &scene,
            prepared: &prepared,
            camera,
            options: as_the_board(scale),
        };
        look.check_nesting(&mut resources);
        let whole = [0, 0, SIZE.0, SIZE.1];
        let (_, exact) = look.draw(false, whole, &mut resources);
        let (direct, now) = look.draw(true, whole, &mut resources);
        // With the filter for every shadow, thin ones are other lines.
        let (layered, filtered) = look.draw_with(look.options, whole, &mut resources);
        for far in apart(&filtered, &now) {
            lines = (lines.0.max(far), lines.1 + usize::from(far > 8));
        }
        before += layered.layers;
        after += direct.layers;
        let most = apart(&exact, &now).max().unwrap();
        let over = apart(&exact, &now).filter(|far| *far > 8).count();
        // A strip as it comes into view.
        let strip = match seed % 2 {
            0 => [64 + 4 * (seed % 30) as u16, 0, 64, SIZE.1],
            _ => [0, 32 + 4 * (seed % 20) as u16, SIZE.0, 64],
        };
        let part = |pixels: &[u8]| -> Vec<u8> {
            let [x, y, w, h] = strip.map(usize::from);
            let rows = pixels.chunks(usize::from(SIZE.0) * 4).skip(y).take(h);
            rows.flat_map(|row| row[x * 4..(x + w) * 4].to_vec())
                .collect()
        };
        let (_, alone) = look.draw(true, strip, &mut resources);
        let (_, alone_before) = look.draw(false, strip, &mut resources);
        // What strips of the layered drawing are off by: filters blur on a coarse grid.
        let allowed = apart(&part(&exact), &alone_before).max().unwrap();
        let panned = apart(&part(&now), &alone).max().unwrap();
        if show && (over > 0 || panned > allowed.max(1)) {
            println!(
                "seed {seed}, scale {scale:.3}: {most} of 255, {over} over 8, strip {panned} \
                 (before {allowed}); layers {} -> {}",
                layered.layers, direct.layers
            );
        }
        far += over;
        worst = worst.max(most);
        coarse = coarse.max(allowed);
        strips = strips.max(panned.saturating_sub(allowed.max(1)));
    }
    println!(
        "{} designs: {worst} of 255 at most, {far} pixels over 8, strips {strips} further than \
         layered ones ({coarse}); layers {before} -> {after}; thin shadows {} of 255, {} pixels over 8",
        seeds.len(),
        lines.0,
        lines.1
    );
    assert_close(far, worst);
    // What the rule for them allows, in few places.
    let pixels = seeds.len() * usize::from(SIZE.0) * usize::from(SIZE.1);
    assert!(lines.0 <= 50 && lines.1 * 10_000 < pixels, "{lines:?}");
    // The filter is off at the ends of a strip, and the whole is off by its rounding.
    assert!(strips <= 2, "{strips}");
    assert!(!gentle || coarse + strips <= 10, "{coarse} + {strips}");
}
