//! How the selected node lays out its children, as its frame was computed.
use super::{Shape, Tab};
use fagent_engine_wasm::{Quad, Stack as Rule};
use std::sync::Arc;

/// Boxes are `[x, y, width, height]` in px of the root frame, where layout has them: upright, also
/// when the node is turned.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    pub rule: Rule,
    pub bounds: [f64; 4],
    /// The children that take space, in order.
    pub children: Vec<[f64; 4]>,
    /// On the board.
    shape: Shape,
}

/// All that an answer depends on.
#[derive(Debug, PartialEq)]
struct Asked {
    node: String,
    content: u64,
    /// That of the frame that holds the node: one that did not change comes to a new revision without
    /// a change of the board's content.
    revision: Option<u64>,
}

/// The last answer.
#[derive(Default)]
pub(super) struct Stacked(Option<(Asked, Option<Arc<Stack>>)>);

impl Tab {
    /// `None` when the selected node is no row or column, or its frame does not show the newest
    /// revision yet. Its rule is looked up once for each revision.
    pub fn selected_stack(&mut self) -> Option<Arc<Stack>> {
        let selected = self.selection.as_deref()?;
        let frame = self.holder(selected).and_then(|id| self.model.frame(id));
        let asked = Asked {
            node: selected.to_owned(),
            content: self.content,
            revision: frame.map(|frame| frame.revision),
        };
        if let Some((_, stack)) = self.stacked.0.as_ref().filter(|(last, _)| *last == asked) {
            return stack.clone();
        }
        let stack = self.guard(|tab| tab.stack(&asked.node)).flatten();
        let stack = stack.map(Arc::new);
        self.stacked.0 = Some((asked, stack.clone()));
        stack
    }

    fn stack(&self, node: &str) -> Option<Stack> {
        let frame = self.model.frame(self.holder(node)?)?;
        let rule = self.model.stack(frame.id(), node)?;
        let side =
            |of: &fagent_engine_wasm::NodeBounds| [of.x, of.y, of.width, of.height].map(f64::from);
        let inside = frame.scene.nodes.iter();
        let inside = inside.filter(|child| child.parent_id.as_deref() == Some(node));
        // A hidden one takes no space.
        let children: Vec<String> = (inside.filter(|child| !child.hidden))
            .map(|child| child.id.clone())
            .collect();
        Some(Stack {
            rule,
            bounds: side(frame.bounds(&[node.to_owned()]).first()?),
            children: frame.bounds(&children).iter().map(side).collect(),
            shape: self.shape(node)?,
        })
    }
}

impl Stack {
    /// The corners of a part of it on the board, turned as it is.
    pub fn corners(&self, [x, y, width, height]: [f64; 4]) -> Quad {
        let [left, top, whole, high] = self.bounds;
        // Where a corner is of the way along the box and down it.
        let (from_x, from_y) = (x - left, y - top);
        let [a, b, _, d] = self.shape.quad.unwrap_or_else(|| {
            let [x, y, width, height] = self.shape.rect;
            let (right, bottom) = (x + width, y + height);
            [[x, y], [right, y], [right, bottom], [x, bottom]]
        });
        let share = |way: f64, side: f64| if side > 0.0 { way / side } else { 0.0 };
        let at = |across: f64, down: f64| {
            let (across, down) = (share(across, whole), share(down, high));
            [0, 1].map(|k| a[k] + (b[k] - a[k]) * across + (d[k] - a[k]) * down)
        };
        [
            at(from_x, from_y),
            at(from_x + width, from_y),
            at(from_x + width, from_y + height),
            at(from_x, from_y + height),
        ]
    }

    pub fn is_turned(&self) -> bool {
        self.shape.quad.is_some()
    }
}

#[cfg(test)]
impl Tab {
    /// Whether [`Tab::selected_stack`] was ever asked.
    pub(crate) fn looked_for_stack(&self) -> bool {
        self.stacked.0.is_some()
    }
}

#[cfg(test)]
#[path = "stack_tests.rs"]
mod tests;
