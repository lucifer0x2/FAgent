//! Drawing the pictures.
use super::{brush, Making, Picture, Shelf};
use crate::cull;
use crate::effects::{Item, Recipe};
use crate::encode::{EncodeOptions, Encoder};
use crate::prepared::Prepared;
use crate::resources::{pixmap_source, Resources};
use fagent_layout::{luminance, SceneNode};
use std::sync::Arc;
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_common::kurbo::{Affine, Rect};
use vello_common::paint::ImageSource;
use vello_common::peniko::{Color, Extend, ImageAlphaType};

/// Pixels of a picture for one standard deviation of its blur.
const FINENESS: f64 = 3.0;

/// What drawing a blur as an image adds to its variance, in pixels²: half of it comes from the
/// pixels' own size and from what is between them.
const SPREAD: f64 = 0.25;

/// Pixels per px, of blurs too fine to need more.
const FINEST: f64 = 2.0;

/// Pixels of one picture, and the longest side of it that every backend can have. A larger one is
/// made coarser.
const LARGEST: f64 = 1_000_000.0;
const LONGEST: f64 = 4096.0;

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
                made.pictures.clear();
                made.shelf = id;
            }
            made.pictures.resize(items.len(), None);
        });
        resources.on_cpu(|resources| {
            let missing = self.missing.key(nodes, resources);
            let is_new = |k: usize| made.get(k).is_some_and(|p| p.missing == missing);
            let mut needed: Vec<bool> = items
                .iter()
                .enumerate()
                .map(|(k, item)| !is_new(k) && self.is_seen(item, seen))
                .collect();
            if needed.contains(&true) {
                resources.halve(&self.copied_images(nodes));
            }
            for k in (0..items.len())
                .rev()
                .filter(|&k| needed[k])
                .collect::<Vec<_>>()
            {
                self.need(k, &is_new, &mut needed);
            }
            for (k, item) in items.iter().enumerate().filter(|&(k, _)| needed[k]) {
                if !more() {
                    making.left = true;
                    break;
                }
                let Some((rgba, (width, height), area)) = self.picture(nodes, resources, item)
                else {
                    continue;
                };
                let pixels = item.shown_in_another.then(|| rgba.clone());
                let (image, keep) = match shelf.put(rgba, width, height) {
                    Ok(put) => put,
                    Err(error) => {
                        making.failed = Some(error);
                        continue;
                    }
                };
                let has_pixels = matches!(image.source, ImageSource::Pixmap(_));
                let pixels = pixels.filter(|_| !has_pixels);
                let picture = Picture {
                    image,
                    pixels: pixels.and_then(|rgba| pixmap_source(rgba, width, height).ok()),
                    area,
                    missing,
                    _keep: keep,
                };
                made.with(|made| made.pictures[k] = Some(Arc::new(picture)));
                making.shown.push(item.display);
            }
        });
        making
    }

    /// Marks what picture `k` shows and is not there yet.
    fn need(&self, k: usize, is_new: &dyn Fn(usize) -> bool, needed: &mut [bool]) {
        for &other in &self.effects.items[k].within {
            if !needed[other] && !is_new(other) {
                needed[other] = true;
                self.need(other, is_new, needed);
            }
        }
    }

    /// Whether a draw with `seen` comes to `item`.
    fn is_seen(&self, item: &Item, seen: Option<(Affine, &EncodeOptions)>) -> bool {
        let Some((camera, options)) = seen else {
            return true;
        };
        let view = options.viewport;
        if view.is_some_and(|view| !cull::visible(item.display, camera, view)) {
            return false;
        }
        let collapse = options.collapse_below_px;
        let small = |&i: &usize| f64::from(self.lod.longest(i)) * options.lod_scale < collapse;
        collapse <= 0.0 || !item.path.iter().any(small)
    }

    /// Premultiplied RGBA8, its width and height, and what it covers.
    fn picture(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
    ) -> Option<(Vec<u8>, (u32, u32), Rect)> {
        let sigma = match item.recipe {
            Recipe::Blur(sigma) | Recipe::BackdropBlur(sigma) => sigma,
            Recipe::Luminance => return self.luminance(nodes, resources, item),
        };
        let mut from = item.source();
        if !item.recipe.is_backdrop() {
            // Nothing is around the layer.
            from = from.intersect(self.painted(item.node));
        }
        let scale = scale(from, FINENESS / sigma);
        let from = Canvas::over(from, scale);
        resources.picture_begins(scale);
        let behind = |resources: &mut Resources, canvas: &Canvas, blur: Option<Filter>| {
            let mut context = canvas.context();
            context.set_transform(canvas.camera());
            let blurred = blur.is_some();
            if let Some(blur) = blur {
                context.push_filter_layer(blur);
            }
            let options = EncodeOptions {
                viewport: Some(canvas.device()),
                ..EncodeOptions::default()
            };
            let mut encoder = Encoder::new(nodes, self, resources, canvas.camera(), options);
            encoder.on_cpu = true;
            encoder.picture_of(&mut context, item);
            if blurred {
                context.pop_layer();
            }
            canvas.pixels(context)
        };
        // In pixels it is `FINENESS`, or less for the finest and the largest.
        let pixels = (sigma * scale).max(1e-3);
        let sharper = (1.0 - SPREAD / (pixels * pixels)).max(0.25).sqrt();
        let blur = blur(sigma * sharper);
        let whole = !item.recipe.is_backdrop() || item.root.contains_rect(from.area);
        let rgba = if whole {
            behind(resources, &from, Some(blur))
        } else {
            // What is in the frame, and that mirrored at its edges.
            let inside = Canvas::fitting(from.area.intersect(item.root), scale)?;
            let sharp = behind(resources, &inside, None);
            let (width, height) = inside.size;
            let sharp = pixmap_source(sharp, width.into(), height.into()).ok()?;
            let (paint, at) = brush(&sharp, inside.area, Extend::Reflect, 1.0);
            let mut context = from.context();
            context.set_transform(from.camera());
            context.push_filter_layer(blur);
            context.set_paint(paint);
            context.set_paint_transform(at);
            context.fill_rect(&from.area);
            context.pop_layer();
            from.pixels(context)
        };
        let (mut rgba, size, area) = from.cut(&rgba, item.display)?;
        if item.filled {
            let lookup = self.cached(item.node, &nodes[item.node]);
            let fills = lookup.get().fills().filter_map(|fill| fill.solid);
            fill(&mut rgba, fills);
        }
        Some((rgba, size, area))
    }

    /// [`Prepared::picture`] of a mask, whose alpha is its luminance: as sharp as a picture can be.
    fn luminance(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        item: &Item,
    ) -> Option<(Vec<u8>, (u32, u32), Rect)> {
        let from = item.source();
        let scale = scale(from, FINEST);
        // Its pixels are those of the frame where that is drawn at the same scale.
        let whole = |v: f64| (v * scale).floor() / scale;
        let canvas = Canvas::over(
            Rect::new(whole(from.x0), whole(from.y0), from.x1, from.y1),
            scale,
        );
        resources.picture_begins(scale);
        let mut context = canvas.context();
        let options = EncodeOptions {
            viewport: Some(canvas.device()),
            ..EncodeOptions::default()
        };
        let mut encoder = Encoder::new(nodes, self, resources, canvas.camera(), options);
        encoder.on_cpu = true;
        encoder.picture_of(&mut context, item);
        let mut rgba = canvas.pixels(context);
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let [r, g, b, _] = pixel.map(f32::from);
            *pixel = [0, 0, 0, luminance([r, g, b]).round() as u8];
        }
        canvas.cut(&rgba, item.display)
    }
}

/// Puts `colors` over premultiplied `rgba`, one after the other.
fn fill(rgba: &mut [u8], colors: impl Iterator<Item = Color>) {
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
}

fn blur(sigma: f64) -> Filter {
    Filter::from_primitive(FilterPrimitive::gaussian_blur(sigma as f32, EdgeMode::None))
}

/// Pixels per px for a picture of `area` that `wanted` would be fine enough for.
fn scale(area: Rect, wanted: f64) -> f64 {
    let (width, height) = (area.width(), area.height());
    let largest = (LARGEST / (width * height)).sqrt();
    let longest = LONGEST / width.max(height);
    wanted.min(FINEST).min(largest).min(longest)
}

/// What a picture is drawn on.
struct Canvas {
    /// What it covers, scene px: whole pixels.
    area: Rect,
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

    /// Ends with `area` on every side, at about `scale`.
    fn fitting(area: Rect, scale: f64) -> Option<Self> {
        let whole = area.width() > 0.0 && area.height() > 0.0;
        let size = Self::over(area, scale).size;
        whole.then_some(Self { area, size })
    }

    fn scale(&self) -> (f64, f64) {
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

    fn device(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.0.into(), self.size.1.into())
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

    /// The pixels of `rgba` that drawing `shown` needs: with those around it, which are in between
    /// at its edges.
    fn cut(&self, rgba: &[u8], shown: Rect) -> Option<(Vec<u8>, (u32, u32), Rect)> {
        let (x, y) = self.scale();
        let range = |from: f64, to: f64, side: u16| {
            let first = (from.floor() - 1.0).max(0.0) as usize;
            let end = (to.ceil() + 1.0).min(side.into()) as usize;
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
