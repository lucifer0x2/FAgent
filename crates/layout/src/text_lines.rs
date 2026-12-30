//! Position measured lines in their final box; never remeasure or mutate source strings.
use crate::model::*;
use crate::util::{err, is_hug, quantize};

pub(crate) fn validate(p: &Props) -> Result<(), LayoutError> {
    for (value, allowed) in [
        (p.text_wrap.as_deref(), &["wrap", "nowrap"][..]),
        (p.text_align.as_deref(), &["left", "center", "right"][..]),
        (
            p.text_transform.as_deref(),
            &["none", "uppercase", "lowercase", "capitalize"][..],
        ),
    ] {
        if value.is_some_and(|v| !allowed.contains(&v)) {
            return Err(err("Unsupported text property value"));
        }
    }
    if p.text_decoration.as_ref().is_some_and(|d| !d.valid()) {
        return Err(err("Unsupported text decoration"));
    }
    if !known_tags(&p.font_features, MAX_FEATURES, |_, v| {
        *v <= MAX_FEATURE_VALUE
    }) || !known_tags(&p.font_variations, MAX_AXES, |tag, v| {
        v.is_finite() && !OWN_AXES.contains(&tag)
    }) {
        return Err(err("Unsupported font feature or variation axis"));
    }
    if p.letter_spacing
        .is_some_and(|v| !v.is_finite() || !(-1000.0..=1000.0).contains(&v))
    {
        return Err(err("Letter spacing must be finite pixels -1000..1000"));
    }
    if p.text_overflow
        .as_deref()
        .is_some_and(|v| !["clip", "ellipsis"].contains(&v))
    {
        return Err(err("Text overflow must be clip or ellipsis"));
    }
    if p.max_lines.is_some_and(|n| !(1..=10_000).contains(&n)) {
        return Err(err("Max lines must be an integer 1..10000"));
    }
    match &p.text_path {
        Some(path) => along_path(p, path),
        None => Ok(()),
    }
}

/// One line in a box that is there without it, and nothing that is only for straight lines.
fn along_path(p: &Props, path: &TextPathInput) -> Result<(), LayoutError> {
    path.check().map_err(|e| err(format!("textPath: {e}")))?;
    let is_open = |side: &Option<Sizing>| side.is_none() || is_hug(side);
    if is_open(&p.width) || is_open(&p.height) {
        return Err(err("A text with textPath needs a width and a height"));
    }
    let breaks = |text: &String| text.contains(['\n', '\r']);
    if p.text.as_ref().is_some_and(breaks) {
        return Err(err("A text with textPath is one line"));
    }
    let is_drawn = |d: &TextDecoration| d.scene(16.0, 0.0).is_some();
    let lines = p.max_lines.is_some() || p.text_overflow.is_some();
    if lines || p.text_decoration.as_ref().is_some_and(is_drawn) {
        return Err(err(
            "A text with textPath has no maxLines, textOverflow or textDecoration",
        ));
    }
    Ok(())
}

fn known_tags<T>(tags: &Option<Tags<T>>, most: usize, fits: impl Fn(&str, &T) -> bool) -> bool {
    tags.as_ref().is_none_or(|tags| {
        tags.len() <= most && tags.iter().all(|(tag, v)| valid_tag(tag) && fits(tag, v))
    })
}

/// The lines kept under `maxLines`. A measurer that honours the request field already
/// cut them; one that ignores it (the Chromium export worker) is cut here, without a marker.
pub(crate) fn visible<'m>(m: &'m Measurement, p: &Props) -> &'m [TextLine] {
    let kept = p.max_lines.map_or(usize::MAX, |n| n as usize);
    &m.lines[..m.lines.len().min(kept)]
}

/// The measured box after the `maxLines` cut: widest kept line, kept lines × lineHeight.
pub(crate) fn size(m: &Measurement, p: &Props) -> (f32, f32) {
    let lines = visible(m, p);
    if lines.len() == m.lines.len() {
        return (m.width, m.height);
    }
    let width = lines.iter().fold(0.0f32, |w, line| w.max(line.width));
    let line_height = p.line_height.unwrap_or(24.0);
    (width, quantize(lines.len() as f32 * line_height))
}

pub(crate) fn align(m: &Measurement, p: &Props, width: f32) -> Vec<TextLine> {
    visible(m, p)
        .iter()
        .cloned()
        .map(|mut line| {
            let spare = (width - line.width).max(0.0);
            line.x = match p.text_align.as_deref() {
                Some("center") => (spare * 32.0).floor() / 64.0,
                Some("right") => spare,
                _ => 0.0,
            };
            line
        })
        .collect()
}

/// The way of a text's one line in a box of `width` and `height`, when it has one.
pub(crate) fn path(
    out: &mut Vec<String>,
    node: &AuthoredNode,
    lines: &[TextLine],
    size: (f32, f32),
) -> Option<Box<TextPath>> {
    let long = lines.first()?.width;
    let align = node.props.text_align.as_deref();
    let (path, rest) = node.props.text_path.as_ref()?.scene(size, long, align)?;
    // Glyphs may reach out of what they are measured by.
    if long > rest + 1.0 {
        out.push(format!(
            "TEXT_PATH_TOO_SHORT node={} the text is {long:.0} px long and textPath has {rest:.0} px for it: glyphs beyond the path are not drawn",
            node.id
        ));
    }
    Some(Box::new(path))
}

pub(crate) fn decoration(p: &Props, ascent: f32) -> Option<SceneDecoration> {
    let decoration = p.text_decoration.as_ref()?;
    decoration.scene(p.font_size.unwrap_or(16.0), ascent)
}

/// What `m`, which answers `request`, says about `node`.
pub(crate) fn diagnostics(
    out: &mut Vec<String>,
    node: &AuthoredNode,
    request: &MeasureRequest,
    m: &Measurement,
) {
    let font = node.props.font_id.as_deref().unwrap_or("font_bundled");
    if m.coverage_unavailable {
        out.push(format!("GLYPH_CHECK_UNAVAILABLE node={} font={font}: cmap format unavailable; coverage not verified", node.id));
    }
    if !m.missing.is_empty() {
        let codes = m
            .missing
            .iter()
            .take(8)
            .map(|c| format!("U+{c:04X}"))
            .collect::<Vec<_>>()
            .join(", ");
        let more = if m.missing.len() > 8 {
            format!(" +{} more", m.missing.len() - 8)
        } else {
            String::new()
        };
        out.push(format!("MISSING_GLYPH node={} font={font}: cmap has no mapping for {codes}{more}; fallback and cluster shaping unverified", node.id));
    }
    let p = &node.props;
    if p.text_overflow.as_deref() == Some("ellipsis") && visible(m, p).len() < m.lines.len() {
        out.push(format!("TEXT_ELLIPSIS_UNAVAILABLE node={}: measurer does not apply textOverflow:ellipsis; lines clipped at maxLines", node.id));
    }
    let not_applied = request.not_applied(m).join(", ");
    if !not_applied.is_empty() {
        out.push(format!("TEXT_FEATURES_UNAVAILABLE node={}: measurer does not apply {not_applied}; drawn without", node.id));
    }
    if !m.missing_axes.is_empty() {
        let axes = m.missing_axes.join(", ");
        out.push(format!(
            "FONT_AXIS_MISSING node={} font={font}: the face has no axis {axes}; drawn without it",
            node.id
        ));
    }
    if !m.missing_features.is_empty() {
        let features = m.missing_features.join(", ");
        out.push(format!("FONT_FEATURE_MISSING node={} font={font}: the face has no feature {features}; it changes nothing", node.id));
    }
}

pub(crate) fn cap(mut diagnostics: Vec<String>) -> Vec<String> {
    let omitted = diagnostics.len().saturating_sub(20);
    diagnostics.truncate(20);
    if omitted > 0 {
        diagnostics.push(format!("GLYPH_DIAGNOSTICS_LIMIT +{omitted} more warnings"));
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_measurements_default_new_fields_and_diagnostics_are_bounded() {
        let old: Measurement =
            serde_json::from_str(r#"{"width":1,"height":2,"lines":[]}"#).unwrap();
        assert!(old.missing.is_empty());
        assert!(!old.coverage_unavailable);
        let warnings = cap((0..25).map(|i| format!("MISSING_GLYPH {i}")).collect());
        assert_eq!(warnings.len(), 21);
        assert_eq!(
            warnings.last().unwrap(),
            "GLYPH_DIAGNOSTICS_LIMIT +5 more warnings"
        );
    }
}
