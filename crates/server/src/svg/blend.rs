//! Blend modes in SVG: `mix-blend-mode` on elements, and which of the `<g>` around them may be there.
//!
//! In a file as in CSS a mode works on what the nearest group has painted before, and every `<g>`
//! with a `clip-path`, an `opacity` or a `filter` is a group. A frame that only clips is none for
//! the renderer. So where something in it blends with what is behind it, its clip is not around all
//! of it, but in every part of it, as in `paint-vello`'s `blend.rs`; what does not blend stays
//! together between two parts that do.
use super::{Node, Writer};
use crate::error::Result;
use fagent_layout::BlendMode;
use std::collections::HashSet;
use std::fmt::Write;

/// Nodes by what blends in them.
#[derive(Default)]
pub(super) struct Blends<'a> {
    /// Those that have to do with what is behind them.
    reaching: HashSet<&'a str>,
    /// Those with a child among these.
    open: HashSet<&'a str>,
    /// Those in which something meets what they painted themselves, or what is behind them.
    holding: HashSet<&'a str>,
}

impl<'a> Blends<'a> {
    /// `nodes` in the order of a scene: a parent comes before its children.
    pub fn new(nodes: &'a [Node]) -> Self {
        let mut found = Self::default();
        // What masks its siblings, and what of them it masks, is a group for the parent.
        let mut masking: HashSet<&str> = HashSet::new();
        let mut masked: HashSet<&str> = HashSet::new();
        for node in nodes {
            let parent = node.parent_id.as_deref().unwrap_or_default();
            if node.masks().is_some() {
                masking.insert(parent);
            }
            if masking.contains(parent) {
                masked.insert(&node.id);
            }
        }
        for node in nodes.iter().rev().filter(|node| !node.hidden) {
            let id = node.id.as_str();
            let own = modes(node).any(|mode| !mode.is_normal());
            if own || found.open.contains(id) {
                found.holding.insert(id);
            }
            let one = node.opacity < 1.0 || node.has_filter() || node.mask.is_some();
            let group = one || node.is_placed();
            let within = found.holding.contains(id) && !group;
            // There is nothing behind the root.
            if let Some(parent) = node.parent_id.as_ref().filter(|_| !masked.contains(id)) {
                if !node.blend_mode.is_normal() || within {
                    found.reaching.insert(id);
                    found.open.insert(parent);
                }
            }
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        self.holding.is_empty()
    }

    pub fn reaches(&self, node: &Node) -> bool {
        self.reaching.contains(node.id.as_str())
    }

    /// Whether the clip of `node` has to be in its parts.
    pub fn opens(&self, node: &Node) -> bool {
        self.open.contains(node.id.as_str())
    }

    /// Whether `node` looks other in a group than without one.
    pub fn holds(&self, node: &Node) -> bool {
        self.holding.contains(node.id.as_str())
    }
}

/// The modes of the fills of `node`, and of the shadows that a file has.
fn modes(node: &Node) -> impl Iterator<Item = BlendMode> + '_ {
    let vector = node.vector.iter().flat_map(|vector| &vector.extra_fills);
    let fills = node.extra_fills.iter().chain(vector).map(|f| f.blend_mode);
    let shadows = node.vector.iter().flat_map(|vector| &vector.shadow);
    fills.chain(shadows.map(|s| s.blend_mode))
}

/// The attribute that puts an element there by `mode`.
fn style(mode: BlendMode) -> String {
    match mode.is_normal() {
        true => String::new(),
        false => format!(" style=\"mix-blend-mode:{}\"", mode.name()),
    }
}

impl<'a> Writer<'a> {
    /// Writes `content`, one part, put there by `mode` and cut by the open clips around it.
    pub(super) fn part(&self, out: &mut String, mode: BlendMode, content: &str) {
        if content.is_empty() {
            return;
        }
        let mut style = style(mode);
        let mut groups = 0;
        for clip in &self.open {
            // An element is cut before it blends.
            let _ = write!(out, "<g clip-path=\"url(#{clip})\"{style}>");
            (groups, style) = (groups + 1, String::new());
        }
        if !style.is_empty() {
            let _ = write!(out, "<g{style}>");
            groups += 1;
        }
        out.push_str(content);
        out.push_str(&"</g>".repeat(groups));
    }

    /// Writes parts, each with its mode. Those in a row that only lie on one another are one.
    pub(super) fn parts(&self, out: &mut String, parts: Vec<(BlendMode, String)>) {
        let mut plain = String::new();
        for (mode, content) in parts {
            if mode.is_normal() {
                plain.push_str(&content);
            } else {
                self.part(out, BlendMode::Normal, &std::mem::take(&mut plain));
                self.part(out, mode, &content);
            }
        }
        self.part(out, BlendMode::Normal, &plain);
    }

    /// The children of a node, in open clips or none.
    pub(super) fn children(
        &mut self,
        out: &mut String,
        children: &[&'a Node],
        depth: usize,
    ) -> Result<()> {
        if self.open.is_empty() {
            return (children.iter()).try_for_each(|child| self.node(out, child, depth));
        }
        let reaches = |node: &&Node| self.blends.reaches(node);
        let runs: Vec<_> = children
            .chunk_by(|a, b| !reaches(a) && !reaches(b))
            .map(|run| (reaches(&run[0]), run))
            .collect();
        for (reaches, run) in runs {
            if reaches {
                self.node(out, run[0], depth)?;
                continue;
            }
            let around = std::mem::take(&mut self.open);
            let mut content = String::new();
            for child in run {
                self.node(&mut content, child, depth)?;
            }
            self.open = around;
            self.part(out, BlendMode::Normal, &content);
        }
        Ok(())
    }
}
