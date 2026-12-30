//! The pictures of [`crate::made`] as PNG files, for who draws a scene without Vello: SVG files and
//! the HTML preview.
use super::Setup;
use crate::effects::{Item, Recipe, Step};
use crate::made::{longest_side, paint_picture, share, shrunk, Picture, Screen};
use fagent_layout::MadePaint;
use fagent_paint_core::{
    encode_png, DrawStats, PaintScene, Raster, RenderError, RenderOptions, Resources,
};
use std::collections::HashSet;
use std::sync::Arc;
use vello_common::kurbo::Rect;
use vello_common::paint::ImageSource;

/// One picture.
#[derive(Clone, Debug)]
pub struct Embedded {
    pub png: Vec<u8>,
    /// What it covers in px: x, y, width, height. A tile covers that from the corner of the box on
    /// and is repeated; a mesh is 1 × 1, to be stretched over the box.
    pub area: [f64; 4],
}

/// What of a scene cannot be made in a browser.
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    /// Of every noise, pattern and mesh that shows.
    pub paints: Vec<(MadePaint, Embedded)>,
    /// By ID, of the nodes with effects that work on whole pixels, `area` in scene px. They stand for
    /// the node with everything in it.
    pub nodes: Vec<(String, Embedded)>,
}

/// Pictures are taken as they were made.
const PIXELS: Screen = Screen {
    scale: 1.0,
    on_cpu: true,
};

/// The picture of a paint that shows nothing of a scene; `None` for a pattern.
pub fn picture(paint: &MadePaint) -> Option<Embedded> {
    let (rgba, (width, height), area) = paint_picture(paint, f64::INFINITY)?;
    embedded(rgba, width, height, area).ok()
}

/// All of `scene`; an image that is missing in `resources` is a placeholder in them unless `options`
/// are strict. Where the files would be more than `most` bytes together, the largest have fewer pixels.
pub fn pictures(
    scene: &PaintScene,
    resources: &Resources<'_>,
    options: &RenderOptions<'_>,
    most: usize,
) -> Result<Pictures, RenderError> {
    fagent_paint_core::validate(scene, resources, options)?;
    // A preview shows those of one scene in the boxes of others too.
    let setup = Setup::new(scene, resources, options, true)?;
    let effects = &setup.prepared.effects;
    let (mut made_paints, mut made_nodes) = (Vec::new(), Vec::new());
    let paints = scene.nodes.iter().flat_map(crate::effects::made_paints);
    let mut seen = HashSet::new();
    for paint in paints {
        // A background of CSS has no opacity of its own.
        let opacity = match paint {
            MadePaint::Pattern { opacity, .. } => *opacity,
            _ => 1.0,
        };
        let made = effects.paint(paint);
        let made = made.filter(|k| seen.insert((*k, opacity.to_bits())));
        if let Some(picture) = made.and_then(|k| effects.made.get(k, PIXELS)) {
            made_paints.push((paint.clone(), (picture, opacity)));
        }
    }
    for (k, item) in effects.items.iter().enumerate() {
        if let Some(picture) = effects.made.get(k, PIXELS).filter(|_| needs_pixels(item)) {
            made_nodes.push((scene.nodes[item.node].id.clone(), (picture, 1.0)));
        }
    }
    let paints = made_paints.iter().map(|(_, one)| one);
    let all: Vec<_> = paints
        .chain(made_nodes.iter().map(|(_, one)| one))
        .collect();
    let mut files = within(&all, options, most)?.into_iter();
    let paints = made_paints.iter().map(|(paint, _)| paint.clone());
    let nodes = made_nodes.iter().map(|(id, _)| id.clone());
    Ok(Pictures {
        paints: paints.zip(files.by_ref()).collect(),
        nodes: nodes.zip(files).collect(),
    })
}

/// The files of `pictures`, each with an opacity, in at most `most` bytes.
fn within(
    pictures: &[&(Arc<Picture>, f32)],
    options: &RenderOptions<'_>,
    most: usize,
) -> Result<Vec<Embedded>, RenderError> {
    let mut files = Vec::new();
    for (picture, opacity) in pictures {
        options.check()?;
        files.push(of(picture, *opacity, f64::INFINITY)?);
    }
    let mut pixels: Vec<f64> = pictures
        .iter()
        .map(|(picture, _)| pixels(picture))
        .collect();
    // The fewer pixels there are, the more bytes each one has, so that once may not be enough.
    for _ in 0..ROUNDS {
        let bytes: Vec<f64> = files.iter().map(|file| file.png.len() as f64).collect();
        if bytes.iter().sum::<f64>() <= most as f64 {
            break;
        }
        let room = share(bytes.clone(), 0.9 * most as f64);
        for (k, (picture, opacity)) in pictures.iter().enumerate() {
            if bytes[k] > room {
                options.check()?;
                pixels[k] *= room / bytes[k];
                files[k] = of(picture, *opacity, pixels[k])?;
            }
        }
    }
    Ok(files)
}

/// How often pictures are made smaller at most: those that are not small enough by then have next to no pixels.
const ROUNDS: usize = 8;

fn pixels(picture: &Picture) -> f64 {
    let (image, _) = picture.whole();
    f64::from(image.width) * f64::from(image.height)
}

fn needs_pixels(item: &Item) -> bool {
    let of_pixels = |step: &Step| matches!(step, Step::Halftone { .. } | Step::Dither { .. });
    let steps = match &item.recipe {
        Recipe::Steps(steps) => steps.as_slice(),
        _ => &[],
    };
    item.tile.is_none() && steps.iter().any(of_pixels)
}

/// With at most about `most` pixels.
fn of(picture: &Picture, opacity: f32, most: f64) -> Result<Embedded, RenderError> {
    let (image, area) = picture.whole();
    let ImageSource::Pixmap(pixmap) = &image.source else {
        return Err(RenderError::new(
            "INTERNAL_ERROR",
            "A picture has no pixels",
        ));
    };
    let mut rgba = pixmap.data_as_u8_slice().to_vec();
    if opacity < 1.0 {
        let faded = |value: &mut u8| *value = (f32::from(*value) * opacity).round() as u8;
        rgba.iter_mut().for_each(faded);
    }
    let (width, height) = (image.width, image.height);
    match shrunk(&rgba, width, height, longest_side(width, height, most)) {
        Some((rgba, width, height)) => embedded(rgba, width, height, area),
        None => embedded(rgba, width, height, area),
    }
}

/// `rgba` is premultiplied.
fn embedded(rgba: Vec<u8>, width: u32, height: u32, area: Rect) -> Result<Embedded, RenderError> {
    let raster = Raster {
        width,
        height,
        rgba,
        draw: DrawStats::default(),
        source_scene_key: String::new(),
        diagnostics: Vec::new(),
        readiness: Vec::new(),
    };
    Ok(Embedded {
        png: encode_png(&raster)?,
        area: [area.x0, area.y0, area.width(), area.height()],
    })
}
