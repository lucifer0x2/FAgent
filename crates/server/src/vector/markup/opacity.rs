//! What `opacity` on elements means for a vector.
//!
//! In SVG an element with an `opacity` is one picture that is blended as a whole. A vector does that
//! as a node; the `opacity` of an entry of its path is only a factor of each paint, and what lies over
//! something else lets it show through.
use super::super::{merge::Part, Shape};
use super::style::place;
use fagent_vector::{limits::MAX_PATH_BYTES, PathError};
use roxmltree::Node;
use std::{cmp::Reverse, ops::Range};

/// An element with an `opacity` below 1 that paints something.
pub(super) struct Fade<'a> {
    node: Node<'a, 'a>,
    opacity: f64,
    /// The shapes inside: neighbors, as they are painted in the order of the file.
    shapes: Range<usize>,
}

impl<'a> Fade<'a> {
    pub fn new(node: Node<'a, 'a>, opacity: f64, shapes: Range<usize>) -> Option<Self> {
        (opacity < 1.0 && !shapes.is_empty()).then_some(Self {
            node,
            opacity,
            shapes,
        })
    }
}

/// Gives the `opacity` of each element to the shapes inside, and returns that of all together. An
/// error names the first element whose opacity would become another picture.
pub(super) fn apply(mut fades: Vec<Fade>, shapes: &mut [Shape]) -> Result<f64, String> {
    // Those around others first.
    fades.sort_by_key(|fade| (fade.shapes.start, Reverse(fade.shapes.end)));
    let count = shapes.len();
    let (mut whole, mut checked) = (1.0, 0);
    for fade in fades {
        let inside = &mut shapes[fade.shapes.clone()];
        if fade.shapes.len() == count {
            whole *= fade.opacity;
            continue;
        }
        // What holds for an element holds for those inside it.
        if fade.shapes.start >= checked {
            check(&fade, inside)?;
            checked = fade.shapes.end;
        }
        for shape in inside {
            shape.opacity *= fade.opacity;
        }
    }
    Ok(whole)
}

/// Refuses an opacity that is no factor of the paints inside.
fn check(fade: &Fade, shapes: &[Shape]) -> Result<(), String> {
    let refused = |why: &str| {
        Err(format!(
            "opacity on {} is not supported: {why}. Put one opacity on the <svg>, for all of it, or \
             write lighter colors",
            place(&fade.node)
        ))
    };
    if shapes
        .iter()
        .any(|s| s.fill.is_some() && s.stroke.is_some())
    {
        return refused("a fill would show through its stroke");
    }
    // More than a vector takes, and too much to look at.
    let bytes = shapes.iter().map(|shape| shape.d.len()).sum();
    if bytes > MAX_PATH_BYTES {
        return Err(PathError::Bytes(bytes).to_string());
    }
    let parts = shapes.iter().cloned().map(Part::new);
    let parts = parts.collect::<Result<Vec<_>, _>>()?;
    for (index, part) in parts.iter().enumerate() {
        if !parts[index + 1..].iter().all(|next| part.is_apart(next)) {
            return refused("shapes that overlap would show through each other");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "opacity_tests.rs"]
mod tests;
