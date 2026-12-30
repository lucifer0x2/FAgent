//! Reject malformed untrusted scenes before any destination or layer allocation.
use crate::{color, resources, PaintScene, RenderError, RenderOptions, Resources};
use fagent_layout::{
    copied_nodes, valid_effects, valid_tag, Paint, SceneNode, SceneVector, TextLine, MAX_AXES,
    MAX_COPIED_NODES, MAX_FEATURES, MAX_FEATURE_VALUE, MAX_FILLS, MAX_STROKES, MAX_TEXT_SHADOWS,
    MAX_TURN, RENDERER_VERSION, SCENE_VERSION,
};
use fagent_vector::{limits::MAX_FRAME_PATH_BYTES, scan_node};
use std::collections::BTreeSet;
mod paint;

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
    let repeats = s.nodes.iter();
    let repeats = repeats.map(|n| (n.id.as_str(), n.parent_id.as_deref(), n.repeat.as_deref()));
    if copied_nodes(repeats) > MAX_COPIED_NODES {
        return Err(RenderError::scene("Scene repeat budget exceeded"));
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
        || !n.extra_fills.is_empty()
        || n.stroke.is_some()
        || !n.shadow.is_empty()
        || n.radius.each().iter().any(|r| *r != 0.0)
        || n.corner_smoothing != 0.0;
    let parts: Vec<&str> = v.parts.iter().map(|part| part.d.as_str()).collect();
    let many = v.extra_fills.len() > MAX_FILLS;
    if boxed || many || v.check().is_err() || scan_node(&parts).is_err() {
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
        || !(0.0..=1.0).contains(&n.corner_smoothing)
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
            || !s.valid_dash()
        {
            return Err(invalid());
        }
        for c in &s.color {
            color::rgba8(c)?;
        }
        s.paint.as_deref().map_or(Ok(()), paint::check)?;
    }
    if let Some(s) = &n.text_stroke {
        if n.kind != "text"
            || !positive(s.width)
            || !["inside", "center", "outside"].contains(&s.align.as_str())
        {
            return Err(invalid());
        }
        paint::check(&s.paint)?;
    }
    if let Some(path) = &n.text_path {
        if n.kind != "text" || n.lines.len() > 1 || n.decoration.is_some() || !path.valid() {
            return Err(invalid());
        }
    }
    let of_text = n.text_shadow.iter().all(|s| s.valid_on_outline()) && n.kind == "text";
    if n.shadow.len() > 8
        || n.text_shadow.len() > MAX_TEXT_SHADOWS
        || !(of_text || n.text_shadow.is_empty())
    {
        return Err(invalid());
    }
    for s in n.shadow.iter().chain(&n.text_shadow) {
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
    if !valid_effects(&n.effects, &n.kind) {
        return Err(invalid());
    }
    let turns = n.rotate.is_finite() && n.rotate.abs() <= MAX_TURN;
    if !turns || n.repeat.as_ref().is_some_and(|repeat| !repeat.valid()) {
        return Err(invalid());
    }
    n.mask.as_deref().map_or(Ok(()), paint::check)?;
    // Text has one fill until a scene can say how several share its glyphs. A box without a bottom one
    // that every painter knows has it among the others.
    let bottom = !matches!(&n.fill, Paint::Solid(fill) if fill == "transparent");
    let most = if n.kind == "text" { 1 } else { MAX_FILLS };
    if n.extra_fills.len() + usize::from(bottom || n.kind == "text") > most {
        return Err(invalid());
    }
    n.fills().try_for_each(|(fill, _)| paint::check(fill))
}
