use crate::model::*;
use crate::util::{err, finite, is_fill, is_hug};
use crate::{MAX_NODES, MAX_PIXELS, percentage};
use std::collections::{HashMap, HashSet};
mod layout;

pub(crate) fn validate(input: &LayoutInput) -> Result<(), LayoutError> {
    if input.schema_version != 1
        || !(1.0..=100_000.0).contains(&input.viewport.width)
        || !(1.0..=100_000.0).contains(&input.viewport.height)
        || input.viewport.width * input.viewport.height > f64::from(MAX_PIXELS)
        || input.nodes.len() > MAX_NODES
    {
        return Err(err("Schema, node or viewport budget exceeded"));
    }
    let mut ids = HashMap::new();
    let mut text_bytes = 0;
    for n in &input.nodes {
        if ids.insert(&n.id, n).is_some() {
            return Err(err("Duplicate node ID"));
        }
        if ![
            "page",
            "frame",
            "group",
            "rectangle",
            "text",
            "image",
            "vector",
        ]
        .contains(&n.kind.as_str())
        {
            return Err(err("Unsupported node kind"));
        }
        let p = &n.props;
        crate::text_lines::validate(p)?;
        // Those of a vector are its own: `crate::vector`.
        if let Some(fill) = p.fill.as_ref().filter(|_| n.kind != "vector") {
            fill.check(n.kind == "text")?;
        }
        if p.radius.as_ref().is_some_and(|r| {
            !r.valid_shape()
                || r.each()
                    .iter()
                    .any(|v| !v.is_finite() || !(0.0..=100_000.0).contains(v))
        }) {
            return Err(err("Invalid radius shorthand"));
        }
        let smoothing = p.corner_smoothing.unwrap_or(0.0);
        if !(0.0..=1.0).contains(&smoothing) {
            return Err(err("Invalid corner smoothing"));
        }
        if p.shadow.as_ref().is_some_and(|s| match n.kind.as_str() {
            "frame" | "group" | "rectangle" | "image" => {
                s.len() > 8 || s.iter().any(|s| !s.valid())
            }
            "text" | "vector" => {
                s.len() > MAX_TEXT_SHADOWS || s.iter().any(|s| !s.valid_on_outline())
            }
            _ => true,
        }) {
            return Err(err("Invalid shadow"));
        }
        let effects = p.effects.as_deref().unwrap_or_default();
        if !effects.is_empty() && (n.kind == "page" || !valid_effects(effects, &n.kind)) {
            return Err(err("Invalid effects"));
        }
        if n.kind == "page" && p.blend_mode.is_some() {
            return Err(err("A page has no blend mode"));
        }
        if n.kind == "page" && (p.mask.is_some() || p.is_mask.is_some()) {
            return Err(err("A page has no mask and is none"));
        }
        if let Some(mask) = p.mask.as_ref().filter(|mask| !mask.is_none()) {
            mask.check()?;
        }
        let turn = p.rotate.unwrap_or(0.0);
        if !turn.is_finite() || turn.abs() > MAX_TURN {
            return Err(err("Invalid rotation"));
        }
        if let Some(repeat) = p.repeat.as_ref().and_then(|repeat| repeat.0.as_ref())
            && (!repeat.valid() || !["frame", "group"].contains(&n.kind.as_str()))
        {
            return Err(err("Invalid repeat"));
        }
        if n.kind == "page" && (p.rotate.is_some() || p.flip.is_some()) {
            return Err(err("A page is not turned"));
        }
        layout::properties(n)?;
        for d in [&p.width, &p.height] {
            match d {
                Some(Sizing::Fixed(v)) if !finite(*v) => return Err(err("Invalid dimension")),
                Some(Sizing::Rule(r))
                    if !["fill", "hug"].contains(&r.as_str()) && percentage(r).is_none() =>
                {
                    return Err(err("Unsupported sizing rule"));
                }
                _ => {}
            }
        }
        for v in [
            p.font_size,
            p.line_height,
            p.min_width,
            p.max_width,
            p.min_height,
            p.max_height,
        ] {
            if v.is_some_and(|v| !finite(v)) {
                return Err(err("Invalid numeric property"));
            }
        }
        if p.font_size.is_some_and(|v| v < 1.0)
            || p.line_height.is_some_and(|v| v < 1.0)
            || p.opacity
                .is_some_and(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
            || [p.x, p.y]
                .into_iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 100_000.0)
        {
            return Err(err("Invalid font, position or opacity"));
        }
        if p.text.as_ref().is_some_and(|t| t.len() > 64 * 1024) {
            return Err(err("Text exceeds 64 KiB"));
        }
        text_bytes += p.text.as_ref().map_or(0, String::len);
        if text_bytes > 1024 * 1024 {
            return Err(err("Frame text exceeds 1 MiB budget"));
        }
        if p.adjust.is_some_and(|adjust| !adjust.valid()) {
            return Err(err("Invalid image adjustment"));
        }
        if crate::scene_fit(p.fit.as_deref()).is_none() {
            return Err(err("Unsupported image fit"));
        }
        if let Some(c) = &p.crop
            && (![c.x, c.y, c.width, c.height].into_iter().all(finite)
                || c.width <= 0.0
                || c.height <= 0.0
                || c.x + c.width > 1.0
                || c.y + c.height > 1.0)
        {
            return Err(err("Crop must be a normalized source rectangle"));
        }
    }
    let repeats = input.nodes.iter().map(|n| {
        let repeat = n.props.repeat.as_ref().and_then(|repeat| repeat.0.as_ref());
        (n.id.as_str(), n.parent_id.as_deref(), repeat)
    });
    if copied_nodes(repeats) > MAX_COPIED_NODES {
        return Err(err("Repeats paint too many nodes"));
    }
    if ids
        .get(&input.frame_id)
        .is_none_or(|node| node.kind != "frame")
    {
        return Err(err("Frame scope must reference a frame"));
    }
    for n in &input.nodes {
        let mut seen = HashSet::new();
        let mut current = n;
        while let Some(parent) = &current.parent_id {
            if !seen.insert(parent) {
                return Err(err("Tree cycle"));
            }
            if seen.len() > 128 {
                return Err(err("Tree depth exceeds 128"));
            }
            current = ids
                .get(parent)
                .copied()
                .ok_or_else(|| err("Missing parent"))?;
        }
        layout::relationships(n, input, &ids)?;
        if let Some(parent) = n.parent_id.as_ref().and_then(|p| ids.get(p)) {
            if !["page", "frame", "group"].contains(&parent.kind.as_str()) {
                return Err(err("Leaf cannot parent nodes"));
            }
            // The scene root's axes come from the viewport, except a hug root height.
            let root = parent.id == input.frame_id;
            for (child, size, height) in [
                (&n.props.width, &parent.props.width, false),
                (&n.props.height, &parent.props.height, true),
            ] {
                let hug = if root {
                    height && is_hug(size)
                } else {
                    size.is_none() || is_hug(size)
                };
                if is_fill(child) && hug && !stretches_cross(parent, input, height) {
                    return Err(err("Fill inside hug axis is ambiguous"));
                }
            }
        }
    }
    Ok(())
}

/// Whether the `height` (else width) axis is the cross axis of `parent`'s stretching stack
/// at this viewport: a `fill` child there stretches to the line (see `Parent::stretches_fill`).
fn stretches_cross(parent: &AuthoredNode, input: &LayoutInput, height: bool) -> bool {
    parent.props.layout.as_ref().is_some_and(|layout| {
        let rule = layout.at_width(input.viewport.width);
        rule.align.as_deref() == Some("stretch")
            && rule.mode == if height { "row" } else { "column" }
    })
}
