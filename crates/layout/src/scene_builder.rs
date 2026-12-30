//! Build the existing scene contract from computed geometry and final-width lines.
use crate::measurement::MeasurementSource;
use crate::model::*;
use crate::util::*;
use crate::vector::Vectors;
use crate::{MAX_PIXELS, RENDERER_VERSION, SCENE_VERSION};
use std::collections::{BTreeMap, HashMap, HashSet};
use taffy::prelude::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    input: &LayoutInput,
    tree: &TaffyTree<usize>,
    ids: &HashMap<usize, NodeId>,
    order: Vec<usize>,
    root_idx: usize,
    by_id: &HashMap<&str, usize>,
    vectors: &Vectors,
    source: &mut impl MeasurementSource,
) -> Result<LayoutStep, LayoutError> {
    let mut misses = BTreeMap::new();
    let mut nodes = Vec::new();
    let mut diagnostics = Vec::new();
    // Behind those of texts: many instances of one icon must not push them off the list.
    let mut outside = Vec::new();
    let mut notes = crate::text_notes::Notes::default();
    let mut positions: HashMap<usize, (f32, f32)> = HashMap::new();
    // `order` lists parents before their children, so a parent's flag is always known.
    let mut hidden_nodes: HashSet<usize> = HashSet::new();
    for idx in order {
        let n = &input.nodes[idx];
        let p = &n.props;
        let parent = n.parent_id.as_deref().and_then(|s| by_id.get(s)).copied();
        let hidden = idx != root_idx
            && (p.visible == Some(false) || parent.is_some_and(|i| hidden_nodes.contains(&i)));
        let l = tree.layout(ids[&idx]).map_err(|e| err(e.to_string()))?;
        let parent_xy = if idx == root_idx {
            (0.0, 0.0)
        } else {
            parent
                .and_then(|i| positions.get(&i))
                .copied()
                .unwrap_or_default()
        };
        // A hidden node and its subtree sit at the parent's origin with zero size.
        let (x, y, width, height) = if idx == root_idx {
            (0.0, 0.0, l.size.width, l.size.height)
        } else if hidden {
            hidden_nodes.insert(idx);
            (parent_xy.0, parent_xy.1, 0.0, 0.0)
        } else {
            let (x, y) = (parent_xy.0 + l.location.x, parent_xy.1 + l.location.y);
            (x, y, l.size.width, l.size.height)
        };
        positions.insert(idx, (x, y));
        let mut ascent = 0.0;
        // Lines that were measured without features and axes are drawn without them.
        let mut is_set = true;
        // Hidden text is never measured: no lines, decoration or diagnostics.
        let mut lines = if n.kind == "text" && !hidden {
            let req = request(n, &input.fonts, Some(l.size.width))?;
            if let Some(m) = source.get(&req)? {
                ascent = m.ascent;
                is_set = m.typed;
                crate::text_lines::diagnostics(&mut diagnostics, n, m);
                notes.add(n, &req, m);
                crate::text_lines::align(m, p, quantize(l.size.width))
            } else {
                misses.insert(req.key.clone(), req);
                Vec::new()
            }
        } else {
            Vec::new()
        };
        let size = (quantize(width), quantize(height));
        let text_path = crate::text_lines::path(&mut diagnostics, n, &lines, size);
        if p.text_path.is_some() && text_path.is_none() {
            // Nothing of its path can be seen: it is no straight text for that.
            lines.clear();
        }
        let vector = match n.kind.as_str() {
            "vector" => Some(Box::new(crate::vector::scene(p).map_err(err)?)),
            _ => None,
        };
        if let Some(vector) = vector.as_deref().filter(|_| !hidden) {
            vectors.diagnostics(&mut outside, &n.id, vector);
        }
        // The paint of a vector is in its own field: whatever fills boxes would fill its bounds.
        // The same goes for the stroke and the shadows of a text.
        let (boxed, text) = (vector.is_none(), n.kind == "text");
        let (stroke, extra_strokes) = match &p.stroke {
            Some(s) if !text && boxed => s.scene(),
            _ => (None, Vec::new()),
        };
        let text_stroke = p.stroke.as_ref().filter(|_| text);
        let shadow = p.shadow.clone().unwrap_or_default();
        let (shadow, text_shadow) = match (text, boxed) {
            (true, _) => (Vec::new(), shadow),
            (_, true) => (shadow, Vec::new()),
            _ => Default::default(),
        };
        let (fill, extra_fills) = match p.fill.as_ref().filter(|_| boxed) {
            // Glyphs have one fill, whatever its kind.
            fill if text => {
                let own = fill.and_then(Fills::text).cloned();
                (own.unwrap_or_else(|| "#182230".into()), Vec::new())
            }
            None => ("transparent".into(), Vec::new()),
            Some(fill) => fill.scene(),
        };
        let radius = (p.radius.as_ref().filter(|_| boxed)).map_or(Sides::All(0.0), |r| match r {
            Sides::All(v) => Sides::All(*v),
            _ => Sides::Each(r.each()),
        });
        let round = !text && radius.each().iter().any(|r| *r > 0.0);
        nodes.push(SceneNode {
            id: n.id.clone(),
            effective_theme: p
                .effective_theme
                .clone()
                .unwrap_or_else(|| input.theme.clone()),
            parent_id: if idx == root_idx {
                None
            } else {
                n.parent_id.clone()
            },
            kind: n.kind.clone(),
            bounds: Bounds {
                x: quantize(x),
                y: quantize(y),
                width: quantize(width),
                height: quantize(height),
            },
            lines,
            font_id: p.font_id.clone().or_else(|| {
                if n.kind == "text" {
                    Some("font_bundled".into())
                } else {
                    None
                }
            }),
            font_size: p.font_size.unwrap_or(16.0),
            line_height: p.line_height.unwrap_or(24.0),
            letter_spacing: p.letter_spacing.unwrap_or(0.0),
            font_features: boxed_tags(&p.font_features).filter(|_| is_set),
            font_variations: boxed_tags(&p.font_variations).filter(|_| is_set),
            decoration: crate::text_lines::decoration(p, ascent)
                .filter(|_| !hidden)
                .map(Box::new),
            fill,
            extra_fills,
            asset_id: p.asset_id.clone(),
            fit: crate::scene_fit(p.fit.as_deref())
                .unwrap_or("contain")
                .into(),
            adjust: (p.adjust)
                .filter(|adjust| n.kind == "image" && !adjust.is_nothing())
                .map(Box::new),
            opacity: p.opacity.unwrap_or(1.0),
            clip: p.clip.unwrap_or(n.kind == "frame"),
            clip_authored: p.clip == Some(true),
            radius,
            corner_smoothing: p.corner_smoothing.filter(|_| round).unwrap_or(0.0),
            shadow,
            effects: crate::model::shown_effects(p.effects.as_deref().unwrap_or_default()),
            blend_mode: match idx == root_idx {
                // Blending ends there.
                true => BlendMode::Normal,
                false => p.blend_mode.unwrap_or_default(),
            },
            mask: (p.mask.clone())
                .filter(|mask| !mask.is_none())
                .map(Box::new),
            is_mask: p
                .is_mask
                .filter(|_| idx != root_idx)
                .and_then(|mask| mask.0),
            // An export has a node as its root upright and once.
            rotate: (p.rotate)
                .filter(|degrees| idx != root_idx && !is_whole_turn(*degrees))
                .unwrap_or(0.0),
            flip: p.flip.filter(|_| idx != root_idx).unwrap_or_default(),
            repeat: (p.repeat.as_ref())
                .filter(|_| idx != root_idx)
                .and_then(|repeat| repeat.0.clone())
                .map(Box::new),
            crop: p.crop.clone(),
            stroke,
            extra_strokes,
            text_stroke: text_stroke.and_then(StrokeProp::text_scene).map(Box::new),
            text_shadow,
            text_path,
            hidden,
            vector,
        });
    }
    if !misses.is_empty() {
        return Ok(LayoutStep::Pending {
            requests: misses.into_values().collect(),
        });
    }
    diagnostics.append(&mut outside);
    let viewport = surface(input, &nodes[0], root_idx)?;
    let source_scene_key = hash(&(input, SCENE_VERSION, RENDERER_VERSION));
    Ok(LayoutStep::Ready {
        scene: Scene {
            schema_version: 1,
            coordinate_space: "frame-local".into(),
            provenance: Provenance {
                project_id: input.project_id.clone(),
                revision: input.revision,
                frame_id: input.frame_id.clone(),
                viewport,
                theme: input.theme.clone(),
                state: input.state.clone(),
                scene_version: SCENE_VERSION.into(),
                renderer_version: RENDERER_VERSION.into(),
                source_scene_key,
                font_manifest_hash: hash(&input.fonts),
                asset_manifest_hash: hash(&input.assets),
            },
            nodes,
            fonts: input.fonts.clone(),
            assets: input.assets.clone(),
            diagnostics: crate::text_lines::cap(notes.around(diagnostics)),
        },
    })
}

fn boxed_tags<T: Clone>(tags: &Option<Tags<T>>) -> Option<Box<Tags<T>>> {
    let tags = tags.as_ref().filter(|tags| !tags.is_empty())?;
    Some(Box::new(tags.clone()))
}

/// The painted surface: the input viewport, except that a hug root's computed height
/// replaces the viewport height, within the same budget.
fn surface(
    input: &LayoutInput,
    root: &SceneNode,
    root_idx: usize,
) -> Result<Viewport, LayoutError> {
    if !root_hugs_height(&input.nodes[root_idx].props, input.viewport.width) {
        return Ok(input.viewport.clone());
    }
    let height = f64::from(root.bounds.height);
    if height > 100_000.0 || input.viewport.width * height > f64::from(MAX_PIXELS) {
        return Err(err("Hug root height exceeds the viewport budget"));
    }
    Ok(Viewport {
        width: input.viewport.width,
        height,
    })
}
