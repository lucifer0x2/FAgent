//! Board drawing for any Vello backend: per placed frame the viewer's [`Backdrop`], then the
//! scene through the shared encoder with culling and zoom-dependent level of detail (Task 29
//! P0).
use crate::frame::Frame;
use crate::model::Model;
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect, Shape, Vec2};
use fagent_paint_vello::vello_common::peniko::Color;
use fagent_paint_vello::{
    card, encode_prepared, CardShadow, EncodeOptions, Making, Painter, Resources, Shadows, Shelf,
    StandIn,
};
use serde::Serialize;

/// Node collapse is off at and above this device scale, so 100%-ish zooms stay exact.
pub const LOD_GATE_SCALE: f64 = 0.5;
/// Bands below the gate over which the collapse threshold ramps up to its full value.
pub const LOD_RAMP_BANDS: i32 = 4;

/// What the viewer draws under each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    /// Nothing: exact scene captures (parity), which compare against a transparent Canvas2D
    /// reference.
    None,
    /// The web viewer's: a white box with the same soft drop shadow the Canvas2D board draws.
    #[default]
    Sheet,
    /// The desktop app's: soft shadows in the frame's own rounded shape, and white only where
    /// the frame's fill does not cover it.
    Card,
}

/// Camera and level-of-detail policy for one frame of output, in device px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Device px per scene px (zoom × devicePixelRatio).
    pub scale: f64,
    pub tx: f64,
    pub ty: f64,
    pub width: f64,
    pub height: f64,
    /// Text whose font size is below this many device px is drawn as bars.
    pub greek_below_px: f64,
    /// Below this device scale shadows use Vello's analytic blurred rect instead of
    /// the filter layer (P0: indistinguishable when small, ~2–14 ms cheaper per board).
    pub analytic_shadows_below: f64,
    pub backdrop: Backdrop,
    /// Node level of detail (`set_lod`): subtrees below this many device px are drawn
    /// as stand-ins at device scales under [`LOD_GATE_SCALE`], and clips that cannot cut
    /// are skipped at every scale; 0 = off (the default; export and parity keep it 0).
    pub collapse_below_px: f64,
    /// Stand-in color; the own-fill variant only for comparison images (bench).
    pub stand_in: StandIn,
    /// Experiment only (bench): skip clips that cannot cut with LOD off too, export
    /// views included. Not byte-identical, so the viewer ties elision to LOD being on.
    pub elide_clips_always: bool,
    /// Draw with fewer layers while LOD is on ([`EncodeOptions::direct`]): the desktop board,
    /// on a native GPU. The web viewer, exports and parity keep it off.
    pub direct: bool,
    /// [`EncodeOptions::widest_blur`]; 0 is no limit.
    pub widest_blur: f64,
    /// [`EncodeOptions::whole_labels`]: for views that are drawn in parts.
    pub whole_labels: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.0,
            tx: 0.0,
            ty: 0.0,
            width: 1.0,
            height: 1.0,
            greek_below_px: 4.0,
            analytic_shadows_below: 0.5,
            backdrop: Backdrop::Sheet,
            collapse_below_px: 0.0,
            stand_in: StandIn::Coverage,
            elide_clips_always: false,
            direct: false,
            widest_blur: 0.0,
            whole_labels: false,
        }
    }
}

impl View {
    pub fn camera(&self) -> Affine {
        Affine::translate((self.tx, self.ty)) * Affine::scale(self.scale)
    }

    fn device(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Node level of detail is on: `set_lod(n)` with a finite n > 0 (the viewer's
    /// presets other than "off"). Export and parity call `set_lod(0)`.
    pub fn lod_on(&self) -> bool {
        self.collapse_below_px > 0.0 && self.collapse_below_px.is_finite()
    }

    /// The collapse threshold and decision scale for this draw, `(0, 0)` when off.
    ///
    /// Policy (Task 52): the device scale is quantized down to a power of √2 (its
    /// band), and the decision uses the band's scale, so a subtree changes level only
    /// when the band changes. Nothing collapses at [`LOD_GATE_SCALE`] and above; in the
    /// [`LOD_RAMP_BANDS`] bands just below it the threshold halves per band towards the
    /// gate (for 32 px: 32 → 16 → 8 → 4), so nothing pops when the gate is crossed.
    pub fn lod(&self) -> (f64, f64) {
        if !self.lod_on() || !(self.scale > 0.0 && self.scale < LOD_GATE_SCALE) {
            return (0.0, 0.0);
        }
        let band = (2.0 * self.scale.log2()).floor();
        let gate = (2.0 * LOD_GATE_SCALE.log2()).round();
        // At least 1: the first band below the gate.
        let below = (gate - band).max(1.0);
        let ramp = (f64::from(LOD_RAMP_BANDS) - below).max(0.0);
        (
            self.collapse_below_px * 0.5f64.powf(ramp),
            2f64.powf(band / 2.0),
        )
    }

    pub fn shadows(&self) -> Shadows {
        if self.scale < self.analytic_shadows_below {
            Shadows::Analytic
        } else {
            Shadows::Filter
        }
    }

    /// The encoder options for this view. Collapse follows [`View::lod`] (gated at
    /// [`LOD_GATE_SCALE`]); clip elision follows LOD being on, at every scale (user
    /// decision, 2026-11-30: not byte-identical, so never with LOD off).
    pub fn options(&self) -> EncodeOptions {
        let (collapse_below_px, lod_scale) = self.lod();
        EncodeOptions {
            shadows: self.shadows(),
            viewport: Some(self.device()),
            greek_below_px: self.greek_below_px,
            collapse_below_px,
            lod_scale,
            stand_in: self.stand_in,
            elide_clips: self.lod_on() || self.elide_clips_always,
            direct: self.direct && self.lod_on(),
            widest_blur: self.widest_blur,
            whole_labels: self.whole_labels,
            // Text would jump while the view zooms.
            device_baselines: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DrawStats {
    pub frames: usize,
    pub culled_frames: usize,
    /// Nodes the encoder tested (hidden, culled, collapsed and drawn ones).
    pub visited: usize,
    pub nodes: usize,
    pub glyphs: usize,
    pub layers: usize,
    pub culled: usize,
    pub greeked: usize,
    /// Subtrees drawn as their level-of-detail stand-in.
    pub collapsed: usize,
    pub analytic_shadows: bool,
}

const BACKDROP_SHADOW: Color = Color::from_rgba8(29, 36, 51, 31); // #1d2433 at 0.12
const BACKDROP_BLUR_SIGMA: f64 = 7.07; // Konva shadowBlur 20, as Vello 0.4 drew it
const BACKDROP_OFFSET_Y: f64 = 5.0;

/// [`Backdrop::Card`], far shadow first; the same proportions as a 390 px wide phone screen of
/// the shell's design has at 64%.
const CARD_SHADOWS: [CardShadow; 2] = [
    CardShadow {
        color: Color::from_rgba8(0x13, 0x2f, 0x3c, 0x13),
        y: 17.14,
        sigma: 10.1,
    },
    CardShadow {
        color: Color::from_rgba8(0x17, 0x2c, 0x41, 0x11),
        y: 2.86,
        sigma: 3.03,
    },
];

/// Under LOD a backdrop shadow of a smaller deviation than this, device px, is not drawn. It was half a
/// pixel when Vello blurred by the deviation over √2, as those above allow for: they go at the same zoom.
const LEAST_BACKDROP_BLUR: f64 = 0.5 * std::f64::consts::FRAC_1_SQRT_2;

/// Whether a backdrop shadow of `sigma` is drawn in `view`.
fn shows_shadow(view: &View, sigma: f64) -> bool {
    !view.lod_on() || sigma * view.scale >= LEAST_BACKDROP_BLUR
}

/// Draws `frame`'s sheet or card with the frame's own transform.
fn backdrop<P: Painter>(p: &mut P, frame: &Frame, view: &View) {
    match (view.backdrop, frame.node(frame.id())) {
        (Backdrop::Card, Some(root)) => {
            let shadows = CARD_SHADOWS
                .into_iter()
                .filter(|s| shows_shadow(view, s.sigma));
            card(p, root, shadows);
        }
        _ => {
            let sheet = Rect::new(0.0, 0.0, frame.placement.width, frame.placement.height);
            if shows_shadow(view, BACKDROP_BLUR_SIGMA) {
                let source = sheet + Vec2::new(0.0, BACKDROP_OFFSET_Y);
                let reach = 3.0 * BACKDROP_BLUR_SIGMA + 1.0;
                p.set_paint(BACKDROP_SHADOW.into());
                p.fill_blurred_rounded_rect_in(
                    &source.inflate(reach, reach).to_path(0.1),
                    &source,
                    0.0.into(),
                    BACKDROP_BLUR_SIGMA as f32,
                    false,
                );
            }
            p.set_paint(Color::WHITE.into());
            p.fill_rect(&sheet);
        }
    }
}

/// Whether `frame` may draw something in `view`.
pub(crate) fn is_shown(frame: &Frame, view: &View, paint: &Resources) -> bool {
    let place = &frame.placement;
    let reach = match view.backdrop {
        Backdrop::Card => CARD_SHADOWS
            .iter()
            .map(CardShadow::reach)
            .fold(0.0, f64::max),
        Backdrop::None | Backdrop::Sheet => 3.0 * BACKDROP_BLUR_SIGMA + 1.0,
    };
    let sheet = Rect::new(0.0, 0.0, place.width, place.height);
    let mut extent = sheet
        .inflate(reach, reach)
        .union(sheet + Vec2::new(0.0, BACKDROP_OFFSET_Y));
    let scene = match view.whole_labels {
        true => frame.prepared.extent_with_labels(&frame.scene.nodes, paint),
        false => frame.prepared.extent(),
    };
    if let Some(scene) = scene {
        extent = extent.union(scene);
    }
    let device = view.device();
    let shown = at(frame, view).transform_rect_bbox(extent);
    shown.x1 > device.x0 && shown.x0 < device.x1 && shown.y1 > device.y0 && shown.y0 < device.y1
}

/// From the pixels of `frame` to those of `view`.
pub(crate) fn at(frame: &Frame, view: &View) -> Affine {
    view.camera() * Affine::translate((frame.placement.x, frame.placement.y))
}

/// Bytes of pictures on the board from which on frames out of view keep none.
const PICTURES_KEPT: usize = 64 << 20;

/// Makes the pictures that drawing `view` needs ([`Prepared::make`]), on the shelf of the backend
/// that draws it. `more` is asked before each one. Where they show is in scene px of the board. All frames in view
/// share what one alone may have ([`Room`]).
///
/// [`Prepared::make`]: fagent_paint_vello::Prepared::make
pub fn make_pictures(
    model: &mut Model,
    view: &View,
    shelf: &mut dyn Shelf,
    more: &mut dyn FnMut() -> bool,
) -> Making {
    make_and_keep(model, view, shelf, more, PICTURES_KEPT)
}

/// [`make_pictures`] with `kept` in place of [`PICTURES_KEPT`].
fn make_and_keep(
    model: &mut Model,
    view: &View,
    shelf: &mut dyn Shelf,
    more: &mut dyn FnMut() -> bool,
    kept: usize,
) -> Making {
    let options = view.options();
    let mut all = Making::default();
    let mut room = model.room;
    let (frames, paint) = model.frames_and_paint();
    let frames = frames.into_iter().filter(|f| f.prepared.has_effects());
    let (frames, hidden): (Vec<&Frame>, Vec<&Frame>) =
        frames.partition(|frame| is_shown(frame, view, paint));
    let wants = |frame: &&Frame| {
        let seen = (at(frame, view), &options);
        frame.prepared.wanted_pixels(&frame.scene.nodes, seen)
    };
    room.fit(frames.iter().flat_map(wants).collect());
    for frame in &frames {
        let seen = Some((at(frame, view), &options));
        frame.prepared.give(room);
        let making = frame
            .prepared
            .make(&frame.scene.nodes, paint, shelf, seen, more);
        let place = Vec2::new(frame.placement.x, frame.placement.y);
        all.shown.extend(making.shown.iter().map(|&r| r + place));
        all.left |= making.left;
        all.failed = all.failed.or(making.failed);
    }
    if !all.shown.is_empty() {
        let bytes = |frame: &&Frame| frame.prepared.picture_bytes();
        if frames.iter().chain(&hidden).map(bytes).sum::<usize>() > kept {
            hidden
                .iter()
                .for_each(|frame| frame.prepared.drop_pictures());
        }
    }
    model.room = room;
    all
}

/// Records every placed frame of `model` into `p`.
pub fn draw<P: Painter>(p: &mut P, model: &mut Model, view: &View) -> DrawStats {
    let options = view.options();
    let mut stats = DrawStats {
        analytic_shadows: options.shadows == Shadows::Analytic,
        ..DrawStats::default()
    };
    let (frames, paint) = model.frames_and_paint();
    paint.start_picture();
    for frame in frames {
        if !is_shown(frame, view, paint) {
            stats.culled_frames += 1;
            continue;
        }
        let at = at(frame, view);
        stats.frames += 1;
        if view.backdrop != Backdrop::None {
            p.set_transform(at);
            backdrop(p, frame, view);
        }
        let s = encode_prepared(p, &frame.scene, &frame.prepared, paint, at, options);
        stats.visited += s.visited;
        stats.collapsed += s.collapsed;
        stats.nodes += s.nodes;
        stats.glyphs += s.glyphs;
        stats.layers += s.layers;
        stats.culled += s.culled;
        stats.greeked += s.greeked;
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use fagent_paint_vello::CpuShelf;
    use serde_json::json;

    fn lod(px: f64, scale: f64) -> (f64, f64) {
        View {
            scale,
            collapse_below_px: px,
            ..View::default()
        }
        .lod()
    }

    #[test]
    fn lod_is_off_by_default_at_the_gate_and_for_bad_values() {
        assert_eq!(View::default().lod(), (0.0, 0.0));
        assert_eq!(lod(32.0, 0.5), (0.0, 0.0));
        assert_eq!(lod(32.0, 2.0), (0.0, 0.0));
        assert_eq!(lod(f64::NAN, 0.1), (0.0, 0.0));
        assert_eq!(lod(f64::INFINITY, 0.1), (0.0, 0.0));
        assert_eq!(lod(-4.0, 0.1), (0.0, 0.0));
        assert_eq!(lod(32.0, 0.0), (0.0, 0.0));
    }

    /// The scene of frame `id`, 200 × 100 px.
    fn scene_of(id: &str, nodes: serde_json::Value) -> serde_json::Value {
        json!({
            "schemaVersion": 1, "coordinateSpace": "frame-local",
            "provenance": {"projectId": "p", "revision": 1, "frameId": id, "theme": "default",
                "viewport": {"width": 200, "height": 100}, "state": "default",
                "sceneVersion": "s", "rendererVersion": "r", "sourceSceneKey": "k",
                "fontManifestHash": "", "assetManifestHash": ""},
            "nodes": nodes, "fonts": [], "assets": [], "diagnostics": []
        })
    }

    /// Two frames, the second 1000 px to the right, each with a bar at y = 40.
    fn board() -> Model {
        let mut model = Model::new();
        let node = |id: &str, parent: Option<&str>, bounds: [f64; 4], fill: &str| {
            let [x, y, width, height] = bounds;
            json!({"id": id, "parentId": parent, "kind": "frame", "lines": [], "fontId": null,
                "bounds": {"x": x, "y": y, "width": width, "height": height}, "fontSize": 16,
                "lineHeight": 24, "assetId": null, "fit": "contain", "opacity": 1, "clip": true,
                "radius": 0, "crop": null, "fill": fill})
        };
        let mut layout = Vec::new();
        for (i, id) in ["a", "b"].into_iter().enumerate() {
            let mut bar = node("bar", Some(id), [0.0, 40.0, 200.0, 30.0], "#ffffff40");
            bar["effects"] = json!([{"type": "backdrop-blur", "radius": 6}]);
            let scene = scene_of(
                id,
                json!([node(id, None, [0.0, 0.0, 200.0, 100.0], "#3d6bd9"), bar]),
            );
            model.insert_scene(&scene.to_string()).unwrap();
            model.commit(id);
            layout.push(crate::Placement {
                id: id.into(),
                x: 1000.0 * i as f64,
                y: 0.0,
                width: 200.0,
                height: 100.0,
            });
        }
        model.set_layout(layout);
        model
    }

    /// `count` frames of 1440 × 900 in rows of ten, each with one box of its size.
    fn sheet(count: usize, look: serde_json::Value) -> Model {
        let mut model = Model::new();
        let mut layout = Vec::new();
        for i in 0..count {
            let id = format!("f{i}");
            let node = |id: &str, parent: Option<&str>| {
                json!({"id": id, "parentId": parent, "kind": "frame", "lines": [], "fontId": null,
                    "bounds": {"x": 0, "y": 0, "width": 1440, "height": 900}, "fontSize": 16,
                    "lineHeight": 24, "assetId": null, "fit": "contain", "opacity": 1, "clip": true,
                    "radius": 0, "crop": null, "fill": "#3d6bd9"})
            };
            let mut full = node("full", Some(&id));
            let look = look.as_object().unwrap().clone();
            full.as_object_mut().unwrap().extend(look);
            let mut scene = scene_of(&id, json!([node(&id, None), full]));
            scene["provenance"]["viewport"] = json!({"width": 1440, "height": 900});
            model.insert_scene(&scene.to_string()).unwrap();
            model.commit(&id);
            layout.push(crate::Placement {
                id,
                x: 1600.0 * (i % 10) as f64,
                y: 1000.0 * (i / 10) as f64,
                width: 1440.0,
                height: 900.0,
            });
        }
        model.set_layout(layout);
        model
    }

    /// However many frames are in view, their pictures have room together. Each is made once for a view and once
    /// more when there is much less or much more room for it, and none is missing while a new one is made.
    #[test]
    fn pictures_of_many_frames_share_one_budget() {
        // One whole picture of it is 1 Mpx.
        let grain = json!({"extraFills": [{"type": "noise", "size": 8, "density": 0.5,
            "colors": ["#000000"], "seed": 1}]});
        let mut model = sheet(100, grain);
        let view = |scale: f64, x: f64, y: f64| View {
            scale,
            tx: -x * scale,
            ty: -y * scale,
            width: 1600.0,
            height: 1000.0,
            ..View::default()
        };
        let bytes = |model: &Model| -> Vec<usize> {
            let frames = model.placed();
            frames.map(|frame| frame.prepared.picture_bytes()).collect()
        };
        // How many it made, a few in each draw, and the most there was meanwhile.
        let mut look = |view: View, draws: usize| {
            let (mut made, mut most) = (0, 0);
            for _ in 0..draws {
                let mut left = 5;
                let mut more = || {
                    left -= 1;
                    left > 0
                };
                let before = bytes(&model);
                let shown: Vec<bool> = model
                    .placed()
                    .map(|frame| is_shown(frame, &view, &Resources::default()))
                    .collect();
                let making = make_pictures(&mut model, &view, &mut CpuShelf, &mut more);
                let after = bytes(&model);
                for i in (0..100).filter(|&i| shown[i] && before[i] > 0) {
                    assert!(after[i] > 0, "frame {i} lost its picture");
                }
                most = most.max(after.iter().sum::<usize>());
                made += making.shown.len();
                if !making.left && draws == usize::MAX {
                    break;
                }
            }
            (made, most / 1_000_000, bytes(&model))
        };
        let all = view(0.1, 0.0, 0.0);
        let (made, most, small) = look(all, usize::MAX);
        assert_eq!(made, 100);
        assert!((40..180).contains(&most), "{most} MB");
        assert_eq!(look(all, 20).0, 0, "at rest none is made");

        // Close to one frame, which gets all that it wants, and away again.
        let (made, _, close) = look(view(1.0, 1600.0, 1000.0), usize::MAX);
        assert_eq!(made, 1);
        assert!(close[11] > 3 * small[11], "{} and {}", close[11], small[11]);
        let (made, most, _) = look(all, usize::MAX);
        assert!(made <= 100 && most < 180, "{made}, {most} MB");

        // Over the board and back, at a scale where the number of frames in view goes up and down.
        let mut made = 0;
        for step in (0..60).chain((0..60).rev()) {
            let at = f64::from(step) * 100.0;
            let (more, most, _) = look(view(0.2, at, at), 1);
            made += more;
            assert!(most < 180, "{most} MB at {step}");
        }
        assert!(made <= 200, "{made} pictures");
        let there = look(view(0.2, 0.0, 0.0), usize::MAX);
        assert_eq!((there.0, look(view(0.2, 0.0, 0.0), 20).0), (0, 0));
    }

    #[test]
    fn pictures_are_made_where_the_board_is_looked_at() {
        let mut model = board();
        let at = |x: f64| View {
            scale: 2.0,
            tx: -2.0 * x,
            width: 400.0,
            height: 200.0,
            ..View::default()
        };
        let mut make = |x: f64, kept: usize| {
            let making = make_and_keep(&mut model, &at(x), &mut CpuShelf, &mut || true, kept);
            let bytes = ["a", "b"].map(|id| model.frame(id).unwrap().prepared.picture_bytes() > 0);
            (making.shown, bytes)
        };
        let bar = |x: f64| Rect::new(x, 40.0, x + 200.0, 70.0);
        assert_eq!(make(1000.0, usize::MAX), (vec![bar(1000.0)], [false, true]));
        assert_eq!(make(0.0, usize::MAX), (vec![bar(0.0)], [true, true]));
        assert_eq!(make(1000.0, 0), (vec![], [true, true]), "nothing new came");
        // Beyond what is kept, frames out of view lose theirs, and get them again.
        let mut model = board();
        let mut make = |x: f64| {
            let making = make_and_keep(&mut model, &at(x), &mut CpuShelf, &mut || true, 0);
            let bytes = ["a", "b"].map(|id| model.frame(id).unwrap().prepared.picture_bytes() > 0);
            (making.shown, bytes)
        };
        assert_eq!(make(0.0), (vec![bar(0.0)], [true, false]));
        assert_eq!(make(1000.0), (vec![bar(1000.0)], [false, true]));
        assert_eq!(make(0.0), (vec![bar(0.0)], [true, false]));
    }

    /// A frame that is committed again has its effects in the very next draw.
    #[test]
    fn a_new_version_of_a_frame_keeps_its_effects() {
        let mut model = board();
        let view = View {
            width: 200.0,
            height: 100.0,
            ..View::default()
        };
        make_pictures(&mut model, &view, &mut CpuShelf, &mut || true);
        let bytes = |model: &Model| model.frame("a").unwrap().prepared.picture_bytes();
        let before = bytes(&model);
        let mut scene = (*model.frame("a").unwrap().scene).clone();
        scene.nodes[0].fill = "#e8a15e".into();
        let mut next = scene_of("a", json!(scene.nodes));
        next["provenance"]["revision"] = json!(2);
        model.insert_scene(&next.to_string()).unwrap();
        model.commit("a");
        assert!(before > 0 && bytes(&model) == before);
    }

    #[test]
    fn clips_are_elided_at_every_scale_with_lod_on_and_never_with_lod_off() {
        for i in 0..300 {
            let scale = 0.005 * (4.0f64 / 0.005).powf(f64::from(i) / 299.0);
            for px in [0.0, -4.0, f64::NAN, f64::INFINITY] {
                let off = View {
                    scale,
                    collapse_below_px: px,
                    direct: true,
                    ..View::default()
                }
                .options();
                assert!(!off.elide_clips && !off.direct, "{scale} {px}");
                assert_eq!(off.collapse_below_px, 0.0, "{scale} {px}");
            }
            let on = View {
                scale,
                collapse_below_px: 32.0,
                ..View::default()
            }
            .options();
            assert!(on.elide_clips && !on.direct, "{scale}: only when asked for");
            // Collapse keeps its gate.
            assert_eq!(
                on.collapse_below_px > 0.0,
                scale < LOD_GATE_SCALE,
                "{scale}"
            );
        }
    }

    #[test]
    fn backdrop_shadows_go_at_the_zoom_where_they_always_did() {
        let [far, near] = CARD_SHADOWS.map(|shadow| shadow.sigma);
        // Where the deviations that were given for the same look, 10, 14.29 and 4.29, are half a pixel.
        for (sigma, limit) in [
            (BACKDROP_BLUR_SIGMA, 0.5 / 10.0),
            (far, 0.5 / 14.29),
            (near, 0.5 / 4.29),
        ] {
            let shows = |collapse_below_px, scale| {
                let view = View {
                    scale,
                    collapse_below_px,
                    ..View::default()
                };
                shows_shadow(&view, sigma)
            };
            assert!(shows(32.0, 1.01 * limit) && !shows(32.0, 0.99 * limit));
            assert!(shows(0.0, 0.1 * limit), "without a level of detail");
        }
    }

    #[test]
    fn decisions_use_the_band_scale_and_ramp_down_towards_the_gate() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        // Bands just below the gate: 0.354, 0.25, 0.177, then the full threshold.
        let (px, band) = lod(32.0, 0.49);
        assert_eq!(px, 4.0);
        assert!((band - 0.5 * half).abs() < 1e-12, "{band}");
        assert_eq!(lod(32.0, 0.3).0, 8.0);
        assert_eq!(lod(32.0, 0.2).0, 16.0);
        assert_eq!(lod(32.0, 0.15).0, 32.0);
        assert_eq!(lod(32.0, 0.013).0, 32.0);
        // Within one band the decision scale does not change.
        assert_eq!(lod(32.0, 0.0130).1, lod(32.0, 0.0138).1);
        assert!(lod(32.0, 0.013).1 <= 0.013);
        // The scene-px threshold (px / band) only shrinks while zooming in.
        let mut last = f64::INFINITY;
        for i in 0..300 {
            let scale = 0.005 * (0.5f64 / 0.005).powf(f64::from(i) / 300.0);
            let (px, band) = lod(32.0, scale);
            let scene = if px > 0.0 { px / band } else { 0.0 };
            assert!(scene <= last, "{scale}: {scene} > {last}");
            last = scene;
        }
    }
}
