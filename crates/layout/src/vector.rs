//! Vectors in layout: the scene field from the authored properties, their path data within the
//! limits of a node and a frame, and the size a view box gives a node.
use crate::model::*;
use crate::util::{err, is_hug};
use fagent_vector::{MITER_LIMIT, ViewBox, ink, join::around_inks, kurbo::Rect, limits, scan_node};
use std::collections::HashMap;
use taffy::prelude::{NodeId, Size, TaffyTree, length};

/// The path data of a frame, read once for each distinct text.
pub(crate) struct Vectors<'a> {
    /// What each path covers without its stroke.
    inks: HashMap<&'a str, Option<Rect>>,
}

impl<'a> Vectors<'a> {
    pub fn check(nodes: &'a [AuthoredNode]) -> Result<Self, LayoutError> {
        let mut inks = HashMap::new();
        let mut bytes = 0;
        for n in nodes.iter().filter(|n| n.kind == "vector") {
            let wrong = |what: &dyn std::fmt::Display| err(format!("Vector {}: {what}", n.id));
            let parts: Vec<&str> = match &n.props.path {
                None => return Err(wrong(&"path is required")),
                Some(PathProp::One(d)) => vec![d],
                Some(PathProp::Many(parts)) => parts.iter().map(|part| part.d.as_str()).collect(),
            };
            scene(&n.props)
                .and_then(|v| v.check())
                .map_err(|e| wrong(&e))?;
            bytes += parts.iter().map(|d| d.len()).sum::<usize>();
            if bytes > limits::MAX_FRAME_PATH_BYTES {
                return Err(err("Path data of a frame exceeds its 1 MiB budget"));
            }
            let paths = scan_node(&parts).map_err(|e| match e.part {
                Some(part) if parts.len() > 1 => wrong(&format!("path[{part}].d: {}", e.error)),
                _ => wrong(&e.error),
            })?;
            for (d, path) in parts.into_iter().zip(paths) {
                inks.entry(d).or_insert_with(|| ink(&path.outline));
            }
        }
        Ok(Self { inks })
    }

    /// Says so when what the paths of node `id` cover together reaches far out of their view box:
    /// mostly it is not the one they were drawn for.
    pub fn diagnostics(&self, out: &mut Vec<String>, id: &str, vector: &SceneVector) {
        let inks = vector.parts.iter().map(|part| {
            let ink = self.inks.get(part.d.as_str());
            (ink.copied().flatten(), part.op.unwrap_or_default().into())
        });
        let (Some(ink), Some(view)) = (around_inks(inks), vector.view()) else {
            return;
        };
        if view.is_left_by(ink) {
            let list = |values: [f64; 4]| values.map(|v| short(v).to_string()).join(",");
            out.push(format!(
                "VECTOR_OUTSIDE_VIEW_BOX node={id} the path covers {} (x,y,width,height), but its \
                 viewBox is {}; give the viewBox of the picture it was drawn for",
                list([ink.x0, ink.y0, ink.width(), ink.height()]),
                list([view.x, view.y, view.width, view.height]),
            ));
        }
    }
}

/// Two decimals say enough.
fn short(value: f64) -> f64 {
    // Not "-0".
    (value * 100.0).round() / 100.0 + 0.0
}

fn view(p: &Props) -> Option<ViewBox> {
    let Some(values) = &p.view_box else {
        return Some(ViewBox::DEFAULT);
    };
    let values: Vec<f64> = values.iter().copied().map(f64::from).collect();
    ViewBox::new(&values)
}

/// The scene field of a vector with `p`, unchecked but for what it cannot hold.
pub(crate) fn scene(p: &Props) -> Result<SceneVector, &'static str> {
    let view = view(p).ok_or(ViewBox::RULE)?;
    let mut parts = match &p.path {
        None => Vec::new(),
        Some(PathProp::One(d)) => vec![VectorPart {
            d: d.clone(),
            ..VectorPart::default()
        }],
        Some(PathProp::Many(parts)) => parts.clone(),
    };
    for part in &mut parts {
        let rule = part.fill_rule.or(p.fill_rule);
        part.fill_rule = rule.filter(|rule| *rule != FillRule::default());
    }
    let (fill, extra_fills) = p.fill.as_ref().map(Fills::vector).unzip();
    Ok(SceneVector {
        view_box: [view.x, view.y, view.width, view.height].map(|v| v as f32),
        fill,
        extra_fills: extra_fills.unwrap_or_default(),
        stroke: p.stroke.as_ref().map(stroke).transpose()?,
        shadow: p.shadow.clone().unwrap_or_default(),
        parts,
    })
}

/// A vector takes one stroke, the same all along its path and centered on it.
fn stroke(prop: &StrokeProp) -> Result<VectorStroke, &'static str> {
    let StrokeProp::One(s) = prop else {
        return Err("a vector takes one stroke, not a list");
    };
    if s.align.is_some() {
        return Err(
            "A vector's stroke is centered on its path; use color, width, cap, join and dash",
        );
    }
    let color = match &s.color {
        StrokeColor::Sides(Sides::All(color)) => Paint::Solid(color.clone()),
        StrokeColor::Paint(paint) => paint.clone(),
        StrokeColor::Sides(_) => return Err("a vector's stroke has one color"),
    };
    let width = match &s.width {
        None => 1.0,
        Some(Sides::All(width)) => *width,
        Some(_) => return Err("a vector's stroke has one width"),
    };
    Ok(VectorStroke {
        color,
        width,
        cap: s.cap.unwrap_or_default(),
        join: s.join.unwrap_or_default(),
        miter_limit: s.miter_limit.unwrap_or(MITER_LIMIT as f32),
        dash: s.dash,
        dash_offset: s.dash_offset.unwrap_or(0.0),
        taper: s.taper.filter(|taper| *taper != [1.0; 2]),
    })
}

/// How the view box sizes a node whose width or height is unset or `hug`.
#[derive(Clone, Copy)]
pub(crate) struct Natural {
    width: f64,
    height: f64,
}

/// Nodes are not larger.
const LARGEST: f64 = 100_000.0;

impl Natural {
    pub fn of(p: &Props) -> Self {
        let ViewBox { width, height, .. } = view(p).unwrap_or(ViewBox::DEFAULT);
        Self { width, height }
    }

    fn height_for(self, width: f32) -> f32 {
        (f64::from(width) * self.height / self.width).min(LARGEST) as f32
    }

    fn width_for(self, height: f32) -> f32 {
        (f64::from(height) * self.width / self.height).min(LARGEST) as f32
    }

    /// Both sides, when the properties alone give them: the size of the view box within the
    /// minimum and maximum, or what keeps its ratio beside a fixed side. Not when a side depends
    /// on the parent; then it is measured.
    pub fn sides(self, p: &Props) -> Option<(f32, f32)> {
        let free = |side: &Option<Sizing>| side.is_none() || is_hug(side);
        // The other side follows what a fixed one comes to.
        let within = |side: f32, least: Option<f32>, most: Option<f32>| {
            let side = most.map_or(side, |most| side.min(most));
            least.map_or(side, |least| side.max(least))
        };
        match (&p.width, &p.height) {
            (Some(Sizing::Fixed(width)), height) if free(height) => {
                let width = within(*width, p.min_width, p.max_width);
                Some((width, self.height_for(width)))
            }
            (width, Some(Sizing::Fixed(height))) if free(width) => {
                let height = within(*height, p.min_height, p.max_height);
                Some((self.width_for(height), height))
            }
            (width, height) if free(width) && free(height) => {
                let ratio = |limit: Option<f32>, side: f64| limit.map(|v| f64::from(v) / side);
                let most = [
                    ratio(p.max_width, self.width),
                    ratio(p.max_height, self.height),
                ];
                let least = [
                    ratio(p.min_width, self.width),
                    ratio(p.min_height, self.height),
                ];
                let scale = most.into_iter().flatten().fold(1.0, f64::min);
                let scale = least.into_iter().flatten().fold(scale, f64::max);
                let side = |side: f64| (side * scale).min(LARGEST) as f32;
                Some((side(self.width), side(self.height)))
            }
            _ => None,
        }
    }

    /// Whether the ratio gives the height (else the width), the other side being the parent's.
    pub fn follows(p: &Props, height: bool) -> bool {
        let (own, other) = match height {
            true => (&p.height, &p.width),
            false => (&p.width, &p.height),
        };
        (own.is_none() || is_hug(own)) && !(other.is_none() || is_hug(other))
    }

    /// The size beside the sides that Taffy knows already.
    pub fn measure(self, known: Size<Option<f32>>) -> Size<f32> {
        let (width, height) = match (known.width, known.height) {
            (Some(width), Some(height)) => (width, height),
            (Some(width), None) => (width, self.height_for(width)),
            (None, Some(height)) => (self.width_for(height), height),
            (None, None) => (
                self.width.min(LARGEST) as f32,
                self.height.min(LARGEST) as f32,
            ),
        };
        Size { width, height }
    }
}

/// Sizes the box of vector `p` in a parent that lays out along `parent`.
pub(crate) fn style(style: &mut taffy::Style, p: &Props, parent: crate::stack::Parent) {
    if let Some((width, height)) = Natural::of(p).sides(p) {
        style.size = Size {
            width: length(width),
            height: length(height),
        };
        return;
    }
    // A side that follows the other one is not stretched.
    let follows = match parent.mode {
        "row" => Natural::follows(p, true),
        "column" => Natural::follows(p, false),
        _ => false,
    };
    if follows && parent.align == "stretch" {
        style.align_self = Some(taffy::AlignSelf::START);
    }
    // Across a stack that hugs, `fill` is as long as the longest child. While Taffy looks for that
    // it measures the other side with all the room there is around the stack, so this side is
    // given: at first that of the view box, then what keeps the ratio ([`settle`]).
    if parent.stretches_fill(p) {
        let natural = Natural::of(p).measure(Size::NONE);
        match parent.mode {
            "row" if Natural::follows(p, false) => style.size.width = length(natural.width),
            "column" if Natural::follows(p, true) => style.size.height = length(natural.height),
            _ => {}
        }
    }
    // An icon that fills a side may become smaller than its view box.
    if p.min_width.is_none() {
        style.min_size.width = length(0.0);
    }
    if p.min_height.is_none() {
        style.min_size.height = length(0.0);
    }
}

/// Once a layout says how long the vectors are that fill a stack which hugs, gives their other side
/// the length that keeps the ratio. Whether there are any: then a second layout is due.
pub(crate) fn settle(
    tree: &mut TaffyTree<usize>,
    nodes: &[AuthoredNode],
    ids: &HashMap<usize, NodeId>,
) -> Result<bool, taffy::TaffyError> {
    let mut found = false;
    for (&idx, &id) in ids.iter().filter(|(idx, _)| nodes[**idx].kind == "vector") {
        let p = &nodes[idx].props;
        let natural = Natural::of(p);
        let filled = tree.layout(id)?.size;
        let mut style = tree.style(id)?.clone();
        // Only [`style`] leaves the side that fills open and gives the one that follows it.
        match (style.size.width.is_auto(), style.size.height.is_auto()) {
            (true, false) if Natural::follows(p, true) => {
                style.size.height = length(natural.height_for(filled.width));
            }
            (false, true) if Natural::follows(p, false) => {
                style.size.width = length(natural.width_for(filled.height));
            }
            _ => continue,
        }
        tree.set_style(id, style)?;
        found = true;
    }
    Ok(found)
}
