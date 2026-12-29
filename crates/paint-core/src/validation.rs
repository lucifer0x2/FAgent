//! Reject malformed untrusted scenes before any destination or layer allocation.
use crate::{color, resources, PaintScene, RenderError, RenderOptions, Resources};
use fagent_layout::{
    valid_dash, valid_tag, Gradient, Paint, Radius, SceneNode, SceneVector, TextLine, MAX_AXES,
    MAX_FEATURES, MAX_FEATURE_VALUE, MAX_STROKES, RENDERER_VERSION, SCENE_VERSION,
};
use fagent_vector::{limits::MAX_FRAME_PATH_BYTES, scan_node};
use std::collections::BTreeSet;

pub(crate) fn resource_identities(
    s: &PaintScene,
    r: &Resources<'_>,
    o: &RenderOptions<'_>,
) -> Result<(), RenderError> {
    if s.provenance.scene_version != SCENE_VERSION
        || s.provenance.renderer_version != RENDERER_VERSION
    {
        return Err(RenderError::new(
            "PIPELINE_MISMATCH",
            "Scene pipeline version mismatch",
        ));
    }
    if s.fonts.len() > 2048 || s.assets.len() > 2048 {
        return Err(RenderError::scene("Scene resource budget invalid"));
    }
    let mut ids = BTreeSet::new();
    for f in &s.fonts {
        o.check()?;
        if !ids.insert(&f.id) {
            return Err(RenderError::scene("Duplicate font manifest id"));
        }
        if let Some(b) = r.fonts.get(&f.id) {
            if b.bytes.len() > 64 * 1024 * 1024 {
                return Err(RenderError::new(
                    "RESOURCE_LIMIT",
                    "Font byte limit exceeded",
                ));
            }
            resources::verify(*b, &f.hash)?;
        }
    }
    let mut ids = BTreeSet::new();
    for a in &s.assets {
        o.check()?;
        if !ids.insert(&a.id) {
            return Err(RenderError::scene("Duplicate asset manifest id"));
        }
        if let Some(b) = r.assets.get(&a.id) {
            if b.bytes.len() > 64 * 1024 * 1024 {
                return Err(RenderError::new(
                    "RESOURCE_LIMIT",
                    "Image byte limit exceeded",
                ));
            }
            resources::verify(*b, &a.hash)?;
        }
    }
    Ok(())
}

/// Pipeline versions, resource identities/limits, scale and target budget, schema and every
/// node's paint geometry. Returns the device target size `ceil(viewport × scale)`.
pub fn validate(
    s: &PaintScene,
    r: &Resources<'_>,
    o: &RenderOptions<'_>,
) -> Result<(u32, u32), RenderError> {
    resource_identities(s, r, o)?;
    let v = &s.provenance.viewport;
    let w = (v.width * o.scale).ceil();
    let h = (v.height * o.scale).ceil();
    let max = o.max_pixels as f64;
    if !o.scale.is_finite()
        || o.scale <= 0.0
        || o.scale > 4.0
        || !w.is_finite()
        || !h.is_finite()
        || w < 1.0
        || h < 1.0
        || w > max
        || h > max
        || w * h > max
    {
        return Err(RenderError::budget());
    }
    if !o.text_coverage_gamma.is_finite() || !(0.25..=4.0).contains(&o.text_coverage_gamma) {
        return Err(RenderError::new(
            "VALIDATION_FAILED",
            "Invalid text coverage gamma",
        ));
    }
    if s.schema_version != 1
        || s.coordinate_space != "frame-local"
        || s.nodes.len() > 2048
        || s.fonts.len() > 2048
        || s.assets.len() > 2048
    {
        return Err(RenderError::scene(
            "Scene schema, coordinate space or node budget invalid",
        ));
    }
    let (mut text_bytes, mut path_bytes) = (0usize, 0usize);
    for n in &s.nodes {
        o.check()?;
        node(n)?;
        for l in &n.lines {
            text_bytes = text_bytes.saturating_add(l.text.len());
        }
        let parts = n.vector.iter().flat_map(|v| &v.parts);
        path_bytes += parts.map(|part| part.d.len()).sum::<usize>();
    }
    if path_bytes > MAX_FRAME_PATH_BYTES {
        return Err(RenderError::scene("Scene path data budget exceeded"));
    }
    if text_bytes > 3 * 1024 * 1024 {
        return Err(RenderError::scene("Scene text budget exceeded"));
    }
    Ok((w as u32, h as u32))
}
fn finite(v: f32) -> bool {
    // A bounded 2048-node hug tree / long line can legitimately exceed the viewport
    // by millions of units. Keep it renderable; device allocation is clipped separately.
    v.is_finite() && v.abs() <= 1_000_000_000.0
}
fn positive(v: f32) -> bool {
    finite(v) && v >= 0.0
}
/// A vector paints what is in `v` and nothing else, so it must not look like a box.
fn vector(n: &SceneNode, v: &SceneVector) -> Result<(), RenderError> {
    let boxed = !matches!(&n.fill, Paint::Solid(fill) if fill == "transparent")
        || n.stroke.is_some()
        || !n.shadow.is_empty()
        || n.radius.each().iter().any(|r| *r != 0.0);
    let parts: Vec<&str> = v.parts.iter().map(|part| part.d.as_str()).collect();
    if boxed || v.check().is_err() || scan_node(&parts).is_err() {
        return Err(RenderError::scene("Invalid vector"));
    }
    Ok(())
}
fn invalid() -> RenderError {
    RenderError::scene("Invalid computed node paint geometry")
}
/// Whether the features and axes of a text are such, and the gaps in its underline lie one after the
/// other.
fn is_set(n: &SceneNode) -> bool {
    let apart = |line: &TextLine| {
        let ends: Vec<f32> = line.gaps.iter().flatten().copied().collect();
        // A gap is that of a glyph at least.
        line.gaps.len() <= line.text.len() && ends.iter().all(|v| positive(*v)) && ends.is_sorted()
    };
    let feature = |(tag, v): (&String, &u16)| valid_tag(tag) && *v <= MAX_FEATURE_VALUE;
    let axis = |(tag, v): (&String, &f32)| valid_tag(tag) && finite(*v);
    let features = n.font_features.iter().flat_map(|tags| tags.iter());
    let axes = n.font_variations.iter().flat_map(|tags| tags.iter());
    features.clone().count() <= MAX_FEATURES
        && axes.clone().count() <= MAX_AXES
        && features.clone().all(feature)
        && axes.clone().all(axis)
        && n.lines.iter().all(apart)
}
fn node(n: &SceneNode) -> Result<(), RenderError> {
    let b = &n.bounds;
    if ![b.x, b.y].into_iter().all(finite)
        || ![b.width, b.height].into_iter().all(positive)
        || !n.opacity.is_finite()
        || !(0.0..=1.0).contains(&n.opacity)
        || !n.radius.valid_shape()
        || n.radius.each().iter().any(|r| !positive(*r))
        || ![
            "page",
            "frame",
            "group",
            "rectangle",
            "image",
            "text",
            "vector",
        ]
        .contains(&n.kind.as_str())
        || n.vector.is_some() != (n.kind == "vector")
    {
        return Err(invalid());
    }
    if let Some(v) = &n.vector {
        vector(n, v)?;
    }
    if !n.font_size.is_finite()
        || !(1.0..=10000.0).contains(&n.font_size)
        || !positive(n.line_height)
        || !n.letter_spacing.is_finite()
        || !(-1000.0..=1000.0).contains(&n.letter_spacing)
    {
        return Err(invalid());
    }
    for l in &n.lines {
        if ![l.x, l.y].into_iter().all(finite)
            || !positive(l.width)
            || l.text.len() > fagent_text::MAX_RUN_BYTES
        {
            return Err(invalid());
        }
        if let Some(b) = &l.ink_bounds {
            if ![b.x, b.y].into_iter().all(finite) || ![b.width, b.height].into_iter().all(positive)
            {
                return Err(invalid());
            }
        }
    }
    if let Some(d) = &n.decoration {
        if !finite(d.offset) || !positive(d.thickness) {
            return Err(invalid());
        }
        if let Some(own) = &d.color {
            color::rgba8(own)?;
        }
    }
    if !is_set(n) {
        return Err(invalid());
    }
    if let Some(c) = &n.crop {
        if ![c.x, c.y, c.width, c.height]
            .into_iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
            || c.width <= 0.0
            || c.height <= 0.0
            || c.x + c.width > 1.0
            || c.y + c.height > 1.0
        {
            return Err(invalid());
        }
    }
    if !["fit", "fill", "contain", "cover"].contains(&n.fit.as_str()) {
        return Err(invalid());
    }
    // Extra strokes paint over `stroke`, so they never come without it.
    if n.extra_strokes.len() >= MAX_STROKES || (n.stroke.is_none() && !n.extra_strokes.is_empty()) {
        return Err(invalid());
    }
    for s in n.strokes() {
        if !s.width.into_iter().all(positive)
            || !["inside", "center", "outside"].contains(&s.align.as_str())
            || s.dash
                .is_some_and(|d| !valid_dash(d) || s.uniform_dash().is_none())
        {
            return Err(invalid());
        }
        for c in &s.color {
            color::rgba8(c)?;
        }
    }
    if let Some(path) = &n.text_path {
        if n.kind != "text" || n.lines.len() > 1 || n.decoration.is_some() || !path.valid() {
            return Err(invalid());
        }
    }
    if n.shadow.len() > 8 {
        return Err(invalid());
    }
    for s in &n.shadow {
        if ![s.x, s.y].into_iter().all(finite)
            || !s.blur.is_finite()
            || !(0.0..=1000.0).contains(&s.blur)
            || !s.spread.is_finite()
            || !(-1000.0..=1000.0).contains(&s.spread)
        {
            return Err(invalid());
        }
        color::rgba8(&s.color)?;
    }
    match &n.fill {
        Paint::Solid(s) => {
            color::rgba8(s)?;
        }
        Paint::Gradient(g) => {
            if n.kind == "text" {
                return Err(RenderError::new(
                    "UNSUPPORTED_FEATURE",
                    "Text gradient is not a scene-3 paint",
                ));
            }
            let stops = match g {
                Gradient::Linear { angle, stops } => {
                    if !angle.is_finite() {
                        return Err(invalid());
                    }
                    stops
                }
                Gradient::Radial {
                    center,
                    radius,
                    stops,
                } => {
                    if !center.iter().all(|v| finite(*v)) {
                        return Err(invalid());
                    }
                    let r = match radius {
                        None => [1.0; 2],
                        Some(Radius::Circle(r)) => [*r; 2],
                        Some(Radius::Ellipse(r)) => *r,
                    };
                    if !r.into_iter().all(|r| positive(r) && r > 0.0) {
                        return Err(invalid());
                    }
                    stops
                }
            };
            if !(2..=16).contains(&stops.len())
                || stops
                    .iter()
                    .any(|(p, _)| !p.is_finite() || !(0.0..=1.0).contains(p))
                || stops.windows(2).any(|p| p[0].0 > p[1].0)
            {
                return Err(invalid());
            }
            for (_, c) in stops {
                color::rgba8(c)?;
            }
        }
    }
    Ok(())
}
