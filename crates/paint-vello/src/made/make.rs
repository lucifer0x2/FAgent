//! Drawing the pictures.
use super::growing::{self, Ramp};
use super::room::{finest, growing_scale, scale, Tiles, FINENESS, FINEST, LARGEST};
use super::sampled::Sampled;
use super::texture::Grid;
use super::{brush, drawn, glass, screen, shrink, texture};
use super::{Level, Making, Picture, Shelf, Slot, Try};
use crate::effects::{bent, Cell, Growing, Item, Recipe, Step};
use crate::encode::{EncodeOptions, Encoder};
use crate::paint::FAINTEST;
use crate::prepared::Prepared;
use crate::resources::{pixmap_source, Resources};
use crate::{blend, cull};
use crate::{color, geometry};
use fagent_layout::{luminance, BlendMode, Glass, MadePaint, PatternOffset, SceneNode};
use std::sync::Arc;
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_common::kurbo::{Affine, Point, Rect};
use vello_common::paint::ImageSource;
use vello_common::peniko::{Color, Extend, ImageAlphaType};

/// What drawing a blur as an image adds to its variance, in pixels²: half of it comes from the
/// pixels' own size and from what is between them.
const SPREAD: f64 = 0.25;

/// Of a blur that changes nothing, px.
const SHARP: f64 = 0.01;

/// The pixels of a picture with edges begin and end at multiples of so many, counted from the corner
/// of its node, so that those of the smaller ones do too: they are px, and stay sharp.
pub(super) const WHOLE: usize = 8;

/// The longest side of the smallest one of a picture. That of a tile is one pixel, its mean color, that of
/// noise has grains that can still be seen.
const SMALLEST: u32 = 8;

/// How fine a picture may be.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fine {
    /// Its pixels.
    pub most: f64,
    /// Pixels per px of what shows through a glass or a blur that grows.
    pub glass: f64,
}

impl Fine {
    /// Pixels of one that shows something of the scene.
    fn largest(self) -> f64 {
        LARGEST.min(self.most)
    }
}

/// Premultiplied RGBA8, its width and height, and what it covers.
pub(crate) type Drawn = (Vec<u8>, (u32, u32), Rect);

impl Prepared {
    /// Makes the pictures that a draw with `seen`, its camera and options, needs and does not have,
    /// or all of them without one. Pictures that others show are made before those. `more` is asked
    /// before each one; once it says no, the others are left for the next call. `nodes` is the list
    /// this was built from.
    pub fn make(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        shelf: &mut dyn Shelf,
        seen: Option<(Affine, &EncodeOptions)>,
        more: &mut dyn FnMut() -> bool,
    ) -> Making {
        let mut making = Making::default();
        let items = &self.effects.items;
        if items.is_empty() {
            return making;
        }
        let (made, id) = (&self.effects.made, shelf.id());
        made.with(|made| {
            if made.shelf != id {
                made.clear();
                made.shelf = id;
            }
            made.slots.resize_with(items.len(), Slot::default);
        });
        resources.on_cpu(|resources| {
            let missing = self.missing.key(nodes, resources);
            // Some have neither texts nor images.
            let missing = |k: usize| match items[k].recipe {
                Recipe::Drawn(_) => 0,
                _ => missing,
            };
            let (wants, most) = (&self.wants(nodes).0, self.most(nodes));
            let fine = Fine {
                most,
                glass: FINEST,
            };
            let now = |k: usize| Try {
                missing: missing(k),
                // As it would be alone, if that is less.
                pixels: if wants[k] > most { most } else { f64::INFINITY },
                within: FINEST,
            };
            let is_tried = |k: usize| made.is_tried(k, now(k));
            let mut needed: Vec<bool> = items
                .iter()
                .enumerate()
                .map(|(k, item)| !is_tried(k) && self.is_seen(item, seen))
                .collect();
            if needed.contains(&true) {
                resources.halve(&self.copied_images(nodes));
            }
            for k in (0..items.len())
                .rev()
                .filter(|&k| needed[k])
                .collect::<Vec<_>>()
            {
                self.need(k, &is_tried, &mut needed);
            }
            for (k, item) in items.iter().enumerate().filter(|&(k, _)| needed[k]) {
                if !more() {
                    making.left = true;
                    break;
                }
                let picture = self.in_all_sizes(nodes, resources, item, fine, shelf);
                let picture = picture.unwrap_or_else(|error| {
                    making.failed = Some(error);
                    None
                });
                let picture = picture.map(Arc::new);
                let like = now(k);
                let changes = made.with(|made| {
                    let slot = &mut made.slots[k];
                    slot.tried = Some(like);
                    let last = slot.last.take();
                    let changes = picture.is_some() || last.is_some();
                    slot.picture = picture.or(slot.picture.take());
                    changes
                });
                if changes {
                    making.shown.push(item.seen);
                }
            }
        });
        making
    }

    /// The picture of `item` in all its sizes, on `shelf`; `None` when there is nothing to see.
    pub(super) fn in_all_sizes(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        fine: Fine,
        shelf: &mut dyn Shelf,
    ) -> Result<Option<Picture>, String> {
        let Some((rgba, size, area)) = self.picture(nodes, resources, item, fine) else {
            return Ok(None);
        };
        let extend = match item.recipe {
            Recipe::Tile(cell) => self.tiles(nodes, item, cell, fine.most).extend,
            _ => [Extend::Repeat; 2],
        };
        Ok(Some(Picture {
            levels: Arc::new(levels(item, smallest(item, fine), rgba, size, shelf)?),
            area,
            extend,
        }))
    }

    /// Marks what picture `k` shows and is not there yet.
    pub(super) fn need(&self, k: usize, is_tried: &dyn Fn(usize) -> bool, needed: &mut [bool]) {
        for &other in &self.effects.items[k].within {
            if !needed[other] && !is_tried(other) {
                needed[other] = true;
                self.need(other, is_tried, needed);
            }
        }
    }

    /// Whether a draw with `seen` comes to `item`.
    pub(super) fn is_seen(&self, item: &Item, seen: Option<(Affine, &EncodeOptions)>) -> bool {
        let Some((camera, options)) = seen else {
            return true;
        };
        // What is in the picture of a tile is only needed for that.
        if item.tile.is_some() && !item.recipe.is_paint() {
            return false;
        }
        let view = options.viewport;
        if view.is_some_and(|view| !cull::visible(item.seen, camera, view)) {
            return false;
        }
        if let Recipe::Drawn(MadePaint::Noise { size, .. }) = &item.recipe {
            if f64::from(*size) * crate::encode::device_scale(camera) < FAINTEST {
                return false;
            }
        }
        let collapse = options.collapse_below_px;
        let small = |&i: &usize| f64::from(self.lod.longest(i)) * options.lod_scale < collapse;
        collapse <= 0.0
            || match item.recipe.is_paint() {
                true => !item.users.iter().all(small),
                false => !item.path.iter().any(small),
            }
    }

    fn picture(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        fine: Fine,
    ) -> Option<Drawn> {
        let mut drawn = match &item.recipe {
            Recipe::Blur(sigma) | Recipe::BackdropBlur(sigma) => {
                let most = fine.largest();
                self.blurred(nodes, resources, item, item.display, *sigma, most)
            }
            Recipe::GrowingBackdropBlur(growing) => {
                self.growing(nodes, resources, item, growing, fine)
            }
            Recipe::Glass(glass) => self.glass(nodes, resources, item, glass, fine),
            Recipe::Steps(steps) => self.stepped(nodes, resources, item, steps, fine),
            Recipe::Tile(cell) => Some(self.tile(nodes, resources, item, *cell, fine)),
            Recipe::Luminance => self.luminance(nodes, resources, item, fine),
            Recipe::Drawn(paint) => square(paint, fine.most),
        }?;
        if item.filled {
            let lookup = self.cached(item.node, &nodes[item.node]);
            let fills = lookup.get().fills();
            let fills = fills.filter_map(|fill| Some((fill.solid?, fill.blend)));
            fill(&mut drawn, &fills.collect::<Vec<_>>())?;
        }
        Some(drawn)
    }

    /// `shown`, a part of the node or of what is behind it, with a standard deviation of `sigma`, in `most`
    /// pixels.
    fn blurred(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        shown: Rect,
        sigma: f64,
        most: f64,
    ) -> Option<Drawn> {
        let reach = Step::Blur(sigma).reach();
        let mut from = shown.inflate(reach, reach);
        if !item.recipe.is_backdrop() {
            // Nothing is around the layer.
            from = from.intersect(self.painted(item.node));
        }
        let scale = scale(from, FINENESS / sigma, most);
        let from = Canvas::over(from, scale);
        resources.picture_begins(scale);
        // In pixels it is `FINENESS`, or less for the finest and the largest.
        let blur = blur(sharper(sigma, SPREAD / (scale * scale)));
        let frame = frame(nodes, item);
        let seen = item.outward(from.area);
        let whole = !item.recipe.is_backdrop() || frame.contains_rect(seen);
        let rgba = if whole {
            self.layer(nodes, resources, &from, item, Some(blur))
        } else {
            // What is in the frame, in the space of that, and mirrored at its edges.
            let inside = Canvas::fitting(seen.intersect(frame), scale)?;
            let sharp = self.drawn(nodes, resources, &inside, item, (inside.camera(), None));
            let turn = item.turn.map(|turn| turn.inverse());
            from.filtered_from(sharp, &inside, turn, Extend::Reflect, blur)?
        };
        from.cut(&rgba, shown, 1)
    }

    /// Of what is behind the node. Where that is not blurred there is nothing: it is seen itself.
    fn growing(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        growing: &Growing,
        fine: Fine,
    ) -> Option<Drawn> {
        let bounds = geometry::rect(&nodes[item.node].bounds);
        let wanted = growing_scale(growing.finest());
        let scale = finest(item.display, fine.glass, fine.largest()).min(wanted);
        let canvas = Canvas::aligned(item.display, bounds.origin(), scale);
        let ramp = Ramp::new(growing, bounds);
        let blurred = &mut |sigma: f64, shown| {
            let sigma = sharper(sigma, SPREAD / (scale * scale));
            (sigma > 0.0).then(|| self.blurred(nodes, resources, item, shown, sigma, LARGEST))?
        };
        let rgba = growing::mixed(&canvas, &ramp, blurred);
        canvas.cut(&rgba, item.display, WHOLE)
    }

    fn glass(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        glass: &Glass,
        fine: Fine,
    ) -> Option<Drawn> {
        let n = &nodes[item.node];
        let bounds = geometry::rect(&n.bounds);
        let scale = finest(item.display, fine.glass, fine.largest());
        let canvas = Canvas::aligned(item.display, bounds.origin(), scale);
        let [.., furthest] = bent(glass);
        let seen = item.display.inflate(furthest, furthest);
        let seen = seen.intersect(bounds).intersect(item.root);
        // Turned, its box may have corners beyond the root frame, where that is mirrored.
        let beyond = item.turn.is_some() && !frame(nodes, item).contains_rect(item.outward(seen));
        let behind = if glass.radius > 0.0 {
            self.blurred(nodes, resources, item, seen, glass.radius.into(), LARGEST)
        } else if glass.bends() && beyond {
            self.blurred(nodes, resources, item, seen, SHARP, LARGEST)
        } else if glass.bends() {
            let sharp = Canvas::fitting(seen, scale)?;
            resources.picture_begins(scale);
            let rgba = self.layer(nodes, resources, &sharp, item, None);
            Some((rgba, sharp.pixels_of(), sharp.area))
        } else {
            None
        };
        let behind = behind.map(Sampled::new);
        let is_coarse = scale < finest(item.display, FINEST, fine.largest());
        let rgba = glass::seen(
            &canvas,
            (bounds, geometry::corners(n)),
            glass,
            behind.as_ref(),
            is_coarse,
        );
        canvas.cut(&rgba, item.display, WHOLE)
    }

    /// What `item` is made from, on `canvas`, which is in the space of its node, and through `blur`.
    fn layer(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        canvas: &Canvas,
        item: &Item,
        blur: Option<Filter>,
    ) -> Vec<u8> {
        // What is behind it is drawn from the root frame on.
        let turn = item.turn.filter(|_| item.recipe.is_backdrop());
        let camera = turn.map_or(canvas.camera(), |turn| canvas.camera() * turn.inverse());
        self.drawn(nodes, resources, canvas, item, (camera, blur))
    }

    /// The same with the camera that [`Encoder::picture_of`] wants.
    fn drawn(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        canvas: &Canvas,
        item: &Item,
        (camera, blur): (Affine, Option<Filter>),
    ) -> Vec<u8> {
        let mut context = canvas.context();
        context.set_transform(canvas.camera());
        let blurred = blur.is_some();
        if let Some(blur) = blur {
            context.push_filter_layer(blur);
        }
        let mut encoder = self.encoder(nodes, resources, canvas, camera);
        encoder.picture_of(&mut context, item);
        if blurred {
            context.pop_layer();
        }
        canvas.pixels(context)
    }

    fn encoder<'a>(
        &'a self,
        nodes: &'a [SceneNode],
        resources: &'a mut Resources,
        canvas: &Canvas,
        camera: Affine,
    ) -> Encoder<'a> {
        let options = EncodeOptions {
            viewport: Some(canvas.device()),
            ..EncodeOptions::default()
        };
        let mut encoder = Encoder::new(nodes, self, resources, camera, options);
        encoder.on_cpu = true;
        encoder
    }

    /// Of the node after `steps`.
    fn stepped(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        steps: &[Step],
        fine: Fine,
    ) -> Option<Drawn> {
        let corner = geometry::rect(&nodes[item.node].bounds).origin();
        let from = self.source(item);
        let scale = finest(from, FINEST, fine.largest());
        let canvas = Canvas::aligned(from, corner, scale);
        resources.picture_begins(scale);
        let mut rgba = self.layer(nodes, resources, &canvas, item, None);
        let grid = canvas.grid(corner);
        let width = usize::from(canvas.size.0);
        for step in steps {
            rgba = match step {
                Step::Blur(sigma) => canvas.filtered(rgba, &canvas, Extend::Pad, blur(*sigma))?,
                Step::GrowingBlur(growing) => {
                    let ramp = Ramp::new(growing, geometry::rect(&nodes[item.node].bounds));
                    let mut halves = Halves::new(rgba, &canvas);
                    growing::mixed(&canvas, &ramp, &mut |sigma, shown| {
                        halves.blurred(sigma, shown)
                    })
                }
                Step::Texture { size, radius } => {
                    texture::rough(&rgba, width, grid, *size, *radius)
                }
                Step::Halftone { size, colors } => {
                    screen::halftone(&rgba, width, grid, *size, *colors)
                }
                Step::Dither { size, colors } => screen::dither(&rgba, width, grid, *size, colors),
            };
        }
        canvas.cut(&rgba, item.display, WHOLE)
    }

    /// Of a mask: its luminance as alpha.
    fn luminance(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        fine: Fine,
    ) -> Option<Drawn> {
        let from = self.source(item);
        let scale = finest(from, FINEST, fine.largest());
        // Its pixels are those of the frame where that is drawn at the same scale.
        let canvas = Canvas::aligned(from, Point::ORIGIN, scale);
        resources.picture_begins(scale);
        let mut rgba = self.layer(nodes, resources, &canvas, item, None);
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let [r, g, b, _] = pixel.map(f32::from);
            *pixel = [0, 0, 0, luminance([r, g, b]).round() as u8];
        }
        canvas.cut(&rgba, item.display, WHOLE)
    }

    /// What [`Prepared::tiles`] says of the node.
    fn tile(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
        cell: Cell,
        fine: Fine,
    ) -> Drawn {
        let b = geometry::rect(&nodes[item.node].bounds);
        let step = |side: f64| side * cell.scale + cell.gap;
        let (width, height) = (step(b.width()), step(b.height()));
        let Tiles { area, size, .. } = self.tiles(nodes, item, cell, fine.most);
        let canvas = Canvas { area, size };
        let places: &[(f64, f64)] = match cell.offset {
            None => &[(0.0, 0.0)],
            Some(PatternOffset::Row) => &[(0.0, 0.0), (0.5, 1.0), (-0.5, 1.0)],
            Some(PatternOffset::Column) => &[(0.0, 0.0), (1.0, 0.5), (1.0, -0.5)],
        };
        resources.picture_begins(canvas.scale().0 * cell.scale);
        let mut context = canvas.context();
        for (column, row) in places {
            let camera = canvas.camera()
                * Affine::translate((column * width, row * height))
                * Affine::scale(cell.scale)
                * Affine::translate(-b.origin().to_vec2());
            let mut encoder = self.encoder(nodes, resources, &canvas, camera);
            encoder.tile_of(&mut context, item.node);
        }
        let (width, height) = canvas.size;
        let rgba = canvas.pixels(context);
        (rgba, (width.into(), height.into()), area)
    }
}

/// The longest side of the smallest one of the picture of `item`.
pub(super) fn smallest(item: &Item, fine: Fine) -> u32 {
    match &item.recipe {
        Recipe::Steps(_)
        | Recipe::GrowingBackdropBlur(_)
        | Recipe::Glass(_)
        | Recipe::Luminance => SMALLEST,
        Recipe::Tile(_) => 1,
        Recipe::Drawn(MadePaint::Noise { size, .. }) => {
            drawn::noise_smallest((*size).into(), fine.most)
        }
        // Nothing in it is as small as a pixel.
        _ => u32::MAX,
    }
}

/// Puts the picture of `item` on `shelf`, and the smaller ones of it that it is drawn from further away.
fn levels(
    item: &Item,
    smallest: u32,
    mut rgba: Vec<u8>,
    (mut width, mut height): (u32, u32),
    shelf: &mut dyn Shelf,
) -> Result<Vec<Level>, String> {
    let mut levels = Vec::new();
    loop {
        let next = (width.max(height) > smallest).then(|| shrink::half(&rgba, width, height));
        let pixels = item.shown_in_another.then(|| rgba.clone());
        let (image, keep) = shelf.put(rgba.into(), width, height)?;
        let has_pixels = matches!(image.source, ImageSource::Pixmap(_));
        let pixels = pixels.filter(|_| !has_pixels);
        levels.push(Level {
            image,
            pixels: pixels.and_then(|rgba| pixmap_source(rgba, width, height).ok()),
            _keep: keep,
        });
        match next {
            Some(next) => (rgba, width, height) = next,
            None => return Ok(levels),
        }
    }
}

/// The picture of a paint that shows nothing of the scene. Of noise it covers the tile, of a mesh a box
/// of 1 × 1. It has at most about `most` pixels.
pub(crate) fn square(paint: &MadePaint, most: f64) -> Option<Drawn> {
    let (rgba, side, length) = match paint {
        MadePaint::Noise {
            size,
            density,
            colors,
            seed,
        } => {
            let colors: Vec<_> = colors.iter().map(|c| color::parse(c)).collect();
            let (rgba, side) = drawn::noise((*size).into(), *density, &colors, *seed, most);
            (rgba, side, drawn::noise_side((*size).into(), most))
        }
        MadePaint::Mesh { points } => {
            let points = points.iter().filter_map(|(x, y, color)| {
                Some((f64::from(*x), f64::from(*y), color::parse(color)?))
            });
            let (rgba, side) = drawn::mesh(&points.collect::<Vec<_>>(), most);
            (rgba, side, 1.0)
        }
        MadePaint::Pattern { .. } => return None,
    };
    Some((rgba, (side, side), Rect::new(0.0, 0.0, length, length)))
}

/// The box of the root frame that `item` is in, in the space of that.
fn frame(nodes: &[SceneNode], item: &Item) -> Rect {
    let root = item.path.first();
    root.map_or(item.root, |&root| geometry::rect(&nodes[root].bounds))
}

/// Puts `fills` over `drawn`, one after the other.
fn fill((rgba, size, _): &mut Drawn, fills: &[(Color, BlendMode)]) -> Option<()> {
    if fills.iter().any(|(_, mode)| !mode.is_normal()) {
        *rgba = blended(std::mem::take(rgba), *size, fills)?;
        return Some(());
    }
    let colors = fills.iter().map(|(color, _)| *color);
    let over = colors.fold([0.0; 4], |under: [f32; 4], color| {
        let over = color.premultiply().components;
        std::array::from_fn(|k| over[k] + under[k] * (1.0 - over[3]))
    });
    let through = 1.0 - over[3];
    for pixel in rgba.as_chunks_mut::<4>().0 {
        for (value, over) in pixel.iter_mut().zip(over) {
            *value = (f32::from(*value) * through + over * 255.0).round() as u8;
        }
    }
    Some(())
}

/// The same where some of them blend, as the layers of a board do it.
fn blended(
    rgba: Vec<u8>,
    (width, height): (u32, u32),
    fills: &[(Color, BlendMode)],
) -> Option<Vec<u8>> {
    let size = (width as u16, height as u16);
    let area = Rect::new(0.0, 0.0, width.into(), height.into());
    let canvas = Canvas { area, size };
    let image = pixmap_source(rgba, width, height).ok()?;
    let mut context = canvas.context();
    context.set_paint(brush(&image, area, [Extend::Pad; 2], 1.0).0);
    context.fill_rect(&area);
    for &(color, mode) in fills {
        let mode = blend::layer_mode(mode);
        if let Some(mode) = mode {
            context.push_blend_layer(mode);
        }
        context.set_paint(color);
        context.fill_rect(&area);
        if mode.is_some() {
            context.pop_layer();
        }
    }
    Some(canvas.pixels(context))
}

/// The deviation of a blur that something else adds `spread` to, which is a variance.
fn sharper(sigma: f64, spread: f64) -> f64 {
    let variance = sigma * sigma;
    (variance - spread).max(0.25 * variance).sqrt()
}

fn blur(sigma: f64) -> Filter {
    Filter::from_primitive(FilterPrimitive::gaussian_blur(sigma as f32, EdgeMode::None))
}

/// Pixels, and smaller and smaller pictures of them for blurs that are wider and wider or the other way
/// round.
struct Halves(Vec<(Vec<u8>, Canvas)>);

impl Halves {
    fn new(rgba: Vec<u8>, canvas: &Canvas) -> Self {
        Self(vec![(rgba, *canvas)])
    }

    /// `shown` with a standard deviation of `sigma`, or as it is.
    fn blurred(&mut self, sigma: f64, shown: Rect) -> Option<Drawn> {
        let mut i = 0;
        while self.0[i].1.scale().0 * sigma >= 2.0 * FINENESS {
            if i + 1 == self.0.len() {
                let (rgba, canvas) = &self.0[i];
                let (width, height) = canvas.pixels_of();
                let (half, width, height) = shrink::half(rgba, width, height);
                let size = (width as u16, height as u16);
                let area = canvas.area;
                self.0.push((half, Canvas { area, size }));
            }
            i += 1;
        }
        let (rgba, canvas) = &self.0[i];
        if sigma <= 0.0 {
            return canvas.cut(rgba, shown, 1);
        }
        let reach = Step::Blur(sigma).reach();
        let (rgba, (width, height), area) = canvas.cut(rgba, shown.inflate(reach, reach), 1)?;
        let part = Canvas {
            area,
            size: (width as u16, height as u16),
        };
        // Halving spreads a little as well, and the picture that this goes into is drawn as one too.
        let pixel = canvas.scale().0.recip().powi(2);
        let own = self.0[0].1.scale().0.recip().powi(2);
        let spread = SPREAD * (pixel + own) + (pixel - own) / 12.0;
        let rgba = part.filtered(rgba, &part, Extend::Pad, blur(sharper(sigma, spread)))?;
        part.cut(&rgba, shown, 1)
    }
}

/// What a picture is drawn on.
#[derive(Clone, Copy)]
pub(super) struct Canvas {
    /// What it covers, scene px: whole pixels.
    pub area: Rect,
    size: (u16, u16),
}

impl Canvas {
    /// Holds all of `area`, at `scale`.
    fn over(area: Rect, scale: f64) -> Self {
        let side = |length: f64| (length * scale).ceil().clamp(1.0, f64::from(u16::MAX));
        let (width, height) = (side(area.width()), side(area.height()));
        let far = (area.x0 + width / scale, area.y0 + height / scale);
        Self {
            area: Rect::new(area.x0, area.y0, far.0, far.1),
            size: (width as u16, height as u16),
        }
    }

    /// Holds all of `area`, at `scale`, and begins and ends [`WHOLE`] pixels or a multiple of that
    /// from `corner`.
    fn aligned(area: Rect, corner: Point, scale: f64) -> Self {
        let whole = WHOLE as f64 / scale;
        let area = area - corner.to_vec2();
        let down = |v: f64| (v / whole + 1e-6).floor() * whole;
        let up = |v: f64| (v / whole - 1e-6).ceil() * whole;
        let area = Rect::new(down(area.x0), down(area.y0), up(area.x1), up(area.y1));
        let side = |length: f64| (length * scale).round().clamp(1.0, f64::from(u16::MAX));
        Self {
            area: area + corner.to_vec2(),
            size: (side(area.width()) as u16, side(area.height()) as u16),
        }
    }

    /// Ends with `area` on every side, at about `scale`.
    fn fitting(area: Rect, scale: f64) -> Option<Self> {
        let whole = area.width() > 0.0 && area.height() > 0.0;
        let size = Self::over(area, scale).size;
        whole.then_some(Self { area, size })
    }

    pub fn scale(&self) -> (f64, f64) {
        let (width, height) = self.size;
        (
            f64::from(width) / self.area.width(),
            f64::from(height) / self.area.height(),
        )
    }

    fn camera(&self) -> Affine {
        let (x, y) = self.scale();
        Affine::scale_non_uniform(x, y) * Affine::translate(-self.area.origin().to_vec2())
    }

    /// Its width and height, as those of a picture.
    pub fn pixels_of(&self) -> (u32, u32) {
        (self.size.0.into(), self.size.1.into())
    }

    fn device(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.0.into(), self.size.1.into())
    }

    /// Its pixels, counted from `corner`.
    pub fn grid(&self, corner: Point) -> Grid {
        let (x, y) = self.scale();
        let from = self.area.origin() - corner;
        Grid {
            from: [from.x, from.y],
            pixel: [1.0 / x, 1.0 / y],
        }
    }

    fn context(&self) -> vello_cpu::RenderContext {
        vello_cpu::RenderContext::new(self.size.0, self.size.1)
    }

    fn pixels(&self, mut context: vello_cpu::RenderContext) -> Vec<u8> {
        context.flush();
        let mut pixmap = vello_cpu::Pixmap::new(self.size.0, self.size.1);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied)
    }

    /// The pixels of `rgba`, which were drawn on `from` and go on beyond that as `extend` says,
    /// through `filter`.
    fn filtered(
        &self,
        rgba: Vec<u8>,
        from: &Self,
        extend: Extend,
        filter: Filter,
    ) -> Option<Vec<u8>> {
        self.filtered_from(rgba, from, None, extend, filter)
    }

    /// The same when `from` is in another space, from which `turn` leads into this one.
    fn filtered_from(
        &self,
        rgba: Vec<u8>,
        from: &Self,
        turn: Option<Affine>,
        extend: Extend,
        filter: Filter,
    ) -> Option<Vec<u8>> {
        let (width, height) = from.size;
        let sharp = pixmap_source(rgba, width.into(), height.into()).ok()?;
        let (paint, at) = brush(&sharp, from.area, [extend; 2], 1.0);
        let at = turn.map_or(at, |turn| turn * at);
        let mut context = self.context();
        context.set_transform(self.camera());
        context.push_filter_layer(filter);
        context.set_paint(paint);
        context.set_paint_transform(at);
        context.fill_rect(&self.area);
        context.pop_layer();
        Some(self.pixels(context))
    }

    /// The pixels of `rgba` that drawing `shown` needs: with those around it, which are in between
    /// at its edges, and from one multiple of `whole` to another.
    fn cut(&self, rgba: &[u8], shown: Rect, whole: usize) -> Option<Drawn> {
        let (x, y) = self.scale();
        let range = |from: f64, to: f64, side: u16| {
            let first = (from.floor() - 1.0).max(0.0) as usize / whole * whole;
            let end = ((to.ceil() + 1.0).max(0.0) as usize).next_multiple_of(whole);
            let end = end.min(side.into());
            first..end.max(first)
        };
        let shown = self.camera().transform_rect_bbox(shown);
        let columns = range(shown.x0, shown.x1, self.size.0);
        let rows = range(shown.y0, shown.y1, self.size.1);
        if columns.is_empty() || rows.is_empty() {
            return None;
        }
        let at = |row: usize, column: usize| (row * usize::from(self.size.0) + column) * 4;
        let lines = rows
            .clone()
            .map(|row| at(row, columns.start)..at(row, columns.end));
        let cut: Vec<u8> = lines.flat_map(|line| &rgba[line]).copied().collect();
        let (left, top) = (columns.start as f64 / x, rows.start as f64 / y);
        let origin = self.area.origin() + (left, top);
        let size = (columns.len() as f64 / x, rows.len() as f64 / y);
        let size = (size, (columns.len() as u32, rows.len() as u32));
        Some((cut, size.1, Rect::from_origin_size(origin, size.0)))
    }
}
