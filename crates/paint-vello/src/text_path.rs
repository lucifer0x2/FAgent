//! Text that runs along a path (`textPath`, Task 65, P9). As in SVG, each glyph, with the marks on it, is
//! turned about the middle of its baseline, which is on the path, and one whose middle is not on it is
//! not drawn.
//!
//! What comes out are outlines like those of a straight line, so fills, outlines, shadows and clips need
//! nothing of their own. They are kept like shaped lines: the same badge in many places is turned
//! once. Baselines are never moved to whole pixels, as [`crate::text::Placement`] does with others.
use crate::outlines::{Outline, Outlines};
use crate::resources::Font;
use crate::shaped::Run;
use crate::text;
use crate::typeface::Setting;
use fagent_layout::{SceneNode, TextPath};
use fagent_vector::{scan, Track};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};
use vello_common::kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};

/// A line along its path.
#[derive(Clone, Debug)]
pub(crate) struct Bent {
    /// Placed from the top left of the node's bounds.
    pub outlines: Arc<Outlines>,
    /// Around them; `None` when there are none.
    pub ink: Option<Rect>,
}

/// The path of a text, px from the top left of its bounds.
fn track(n: &SceneNode, path: &TextPath) -> Option<Track> {
    let corner = Vec2::new(n.bounds.x.into(), n.bounds.y.into());
    let at = Affine::translate(-corner) * path.place(&n.bounds)?;
    Track::new(&(at * scan(&path.path).ok()?.outline))
}

/// What decides about the line `text` along `path`, besides how it is set.
fn key(n: &SceneNode, path: &TextPath, text: &str, width: f32) -> u64 {
    let mut hasher = DefaultHasher::new();
    (text, &path.path).hash(&mut hasher);
    path.view_box.map(|v| v.map(f32::to_bits)).hash(&mut hasher);
    let size = path.view_box.map(|_| (n.bounds.width, n.bounds.height));
    let size = size.map(|(w, h)| (w.to_bits(), h.to_bits()));
    (size, path.offset.to_bits(), width.to_bits()).hash(&mut hasher);
    hasher.finish()
}

/// The glyphs of `run`, the line `text` of `n`, along the path of that; the lines around them when
/// `width` is not 0. `None` for a text without a path.
pub(crate) fn bent(
    n: &SceneNode,
    text: &str,
    run: &Run,
    font: &mut Font,
    set: Setting,
    width: f32,
) -> Option<Bent> {
    let path = n.text_path.as_deref()?;
    let key = (set, key(n, path, text, width));
    if let Some(known) = font.known_bent(&key) {
        return Some(known);
    }
    let outlines = turned(n, path, text, run, font, set, width);
    let scale = font.size(set).map_or(0.0, |size| size.scale);
    let boxes = outlines.iter().flatten().map(|outline| {
        let b = outline.path.bounding_box();
        let (x, y) = (f64::from(outline.x), f64::from(outline.y));
        Rect::new(
            x + b.x0 * scale,
            y - b.y1 * scale,
            x + b.x1 * scale,
            y - b.y0 * scale,
        )
    });
    let ink = boxes.reduce(|a, b| a.union(b));
    let bent = Bent {
        outlines: Arc::new(Outlines::new(outlines.unwrap_or_default())),
        ink,
    };
    font.keep_bent(key, bent.clone());
    Some(bent)
}

fn turned(
    n: &SceneNode,
    path: &TextPath,
    text: &str,
    run: &Run,
    font: &mut Font,
    set: Setting,
    width: f32,
) -> Option<Vec<Outline>> {
    let track = track(n, path)?;
    let middles = font.middles(text, set)?;
    let straight = match width > 0.0 {
        true => font.stroked(run, set, width)?,
        false => font.outlines(run, set).clone(),
    };
    // Only glyphs with ink have an outline.
    let glyphs = run.glyphs.iter().zip(middles);
    let inked = glyphs.filter(|(glyph, _)| font.outline(glyph.id, set).is_some());
    let inked: Vec<f64> = inked.map(|(_, middle)| middle).collect();
    let turn = |(outline, middle): (&Outline, f64)| {
        let (place, way) = track.at(f64::from(path.offset) + middle)?;
        let from = Vec2::new(f64::from(outline.x) - middle, outline.y.into());
        let at: Point = place + way * from.x + way.turn_90() * from.y;
        Some(Outline {
            // Font units are y-up.
            path: Arc::new(Affine::rotate(-way.atan2()) * &*outline.path),
            x: at.x as f32,
            y: at.y as f32,
        })
    };
    Some(straight.iter().zip(inked).filter_map(turn).collect())
}

/// Where glyphs of a font of its size may be, scene px. `None` for a text without a path.
pub(crate) fn around(n: &SceneNode) -> Option<Rect> {
    let path = n.text_path.as_deref()?;
    let b = &path.bounds;
    let corner = (
        f64::from(n.bounds.x) + f64::from(b.x),
        f64::from(n.bounds.y) + f64::from(b.y),
    );
    let size = (f64::from(b.width), f64::from(b.height));
    // Half a wide letter goes on where the path ends, and accents go up. So does half of the space
    // after a letter: it is turned with it.
    let reach = 1.3 * f64::from(n.font_size) + f64::from(n.letter_spacing).abs() / 2.0;
    Some(Rect::from_origin_size(corner, size).inflate(reach, reach))
}

/// What stands for the letters of each text along a path when they are too small to be seen
/// ([`crate::text::greek`]), by the index of its node, made when it is first asked for.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bands(HashMap<usize, OnceLock<Option<BezPath>>>);

impl Bands {
    pub fn new(nodes: &[SceneNode]) -> Self {
        let bent = nodes.iter().enumerate();
        let bent = bent.filter(|(_, n)| n.text_path.is_some());
        Self(bent.map(|(i, _)| (i, OnceLock::new())).collect())
    }

    /// That of `n`, the node `i`; `None` where nothing of it is on a path.
    pub fn get(&self, i: usize, n: &SceneNode) -> Option<&BezPath> {
        let band = self.0.get(&i)?;
        band.get_or_init(|| band_of(n, n.text_path.as_deref()?, text::bar_height(n)))
            .as_ref()
    }

    pub fn heap_bytes(&self) -> usize {
        let made = self.0.values().filter_map(|band| band.get()?.as_ref());
        self.0.capacity() * size_of::<(usize, OnceLock<Option<BezPath>>)>()
            + made
                .map(|band| std::mem::size_of_val(band.elements()))
                .sum::<usize>()
    }
}

/// A band along the path of `n` in the place of its glyphs, from the baseline to `height` px over it,
/// in scene px.
fn band_of(n: &SceneNode, path: &TextPath, height: f64) -> Option<BezPath> {
    /// Pieces of a band; it is only drawn when letters are too small to be seen.
    const MOST: f64 = 64.0;
    let track = track(n, path)?;
    let from = f64::from(path.offset);
    let to = from + n.lines.first().map_or(0.0, |line| f64::from(line.width));
    let (from, to) = (from.max(0.0), to.min(track.length()));
    if from >= to {
        return None;
    }
    let pieces = ((to - from) / height.max(1.0)).ceil().clamp(1.0, MOST);
    let corner = Vec2::new(n.bounds.x.into(), n.bounds.y.into());
    let places = (0..=pieces as usize).filter_map(|i| {
        let (place, way) = track.at(from + (to - from) * (i as f64 / pieces))?;
        Some((place + corner, way.turn_90() * -height))
    });
    let places: Vec<_> = places.collect();
    let over = places.iter().rev().map(|(place, up)| *place + *up);
    let mut around = places.iter().map(|(place, _)| *place).chain(over);
    let mut band = BezPath::new();
    band.move_to(around.next()?);
    around.for_each(|place| band.line_to(place));
    band.close_path();
    Some(band)
}

#[cfg(all(test, feature = "cpu"))]
mod tests {
    use crate::direct_random_tests::resources;
    use crate::tests::{node, scene};
    use crate::{direct, text, Prepared};
    use serde_json::json;

    /// What is not looked at because it is far away is found without the font: no letter may be there.
    #[test]
    fn letters_are_where_culling_and_plans_look_for_them() {
        let mut resources = resources();
        // The space after a letter is half before and half behind the place where it is turned.
        for (offset, words, space) in [
            (0.0, "ẪWg—", 0.0),
            (100.0, "ẪWg—", 0.0),
            (70.0, "jJ—Ậ", 0.0),
            (-200.0, "Wg", 400.0),
            (60.0, "gW—", -120.0),
        ] {
            let bounds = json!({"x":10,"y":20,"width":60,"height":100});
            let path = json!({"path":"M10 20l60 100l0 20","offset":offset,"bounds":bounds});
            let look = json!({"fontId":"noto","fontSize":40,"lineHeight":44,"fill":"#000","textPath":path,
                "letterSpacing":space,
                "lines":[{"text":words,"x":0,"y":30,"width":10}]});
            let scene = scene(
                vec![node("t", None, "text", [300.0, 300.0, 20.0, 20.0], look)],
                600.0,
                600.0,
            );
            let n = &scene.nodes[0];
            let font = resources.fonts.get_mut("noto").unwrap();
            let ink = text::extent(n, font);
            assert!(
                ink.width() > 10.0 && (space != 0.0 || ink.y0 > 280.0),
                "{ink:?}"
            );
            assert!(direct::room(n).contains_rect(ink), "{ink:?}");
            assert!(
                Prepared::new(&scene).extents[0].contains_rect(ink),
                "{ink:?}"
            );
        }
    }
}
