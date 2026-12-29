//! Paints that are a picture ([`crate::made`]), which a scene has once for all that is painted with
//! it. Until it is there nothing is painted.
use super::Brushes;
use crate::lod::{premul, unpremultiply};
use crate::made::{Picture, Screen};
use fagent_layout::MadePaint;
use std::hash::{DefaultHasher, Hash, Hasher};
use vello_common::kurbo::Rect;
use vello_common::peniko::Color;

/// Device px below which a grain of noise is not drawn, but the mean color of all.
pub(crate) const FAINTEST: f64 = 0.5;

/// Equal for paints with the same picture.
pub(crate) fn key(paint: &MadePaint) -> u64 {
    let mut hash = DefaultHasher::new();
    match paint {
        MadePaint::Noise {
            size,
            density,
            colors,
            seed,
        } => (0, size.to_bits(), density.to_bits(), colors, seed).hash(&mut hash),
        MadePaint::Pattern {
            node_id,
            scale,
            gap,
            offset,
            // Which the picture is drawn with.
            opacity: _,
        } => (1, node_id, scale.to_bits(), gap.to_bits(), offset).hash(&mut hash),
        MadePaint::Mesh { points } => {
            2.hash(&mut hash);
            for (x, y, color) in points {
                (x.to_bits(), y.to_bits(), color).hash(&mut hash);
            }
        }
    }
    hash.finish()
}

/// How many colors [`super::colors`] has for it: one for a pattern, which is its mean color and only
/// known once the node is that it repeats.
pub(super) fn colors(paint: &MadePaint) -> usize {
    match paint {
        MadePaint::Pattern { .. } => 1,
        paint => paint.colors().count(),
    }
}

/// `picture` in the box `b`.
pub(super) fn brushes(
    paint: &MadePaint,
    colors: &[Option<Color>],
    b: Rect,
    alpha: f32,
    picture: Option<&Picture>,
    screen: Screen,
) -> Brushes {
    if let MadePaint::Noise { size, .. } = paint {
        if f64::from(*size) * screen.scale < FAINTEST {
            return Brushes::solid(mean(paint, colors), alpha);
        }
    }
    Brushes::one(picture.map(|picture| match paint {
        MadePaint::Mesh { .. } => picture.over(b, alpha, screen),
        MadePaint::Noise { .. } => picture.tiles(b.origin(), alpha, screen),
        MadePaint::Pattern { opacity, .. } => picture.tiles(b.origin(), alpha * opacity, screen),
    }))
}

/// One color for all of it.
pub(super) fn mean(paint: &MadePaint, colors: &[Option<Color>]) -> Option<Color> {
    let share = match paint {
        MadePaint::Noise { density, .. } => *density,
        _ => 1.0,
    };
    let each = share / colors.len().max(1) as f32;
    let mut sum = [0.0; 4];
    for color in colors.iter().flatten().map(|color| premul(*color)) {
        sum = std::array::from_fn(|k| sum[k] + color[k] * each);
    }
    Some(unpremultiply(sum))
}
