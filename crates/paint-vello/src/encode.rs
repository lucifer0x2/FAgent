//! scene-3 → Vello drawing calls, in the Canvas2D painter's order: outer shadows,
//! fill, text/image/vector, inset shadows, children (clipped when `clip`), then stroke.
use crate::blend::{Detail, Own};
use crate::direct::{Band, Plan, Seen};
use crate::geometry;
use crate::lod::{self, StandIn};
use crate::missing::Labels;
use crate::paint::Images;
use crate::painter::Painter;
use crate::prepared::Cached;
pub use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::shadow::{self, Shadows};
use crate::{cull, image, stroke, text};
use fagent_layout::{Asset, Font, SceneNode};
use serde::Deserialize;
use std::sync::Arc;
use vello_common::kurbo::{Affine, Rect};

mod backdrop;
mod blended;
mod cuts;
mod group;
mod masked;
mod turn;
use cuts::Clip;
pub(crate) use group::is_one;
use group::Group;

/// The parts of a scene-3 document the painter reads; other fields are ignored.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaintScene {
    #[serde(default)]
    pub provenance: Option<Provenance>,
    pub nodes: Vec<SceneNode>,
    #[serde(default)]
    pub fonts: Vec<Font>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// Only the viewport is read: raster size = ceil(viewport × scale).
#[derive(Clone, Debug, Deserialize)]
pub struct Provenance {
    pub viewport: Viewport,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

impl PaintScene {
    /// Device size for `scale`, from the scene viewport.
    pub fn device_size(&self, scale: f64) -> Option<(u32, u32)> {
        let v = self.provenance.as_ref()?.viewport;
        let (w, h) = ((v.width * scale).ceil(), (v.height * scale).ceil());
        (w >= 1.0 && h >= 1.0 && w <= 65535.0 && h <= 65535.0).then_some((w as u32, h as u32))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EncodeOptions {
    pub shadows: Shadows,
    /// Device-px rect being drawn; subtrees whose extent misses it are skipped.
    /// `None` encodes everything.
    pub viewport: Option<Rect>,
    /// Level of detail: text whose font size is below this many device px is drawn as
    /// one translucent bar per line ("greeking"); 0 always draws glyphs.
    pub greek_below_px: f64,
    /// Level of detail: a subtree whose stand-in's longest side is below this many
    /// device px at `lod_scale` is drawn as its stand-in ([`crate::lod`]); 0 = off.
    pub collapse_below_px: f64,
    /// Device scale the collapse decision uses (the viewer passes its zoom band's
    /// scale, so decisions change only at band edges); 0 or less uses the camera's.
    pub lod_scale: f64,
    /// The stand-in color; [`StandIn::OwnFill`] only for comparison images.
    pub stand_in: StandIn,
    /// Level of detail: skip the clip layer of a node whose children all paint inside
    /// its clip shape. Not guaranteed byte-identical (antialiasing at touching edges,
    /// layer compositing rounding), so the viewer gates it like collapsing.
    pub elide_clips: bool,
    /// Use fewer layers than the scene describes, where that looks the same
    /// ([`crate::direct`]). Not byte-identical: exports, parity and the web viewer keep it off.
    pub direct: bool,
    /// Standard deviation in device px beyond which a blur is always computed: its filter would
    /// need larger layers than the renderer can have. 0 is no limit.
    pub widest_blur: f64,
    /// The labels of what is missing ("MISSING IMAGE") count for culling: they reach out of the
    /// boxes they are for, and a view that is drawn in parts needs all of them. The web viewer and
    /// exports, which keep it off, leave out those of boxes that are out of view.
    pub whole_labels: bool,
    /// Baselines are where a browser has them on a screen of the camera's scale, when that is
    /// above 1 ([`crate::text`]); up to 1 they are where the scene has them. For pictures of one
    /// scale: in a view, every text would jump by a device px now and then while it zooms. Not
    /// with `direct`, whose plan looks for texts where the scene has them.
    pub device_baselines: bool,
    /// Every layer, but the shadows that `direct` computes: to see what else is different with it.
    #[cfg(test)]
    pub direct_shadows: bool,
}

impl EncodeOptions {
    /// Whether the text `n` is drawn as bars.
    fn is_greek(&self, n: &SceneNode, device_scale: f64) -> bool {
        f64::from(n.font_size) * device_scale < self.greek_below_px
    }

    /// Whether a plan is needed, for all or for the shadows.
    fn is_planned(&self) -> bool {
        #[cfg(test)]
        if self.direct_shadows {
            return true;
        }
        self.direct
    }

    /// The scale of the screen whose baselines texts get, if not those of the scene.
    fn screen(&self, device_scale: f64) -> Option<f64> {
        (self.device_baselines && device_scale > 1.0).then_some(device_scale)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EncodeStats {
    /// Nodes and child groups the walk tested (hidden, culled, collapsed and drawn
    /// ones; [`crate::groups`]): the walk's cost.
    pub visited: usize,
    /// Of `visited`, the child groups tested.
    pub groups: usize,
    pub nodes: usize,
    pub glyphs: usize,
    /// Every layer pushed: node clips, group opacity, image clips, outer shadow cuts
    /// and blur filters, inset shadow clips and blurs, dash clips, per-side stroke
    /// wedge clips, the parts of diamond gradients and what blends.
    pub layers: usize,
    /// Clips that cut single parts instead of a layer (`direct`).
    pub cuts: usize,
    /// Of `layers`, those of nodes that are one picture: for their opacity, a blend mode, a `mask`, or
    /// because something in them blends.
    pub opacity_layers: usize,
    pub placeholders: usize,
    /// Subtrees and child groups skipped by viewport culling (counted at their root).
    pub culled: usize,
    /// Text lines drawn as bars by `greek_below_px`.
    pub greeked: usize,
    /// Subtrees and child groups drawn as their stand-in by `collapse_below_px` (counted
    /// at their root).
    pub collapsed: usize,
}

const MAX_DEPTH: usize = 128;

/// Records `scene` into `p`; `camera` maps scene px to device px.
pub fn encode<P: Painter>(
    p: &mut P,
    scene: &PaintScene,
    resources: &mut Resources,
    camera: Affine,
    options: EncodeOptions,
) -> EncodeStats {
    encode_prepared(p, scene, &Prepared::new(scene), resources, camera, options)
}

/// [`encode`] with a [`Prepared`] built from this same, unchanged `scene` (see the
/// contract on [`Prepared`]: a different or edited node list is unsupported).
pub fn encode_prepared<P: Painter>(
    p: &mut P,
    scene: &PaintScene,
    prepared: &Prepared,
    resources: &mut Resources,
    camera: Affine,
    options: EncodeOptions,
) -> EncodeStats {
    encode_nodes(p, &scene.nodes, prepared, resources, camera, options)
}

/// [`encode_prepared`] for a node list and a [`Prepared::from_nodes`] of that exact,
/// unchanged list. Only a length mismatch is asserted, and only in debug builds.
pub fn encode_nodes<P: Painter>(
    p: &mut P,
    nodes: &[SceneNode],
    prepared: &Prepared,
    resources: &mut Resources,
    camera: Affine,
    options: EncodeOptions,
) -> EncodeStats {
    debug_assert_eq!(
        nodes.len(),
        prepared.len(),
        "Prepared built from another list"
    );
    let device_scale = device_scale(camera);
    let mut options = options;
    if options.lod_scale.is_nan() || options.lod_scale <= 0.0 {
        options.lod_scale = device_scale;
    }
    debug_assert!(!(options.direct && options.device_baselines));
    if let (Some(scale), Some(view)) = (options.screen(device_scale), options.viewport) {
        // Extents are those of the scene: also draw a text that only its move brings into view.
        let far = text::FARTHEST * scale;
        let aside = if prepared.turns.is_empty() { 0.0 } else { far };
        options.viewport = Some(view.inflate(aside, far));
    }
    let plan = options.is_planned().then(|| {
        let band = Band::of(&options, device_scale);
        prepared.plans.get(nodes, prepared, resources, band)
    });
    let labels = (options.direct || options.whole_labels)
        .then(|| prepared.missing.labels(nodes, prepared, resources))
        .flatten();
    let mut e = Encoder::new(nodes, prepared, resources, camera, options);
    (e.plan, e.labels) = (plan, labels);
    p.encode(&mut e);
    e.stats
}

/// Device px per scene px.
pub(crate) fn device_scale(camera: Affine) -> f64 {
    let [a, b, c, d, _, _] = camera.as_coeffs();
    (a * d - b * c).abs().sqrt().max(1e-6)
}

/// Only for [`Painter::encode`] outside this module.
pub struct Encoder<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    resources: &'a mut Resources,
    camera: Affine,
    options: EncodeOptions,
    device_scale: f64,
    /// See [`EncodeOptions::screen`].
    screen: Option<f64>,
    stats: EncodeStats,
    seen: Seen,
    /// With [`EncodeOptions::direct`].
    plan: Option<Arc<Plan>>,
    /// With it or [`EncodeOptions::whole_labels`], when something is missing.
    labels: Option<Arc<Labels>>,
    /// The clipping nodes around the current one that have no layer, outermost first: their
    /// shapes cut each part on its own.
    cut: Vec<Clip>,
    /// The node that a picture is made of ([`crate::made`]): it is drawn without its layer effect.
    pictured: Option<usize>,
    /// The node that a pattern repeats, when what is drawn is the picture of that or is in it.
    tile: Option<usize>,
    /// What is drawn is a picture: others in it are taken from memory.
    pub(crate) on_cpu: bool,
}

impl<'a> Encoder<'a> {
    /// One that uses every layer a scene describes.
    pub(crate) fn new(
        nodes: &'a [SceneNode],
        prepared: &'a Prepared,
        resources: &'a mut Resources,
        camera: Affine,
        options: EncodeOptions,
    ) -> Self {
        let device_scale = device_scale(camera);
        Self {
            nodes,
            prepared,
            resources,
            camera,
            options,
            device_scale,
            screen: options.screen(device_scale),
            stats: EncodeStats::default(),
            seen: Seen::new(options.viewport, camera, device_scale),
            plan: None,
            labels: None,
            cut: Vec::new(),
            pictured: None,
            tile: None,
            on_cpu: false,
        }
    }
}

impl Encoder<'_> {
    /// Draws all of its nodes.
    pub(crate) fn whole<P: Painter>(&mut self, p: &mut P) {
        p.set_transform(self.camera);
        let prepared = self.prepared;
        for &i in &prepared.roots {
            self.draw(p, i, 1.0, 0);
        }
    }

    fn draw<P: Painter>(&mut self, p: &mut P, i: usize, alpha: f32, depth: usize) {
        self.stats.visited += 1;
        // A hidden node (`visible:false`) and its subtree are never painted.
        if depth > MAX_DEPTH || self.nodes[i].hidden {
            return;
        }
        if let Some(view) = self.options.viewport {
            let extent = match &self.labels {
                Some(labels) if self.options.whole_labels => labels.extents[i],
                _ => self.prepared.extents[i],
            };
            if !cull::visible(extent, self.camera, view) {
                self.stats.culled += 1;
                return;
            }
        }
        let nodes = self.nodes;
        let n = &nodes[i];
        let a = alpha * n.opacity;
        if a <= 0.0 {
            return;
        }
        // Level of detail: decided before any cache or path lookup for this node.
        let lod = &self.prepared.lod;
        let collapse = self.options.collapse_below_px;
        if collapse > 0.0 && f64::from(lod.longest(i)) * self.options.lod_scale < collapse {
            self.stats.collapsed += 1;
            let color = match self.options.stand_in {
                StandIn::Coverage => lod.color(i),
                StandIn::OwnFill => lod::own_fill(self.prepared, i, n),
            };
            let [x0, y0, x1, y1] = lod.rect(i).map(f64::from);
            let held = self.cut(p, i, false, |_| Rect::new(x0, y0, x1, y1));
            lod.draw(p, i, color, alpha);
            held.end(p);
            return;
        }
        self.stats.nodes += 1;
        if n.is_mask.is_some() {
            if let Some(run) = self.prepared.masks.run(i) {
                self.masked(p, i, run, alpha, depth);
                return;
            }
        }
        self.itself(p, i, a, depth);
    }

    /// Node `i` with what is in it, at `a`, which has its own opacity in it.
    fn itself<P: Painter>(&mut self, p: &mut P, i: usize, a: f32, depth: usize) {
        let n = &self.nodes[i];
        // One cache lookup per drawn node, shared by `overlaps` and `contents`.
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        match Group::of(self, i, c, a) {
            Some(group) => self.grouped(p, i, c, group, depth),
            None if self.prepared.turns.is_one(i) => {
                self.in_place(p, i, |e, p| e.contents(p, i, c, a, depth));
            }
            None => self.contents(p, i, c, a, depth),
        }
    }

    /// Node `i`'s children in paint order: through its child groups when it has them.
    fn children<P: Painter>(&mut self, p: &mut P, i: usize, alpha: f32, depth: usize) {
        let prepared = self.prepared;
        let kids = &prepared.children[i];
        match prepared.groups.top(i, kids.len()) {
            Some(top) => self.groups(p, kids, top, alpha, depth),
            None => self.in_order(p, kids, alpha, depth),
        }
    }

    /// Children `kids` of a node at `depth`, one after the other.
    fn in_order<P: Painter>(&mut self, p: &mut P, kids: &[usize], alpha: f32, depth: usize) {
        if self.cut.last().is_some_and(Clip::is_open) {
            self.in_open(p, kids, |e, p, k| e.draw(p, k, alpha, depth + 1));
            return;
        }
        for &k in kids {
            self.draw(p, k, alpha, depth + 1);
        }
    }

    /// Child groups `range` of a node at `depth` whose children are `kids`: each is
    /// culled, collapsed or opened in order ([`crate::groups`]).
    fn groups<P: Painter>(
        &mut self,
        p: &mut P,
        kids: &[usize],
        range: std::ops::Range<usize>,
        alpha: f32,
        depth: usize,
    ) {
        let groups = &self.prepared.groups;
        let collapse = self.options.collapse_below_px;
        // Own-fill comparison images draw every member's own stand-in instead.
        let merge = collapse > 0.0 && self.options.stand_in == StandIn::Coverage;
        for g in range {
            self.stats.visited += 1;
            self.stats.groups += 1;
            if let Some(view) = self.options.viewport {
                let around = match &self.labels {
                    Some(labels) if self.options.whole_labels => &labels.groups,
                    _ => groups,
                };
                if !around.visible(g, self.camera, view) {
                    self.stats.culled += 1;
                    continue;
                }
            }
            if merge
                && depth < MAX_DEPTH
                && f64::from(groups.longest(g)) * self.options.lod_scale < collapse
            {
                self.stats.collapsed += 1;
                let held = self.cut_area(p, false, groups.rect(g));
                groups.draw(p, g, alpha);
                held.end(p);
                continue;
            }
            let span = groups.span(g);
            if span.leaf {
                self.in_order(p, &kids[span.range()], alpha, depth);
            } else {
                self.groups(p, kids, span.range(), alpha, depth);
            }
        }
    }

    /// Node `i` with all that is in it, in its own space.
    fn contents<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
        depth: usize,
    ) {
        if self.with_layer_effect(p, i, alpha) {
            return;
        }
        match self.prepared.turns.places(i) {
            None => self.once(p, i, c, alpha, depth),
            Some(places) => self.in_places(p, places, |e, p| e.once(p, i, c, alpha, depth)),
        }
    }

    /// The same in one of the places it is in, without its layer effect.
    fn once<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>, alpha: f32, depth: usize) {
        let (nodes, prepared) = (self.nodes, self.prepared);
        let n = &nodes[i];
        if prepared.blends.seals(i, self.detail()) {
            self.outer_shadows(p, i, c, alpha);
            self.sealed(p, i, c, alpha, |e, p| e.children(p, i, alpha, depth));
        } else {
            self.under(p, i, c, alpha);
            let has_children = !prepared.children[i].is_empty();
            if has_children && n.clip {
                self.clipped_children(p, i, c, alpha, depth);
            } else if has_children {
                self.children(p, i, alpha, depth);
            }
        }
        // Deliberately after descendants, outside this node's own clip.
        if n.strokes().next().is_some() {
            let held = self.cut_strokes(p, i, c);
            let camera = (self.camera, self.device_scale);
            let images = &Images::new(&self.resources.images, self.prepared, self.target());
            let paints = c.stroke_paints().flatten();
            self.stats.placeholders += paints.filter(|p| p.is_missing(images)).count();
            self.stats.layers += stroke::paint(p, n, c, images, alpha, camera);
            held.end(p);
        }
    }

    /// What node `i` paints under its children.
    fn under<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>, alpha: f32) {
        self.outer_shadows(p, i, c, alpha);
        if !self.nodes[i].cast_shadows().is_empty() {
            self.cast_shadows(p, i, c, alpha);
        }
        self.own(p, i, c, alpha);
    }

    /// [`Encoder::under`] without its outer shadows.
    fn own<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>, alpha: f32) {
        let n = &self.nodes[i];
        // A container without a look of its own has nothing to cut here.
        let paints = matches!(n.kind.as_str(), "text" | "image" | "vector")
            || c.fills().any(|fill| fill.is_visible())
            || n.shadow.iter().any(|s| s.inset)
            || n.backdrop().is_some();
        if !paints {
            return;
        }
        if self.prepared.blends.own(i) != Own::Plain {
            self.own_blended(p, i, c, alpha);
            return;
        }
        let held = self.cut_own(p, i, c);
        let filled = self.backdrop(p, i, c, alpha);
        if n.kind != "text" && !filled {
            let b = geometry::rect(&n.bounds);
            let images = &Images::new(&self.resources.images, self.prepared, self.target());
            // One that blends is only here when it does so in the picture of what is behind the node. Until that is
            // there it is left out: over what is there now it would be a plate in its own color.
            for fill in c.fills().filter(|fill| fill.blend.is_normal()) {
                self.stats.placeholders += usize::from(fill.is_missing(images));
                let brushes = fill.brushes(b, alpha, images);
                self.stats.layers += brushes.paint(p, |p, _| p.fill_path(c.path()));
            }
        }
        self.content(p, i, c, alpha);
        self.stats.layers += shadow::paint(p, n, c, alpha, true, self.shadows(i));
        held.end(p);
    }

    /// The text, image or vector of node `i`, over its fills.
    fn content<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>, alpha: f32) {
        let n = &self.nodes[i];
        let (target, view) = (self.target(), self.lines_in_view(n));
        match n.kind.as_str() {
            "text" => match n
                .font_id
                .as_ref()
                .and_then(|f| self.resources.fonts.get_mut(f))
            {
                Some(_) if self.options.is_greek(n, self.device_scale) => {
                    let band = self.prepared.bands.get(i, n);
                    self.stats.greeked += text::greek(p, n, c, alpha, band);
                }
                Some(font) => {
                    let images = &Images::new(&self.resources.images, self.prepared, target);
                    let paints = std::iter::once(c.fill()).chain(c.text().0);
                    self.stats.placeholders += paints.filter(|p| p.is_missing(images)).count();
                    let drawing = text::Drawing {
                        images,
                        alpha,
                        camera: self.camera,
                        screen: self.screen,
                        view,
                    };
                    let drawn = text::paint(p, n, c, font, drawing);
                    self.stats.glyphs += drawn.glyphs;
                    self.stats.layers += drawn.layers;
                }
                None => self.placeholder(p, n, c, alpha),
            },
            "image" => match n.image().and_then(|key| self.resources.images.get(&*key)) {
                Some(image) => {
                    let direct = self.is_direct(i);
                    self.stats.layers += image::draw(p, n, c.path(), image, alpha, direct);
                }
                None => self.placeholder(p, n, c, alpha),
            },
            "vector" => {
                if let Some(vector) = self.prepared.vectors.get(i) {
                    let b = geometry::rect(&n.bounds);
                    let images = &self.resources.images;
                    let images = &Images::new(images, self.prepared, self.target());
                    self.stats.placeholders += usize::from(vector.is_missing(images));
                    self.stats.layers += vector.paint(p, b, alpha, self.camera, images);
                }
            }
            _ => {}
        }
    }

    /// What is seen, scene px, where that says which lines of the text `n` need their decoration. One
    /// line is in view when its text is.
    fn lines_in_view(&self, n: &SceneNode) -> Option<Rect> {
        match n.decoration.is_some() && n.lines.len() > 1 {
            true => self.view(),
            false => None,
        }
    }

    /// What is seen, in the space that the camera is for.
    fn view(&self) -> Option<Rect> {
        let view = self.options.viewport?;
        Some(self.camera.inverse().transform_rect_bbox(view))
    }

    /// How small a subtree has to be for its stand-in.
    fn detail(&self) -> Detail {
        Detail {
            collapse: self.options.collapse_below_px,
            scale: self.options.lod_scale,
        }
    }

    fn placeholder<P: Painter>(&mut self, p: &mut P, n: &SceneNode, c: Cached<'_>, alpha: f32) {
        self.stats.placeholders += 1;
        image::placeholder(p, n, c.path(), alpha);
    }
}
