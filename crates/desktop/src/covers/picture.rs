//! Draws a project's cover: up to three frames of its first page side by side, computed by
//! the engine and drawn by the CPU renderer. All of it is synchronous work for a blocking
//! thread; between its steps the backend fetches what a [`Sketch`] asks for.
use super::{Cover, Picture, SCALE, SIZE};
use crate::{
    board::{Document, FrameSpec, Loader, Resource},
    source::Design,
};
use fagent_engine_wasm::{Model, View};
use fagent_paint_core::DecodedImage;
use fagent_paint_vello::{
    encode_prepared, pixmap_source,
    vello_common::{
        kurbo::{Affine, Rect, RoundedRect, Shape, Stroke, Vec2},
        peniko::{Color, ImageAlphaType},
    },
    Corners, CpuShelf, PaintScene, Prepared, Resources,
};
use fagent_storage::StorageError;
use serde::{de::IgnoredAny, Deserialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use vello_cpu::{Pixmap, RenderContext};

/// Frames on one cover.
const FRAMES: usize = 3;
/// A larger snapshot of another server is not parsed for a cover: that takes several times as
/// much memory. In local mode node memory has the project anyway.
const MAX_SNAPSHOT: usize = 48 * 1024 * 1024;
/// Time the frames of one cover may take to compute, unless a test says otherwise.
pub const MAX_COMPUTE: Duration = Duration::from_secs(5);
/// Decoded images one cover may hold; its frames are drawn without the ones over it.
const MAX_IMAGES: usize = 256 * 1024 * 1024;

pub enum Start {
    Sketch(Box<Sketch>),
    /// Nothing to draw: the project has no frames, or it is too large.
    Done(Cover),
}

pub enum Step {
    /// Fonts and images with their media type; answer each with [`Sketch::font`] or
    /// [`Sketch::image`] and go on.
    Fetch(Vec<(Resource, Option<String>)>),
    Ready,
    TooSlow,
}

/// A cover while its frames are computed.
pub struct Sketch {
    document: Document,
    frames: Vec<FrameSpec>,
    model: Model,
    loader: Loader,
    computed: Duration,
    max_compute: Duration,
    images: usize,
}

/// The page count of a snapshot, without keeping its nodes' properties.
#[derive(Deserialize)]
struct Outline {
    revision: u64,
    nodes: Vec<OutlineNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutlineNode {
    kind: String,
    parent_id: Option<IgnoredAny>,
}

impl Sketch {
    pub fn start(design: Design, max_compute: Duration) -> Result<Start, StorageError> {
        if let Design::Json(json) = &design {
            if json.len() > MAX_SNAPSHOT {
                return outline(json).map(Start::Done);
            }
        }
        let document = Document::read(design)?;
        // The page a new tab opens on.
        let page = document.pages.iter().find(|page| !page.frames.is_empty());
        let frames: Vec<FrameSpec> = page
            .map(|page| page.frames.iter().take(FRAMES).cloned().collect())
            .unwrap_or_default();
        if frames.is_empty() {
            return Ok(Start::Done(Cover {
                revision: document.revision,
                pages: document.pages.len(),
                picture: None,
                skipped: false,
            }));
        }
        let mut model = Model::new();
        model.load_view(Arc::clone(document.view()));
        let mut loader = Loader::default();
        loader.begin(&mut model, &frames);
        Ok(Start::Sketch(Box::new(Self {
            document,
            frames,
            model,
            loader,
            computed: Duration::ZERO,
            max_compute,
            images: 0,
        })))
    }

    pub fn advance(&mut self) -> Step {
        let started = Instant::now();
        let left = self.max_compute.saturating_sub(self.computed);
        self.loader.run(&mut self.model, started + left);
        self.computed += started.elapsed();
        if self.computed > self.max_compute {
            return Step::TooSlow;
        }
        let wanted = self.loader.take_requests();
        if wanted.is_empty() {
            return Step::Ready;
        }
        let media = |resource: &Resource| self.document.media_type(resource.source());
        Step::Fetch(
            wanted
                .into_iter()
                .map(|resource| (resource.clone(), media(&resource).map(str::to_owned)))
                .collect(),
        )
    }

    pub fn font(&mut self, font: Resource, bytes: Option<&[u8]>) {
        self.loader.font(&mut self.model, font, bytes);
    }

    pub fn image(&mut self, resource: Resource, image: Option<DecodedImage>) {
        let image = image.filter(|image| self.images + image.rgba.len() <= MAX_IMAGES);
        let source = image.and_then(|image| {
            self.images += image.rgba.len();
            pixmap_source(image.rgba, image.width, image.height).ok()
        });
        self.loader.image(&self.model, resource, source);
    }

    /// The cover of a project that takes too long.
    pub fn skip(&self) -> Cover {
        Cover {
            revision: self.document.revision,
            pages: self.document.pages.len(),
            picture: None,
            skipped: true,
        }
    }

    pub fn finish(mut self) -> Cover {
        // Separate from the scenes it draws, which stay in the model.
        let mut paint = std::mem::take(&mut self.model.paint);
        // A frame with an error has no scene: the others are shown.
        let shown: Vec<_> = self
            .frames
            .iter()
            .filter_map(|frame| self.model.frame(&frame.id))
            .collect();
        let sizes: Vec<[f64; 2]> = shown
            .iter()
            .map(|frame| [frame.summary.width, frame.summary.height])
            .collect();
        let mut canvas = Canvas::new();
        for place in arrange(&sizes) {
            let frame = shown[place.index];
            canvas.frame(&frame.scene, &frame.prepared, &mut paint, &place);
        }
        Cover {
            picture: (!shown.is_empty()).then(|| canvas.finish()),
            skipped: false,
            ..self.skip()
        }
    }
}

fn outline(json: &str) -> Result<Cover, StorageError> {
    let outline: Outline = serde_json::from_str(json)?;
    let is_page = |node: &&OutlineNode| node.kind == "page" && node.parent_id.is_none();
    Ok(Cover {
        revision: outline.revision,
        pages: outline.nodes.iter().filter(is_page).count(),
        picture: None,
        skipped: true,
    })
}

/// Where a frame goes on the cover, in points.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    /// Which frame.
    index: usize,
    at: Rect,
    /// Points per scene pixel; what is below `at` is cut off.
    scale: f64,
}

/// The tallest frame shown, and the ones beside it when there are three.
const TALL: f64 = 169.0;
const BESIDE: f64 = 151.5 / TALL;
const GAP: f64 = 14.5;
/// Room left of the first and right of the last frame.
const SIDE: f64 = 16.0;
/// A row of three shorter than this overlaps instead, the first frame in front.
const SHORT: f64 = 100.0;
/// The widest frame of one, two and three.
const WIDE: [f64; FRAMES] = [272.0, 240.0, 196.0];
/// Height by width of the part shown of a long page: about a phone screen.
const LONG: f64 = 2.17;

/// Places frames of `sizes` in the order to draw them.
fn arrange(sizes: &[[f64; 2]]) -> Vec<Place> {
    let [width, height] = SIZE.map(f64::from);
    let Some(wide) = sizes.len().checked_sub(1).and_then(|last| WIDE.get(last)) else {
        return Vec::new();
    };
    // The size of a frame, at most `tall` high; small frames are not blown up.
    let fit = |[w, h]: [f64; 2], tall: f64| {
        let shown = h.min(w * LONG);
        let scale = (tall / shown).min(wide / w).min(1.0);
        (w * scale, shown * scale, scale)
    };
    let three = sizes.len() == FRAMES;
    let place = |index: usize, x: f64, (w, h, scale): (f64, f64, f64)| Place {
        index,
        at: Rect::new(x, (height - h) / 2.0, x + w, (height + h) / 2.0),
        scale,
    };
    let tall = |index: usize| {
        if three && index != 1 {
            TALL * BESIDE
        } else {
            TALL
        }
    };
    let row: Vec<_> = (0..sizes.len()).map(|i| fit(sizes[i], tall(i))).collect();
    let gaps = GAP * (sizes.len() - 1) as f64;
    let total: f64 = row.iter().map(|(w, _, _)| w).sum();
    let shrink = ((width - 2.0 * SIDE - gaps) / total).min(1.0);
    let highest = row.iter().map(|(_, h, _)| *h).fold(0.0, f64::max);
    if three && shrink < 1.0 && highest * shrink < SHORT {
        let front = fit(sizes[0], TALL);
        let [left, right] = [1, 2].map(|index| fit(sizes[index], TALL * BESIDE));
        return vec![
            place(1, SIDE, left),
            place(2, width - SIDE - right.0, right),
            place(0, (width - front.0) / 2.0, front),
        ];
    }
    let mut x = (width - total * shrink - gaps) / 2.0;
    row.into_iter()
        .enumerate()
        .map(|(index, (w, h, scale))| {
            let (w, h, scale) = (w * shrink, h * shrink, scale * shrink);
            let placed = place(index, x, (w, h, scale));
            x += w + GAP;
            placed
        })
        .collect()
}

/// Corners of a frame whose own are smaller.
const RADIUS: f64 = 6.0;
const SHADOW: Color = Color::from_rgba8(0x1d, 0x2f, 0x45, 0x2b);
const SHADOW_DOWN: f64 = 5.0;
/// Half the shadow's blur of 11, over √2.
const SHADOW_SIGMA: f64 = 3.89;
const OUTLINE: Color = Color::from_rgba8(0x15, 0x23, 0x2a, 0x22);
const OUTLINE_WIDTH: f64 = 0.6;
/// Text below this many pixels is drawn as bars: it could not be read anyway.
const GREEK: f64 = 2.5;

struct Canvas {
    context: RenderContext,
    size: [u16; 2],
}

impl Canvas {
    fn new() -> Self {
        let size = SIZE.map(|side| (side * SCALE) as u16);
        Self {
            context: RenderContext::new(size[0], size[1]),
            size,
        }
    }

    /// One frame with its shadow, rounded and with a hairline.
    fn frame(
        &mut self,
        scene: &PaintScene,
        prepared: &Prepared,
        paint: &mut Resources,
        place: &Place,
    ) {
        // The frame's own corners, when they are rounder.
        let root = scene.nodes.iter().find(|node| node.parent_id.is_none());
        let own = root.map_or(0.0, |node| f64::from(node.radius.each()[0]));
        let smoothing = root.map_or(0.0, |node| node.corner_smoothing.into());
        let radius = (own * place.scale).max(RADIUS);
        let points = Affine::scale(f64::from(SCALE));
        let corners = Corners::new(place.at.size(), [radius; 4], smoothing);
        let shape = match corners.is_smooth() {
            true => corners.path(place.at),
            false => RoundedRect::from_rect(place.at, radius).to_path(0.05),
        };
        let context = &mut self.context;
        context.set_transform(points);
        context.set_paint(SHADOW);
        let shadow = place.at + Vec2::new(0.0, SHADOW_DOWN);
        context.fill_blurred_rounded_rect(&shadow, radius as f32, SHADOW_SIGMA as f32);
        context.push_clip_layer(&shape);
        context.set_paint(Color::WHITE);
        context.fill_rect(&place.at);
        let origin = points * place.at.origin();
        let view = View {
            scale: place.scale * f64::from(SCALE),
            tx: origin.x,
            ty: origin.y,
            width: f64::from(self.size[0]),
            height: f64::from(self.size[1]),
            greek_below_px: GREEK,
            ..View::default()
        };
        let (camera, options) = (view.camera(), view.options());
        let seen = Some((camera, &options));
        prepared.make(&scene.nodes, paint, &mut CpuShelf, seen, &mut || true);
        encode_prepared(context, scene, prepared, paint, camera, options);
        context.pop_layer();
        context.set_transform(points);
        context.reset_paint_transform();
        context.set_stroke(Stroke::new(OUTLINE_WIDTH));
        context.set_paint(OUTLINE);
        context.stroke_path(&shape);
    }

    fn finish(mut self) -> Picture {
        let [width, height] = self.size;
        self.context.flush();
        let mut pixels = Pixmap::new(width, height);
        self.context
            .render(&mut pixels, &mut vello_cpu::Resources::new());
        Picture {
            width: width.into(),
            height: height.into(),
            rgba: pixels.take_rgba8(ImageAlphaType::Alpha),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: [f64; 2] = [390.0, 844.0];
    const DESKTOP: [f64; 2] = [1440.0, 900.0];

    #[test]
    fn a_cover_has_the_blurs_of_its_frames() {
        use crate::tab::fixture::{node, snapshot};
        use serde_json::json;
        let cover = |effects: serde_json::Value| {
            let nodes = json!([
                node("home", None, "page", json!({})),
                node(
                    "one",
                    Some("home"),
                    "frame",
                    json!({"width":390,"height":700,"fill":"#ffffff"})
                ),
                node(
                    "one-0",
                    Some("one"),
                    "image",
                    json!({"width":390,"height":300,"assetId":"photo",
                    "fit":"cover"})
                ),
                node(
                    "one-1",
                    Some("one"),
                    "frame",
                    json!({"y":250,"width":390,"height":100,
                    "fill":"#ffffff10","effects":effects})
                ),
            ]);
            let design = Design::Json(snapshot("p", "P", 1, nodes));
            let Ok(Start::Sketch(mut sketch)) = Sketch::start(design, MAX_COMPUTE) else {
                panic!("there is a frame");
            };
            while let Step::Fetch(wanted) = sketch.advance() {
                for (resource, _) in wanted {
                    let blue = DecodedImage {
                        width: 1,
                        height: 1,
                        rgba: vec![0, 0, 255, 255],
                        reversed: [false; 2],
                    };
                    sketch.image(resource, Some(blue));
                }
            }
            sketch.finish().picture.unwrap()
        };
        let sharp = cover(json!([]));
        let soft = cover(json!([{"type":"backdrop-blur","radius":20}]));
        let row = |picture: &Picture, y: u32| {
            let at = (y * picture.width + picture.width / 2) as usize * 4;
            picture.rgba[at]
        };
        // Down through the bar the blue of the photo ends at once, or in many steps.
        let steps = |picture: &Picture| {
            let rows: Vec<u8> = (0..picture.height).map(|y| row(picture, y)).collect();
            let between = rows.iter().filter(|red| (40..220).contains(*red));
            between.count()
        };
        assert!(
            steps(&sharp) <= 3 && steps(&soft) > 8,
            "{} {}",
            steps(&sharp),
            steps(&soft)
        );
    }

    fn is_inside(places: &[Place]) -> bool {
        let [width, height] = SIZE.map(f64::from);
        let inner = Rect::new(SIDE - 0.01, 8.0, width - SIDE + 0.01, height - 8.0);
        places.iter().all(|place| inner.contains_rect(place.at))
    }

    #[test]
    fn three_phones_stand_in_a_row_with_the_middle_one_in_front() {
        let places = arrange(&[PHONE; 3]);
        assert!(is_inside(&places));
        let order: Vec<usize> = places.iter().map(|place| place.index).collect();
        assert_eq!(order, [0, 1, 2]);
        assert!(places[1].at.height() > places[0].at.height());
        for pair in places.windows(2) {
            assert!((pair[1].at.x0 - pair[0].at.x1 - GAP).abs() < 0.01);
        }
        let left = places[0].at.x0;
        let right = f64::from(SIZE[0]) - places[2].at.x1;
        assert!((left - right).abs() < 0.01, "{left} {right}");
    }

    #[test]
    fn wide_frames_shrink_to_a_row_of_two_and_overlap_as_three() {
        let two = arrange(&[DESKTOP; 2]);
        assert!(is_inside(&two) && two[0].at.x1 < two[1].at.x0);
        let three = arrange(&[DESKTOP; 3]);
        assert!(is_inside(&three));
        let front = three.last().unwrap();
        assert_eq!(front.index, 0, "the first frame is drawn last");
        assert!(front.at.width() > three[0].at.width());
        assert!(front.at.x0 < three[0].at.x1 && front.at.x1 > three[1].at.x0);
    }

    #[test]
    fn long_pages_are_cut_and_small_frames_keep_their_size() {
        let long = &arrange(&[[1440.0, 9000.0]])[0];
        assert!((long.at.height() - TALL).abs() < 0.01);
        assert!((long.at.width() / long.scale - 1440.0).abs() < 0.01);
        let small = &arrange(&[[60.0, 40.0]])[0];
        assert_eq!((small.at.size(), small.scale), ((60.0, 40.0).into(), 1.0));
        assert!(arrange(&[]).is_empty());
    }

    #[test]
    fn an_outline_counts_pages_only() {
        let json = r#"{"projectId":"p","revision":4,"nodes":[
            {"id":"a","parentId":null,"kind":"page","props":{"name":"A"}},
            {"id":"b","parentId":null,"kind":"page","props":{}},
            {"id":"c","parentId":"a","kind":"frame","props":{"width":10}}]}"#;
        let cover = outline(json).unwrap();
        assert_eq!((cover.revision, cover.pages, cover.skipped), (4, 2, true));
    }
}
