use crate::model::*;
use crate::stack::{self, Parent};
use crate::util::{dim, err, is_fill, is_hug, root_hugs_height};
use std::collections::HashMap;
use taffy::prelude::*;

pub(crate) fn build(
    idx: usize,
    input: &LayoutInput,
    tree: &mut TaffyTree<usize>,
    ids: &mut HashMap<usize, NodeId>,
    order: &mut Vec<usize>,
    parent: Parent,
    root: bool,
) -> Result<NodeId, LayoutError> {
    let n = &input.nodes[idx];
    let p = &n.props;
    let parent_mode = parent.mode;
    let layout = p.layout.as_ref().map(|l| l.at_width(input.viewport.width));
    let mode = layout.map(|l| l.mode.as_str()).unwrap_or("free");
    let mut style = Style {
        display: Display::Flex,
        flex_direction: if mode == "row" {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        },
        align_items: AlignItems::START,
        align_self: stack::self_align(p, parent),
        flex_shrink: 0.0,
        size: Size {
            width: dim(&p.width, parent_mode != "row"),
            height: dim(&p.height, parent_mode != "column"),
        },
        min_size: Size {
            width: p.min_width.map_or(auto(), length),
            height: p.min_height.map_or(auto(), length),
        },
        max_size: Size {
            width: p.max_width.map_or(auto(), length),
            height: p.max_height.map_or(auto(), length),
        },
        ..Default::default()
    };
    if parent.stretches_fill(p) {
        match parent_mode {
            "row" => style.size.height = auto(),
            _ => style.size.width = auto(),
        }
    }
    if (parent_mode == "row" && is_fill(&p.width))
        || (parent_mode == "column" && is_fill(&p.height))
    {
        style.flex_grow = 1.0;
        style.flex_shrink = 1.0;
        style.flex_basis = length(0.0);
    }
    if n.kind == "vector" {
        crate::vector::style(&mut style, p, parent);
    }
    if let Some(layout) = layout {
        // An inside stroke takes space in a stack like a CSS border; free children keep x/y.
        let insets = match (&p.stroke, mode) {
            (Some(stroke), "row" | "column") => stroke.inside_insets(),
            _ => [0.0; 4],
        };
        stack::apply(&mut style, layout, insets);
    }
    // A hidden node takes no layout space (CSS `display:none`); the scene root keeps its
    // viewport box. Taffy lays the subtree out as zero boxes and never measures its text.
    if !root && p.visible == Some(false) {
        style.display = Display::None;
    }
    let hugs = root && root_hugs_height(p, input.viewport.width);
    if root {
        style.size = Size {
            width: length(input.viewport.width as f32),
            height: if hugs {
                auto()
            } else {
                length(input.viewport.height as f32)
            },
        };
        if hugs {
            // A paintable surface: an empty hug root is still one pixel tall.
            style.min_size.height = length(p.min_height.unwrap_or(0.0).max(1.0));
        }
    } else if parent_mode == "free" {
        style.position = Position::Absolute;
        style.inset.left = length(p.x.unwrap_or(0.0));
        style.inset.top = length(p.y.unwrap_or(0.0));
    }
    order.push(idx);
    let children: Vec<_> = input
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, c)| c.parent_id.as_deref() == Some(n.id.as_str()))
        .map(|(i, _)| i)
        .collect();
    // Taffy's static boxes pass absolute descendants up to a containing block, so a
    // free container is always the containing block of its own children: their
    // x/y, "N%" and "fill" sizes resolve against it, never against an ancestor.
    if style.position == Position::Static && mode == "free" {
        style.position = Position::Relative;
    }
    let mut child_ids = Vec::new();
    // The scene root's axes come from the viewport, except a hug root height.
    let cross_hugs = match mode {
        "row" if root => hugs,
        "row" => p.height.is_none() || is_hug(&p.height),
        "column" => !root && (p.width.is_none() || is_hug(&p.width)),
        _ => false,
    };
    let this = Parent {
        mode,
        align: stack::align(layout),
        cross_hugs,
    };
    for child in children {
        child_ids.push(build(child, input, tree, ids, order, this, false)?);
    }
    let id = if n.kind == "text" || n.kind == "vector" {
        tree.new_leaf_with_context(style, idx)
    } else {
        tree.new_with_children(style, &child_ids)
    }
    .map_err(|e| err(e.to_string()))?;
    ids.insert(idx, id);
    Ok(id)
}
