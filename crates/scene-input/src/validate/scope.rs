//! Borrowed resolution context: node scopes never clone the candidate maps.
use super::{Candidate, Lookup};
use crate::{Node, Result, StorageError, Style};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Resolver<'a> {
    pub lookup: &'a dyn Lookup,
    /// Expanded nodes (every instance's expansion or some), read before `lookup`.
    pub overlay: Option<&'a BTreeMap<String, Node>>,
    pub theme: &'a str,
}

/// Validate one node exactly as each node write in `Candidate::apply` does, at the
/// default theme: ID, structural parent/cycle/depth, then resolved properties.
pub fn check_node(lookup: &dyn Lookup, node: &Node) -> Result<()> {
    check_node_at(lookup, node, "default")
}

/// Validate one style exactly as `Candidate::apply` does for `upsert_style`.
pub fn check_style(lookup: &dyn Lookup, style: &Style) -> Result<()> {
    check_style_at(lookup, style, "default")
}

pub(super) fn check_node_at(lookup: &dyn Lookup, node: &Node, theme: &str) -> Result<()> {
    Resolver {
        lookup,
        overlay: None,
        theme,
    }
    .node(node)?;
    super::states::check_written(&node.props).map_err(|e| e.on_node(&node.id, node.kind.as_str()))
}

pub(super) fn check_style_at(lookup: &dyn Lookup, style: &Style, theme: &str) -> Result<()> {
    Resolver {
        lookup,
        overlay: None,
        theme,
    }
    .style(style)
}

impl Candidate {
    pub(super) fn resolver(&self) -> Resolver<'_> {
        Resolver {
            lookup: self,
            overlay: None,
            theme: &self.theme,
        }
    }
    pub(super) fn effective_theme<'a>(&'a self, node: &'a Node) -> Result<&'a str> {
        self.resolver().effective_theme(node)
    }
    pub fn resolve_props(&self, node: &Node) -> Result<Value> {
        self.resolver().resolve_scoped_props(node)
    }
    pub fn resolve_value(&self, value: &Value, expected: &str) -> Result<Value> {
        self.resolver().resolve_value(value, expected)
    }
    /// `check_node` at the candidate's selected theme (always `default` while applying).
    pub(super) fn node(&self, node: &Node) -> Result<()> {
        check_node_at(self, node, &self.theme)
    }
    /// `check_style` at the candidate's selected theme (always `default` while applying).
    pub(super) fn style(&self, style: &Style) -> Result<()> {
        check_style_at(self, style, &self.theme)
    }
}
impl<'context> Resolver<'context> {
    /// The node at `id` in the overlay when present, else in the lookup. An overlay may
    /// hold some instances' expansions only: the ids it lacks are authored nodes.
    pub(super) fn find(&self, id: &str) -> Option<&'context Node> {
        let lookup: &'context dyn Lookup = self.lookup;
        match self.overlay.and_then(|nodes| nodes.get(id)) {
            Some(node) => Some(node),
            None => lookup.node(id),
        }
    }
    /// A bound on any ancestor chain: the authored nodes plus the overlay's.
    pub(super) fn node_count(&self) -> usize {
        self.lookup.node_count() + self.overlay.map_or(0, BTreeMap::len)
    }
    /// The theme scope of `node`: the nearest `theme` up its chain, else the fallback.
    /// Slot content (Task 59) resolves at its placement even on authored checks: from a
    /// slot child the walk goes through the slot and its master ancestors, then the
    /// instance (its own theme, else the master root's, as on its expanded root) and on
    /// above the instance.
    pub(super) fn effective_theme<'a>(&self, node: &'a Node) -> Result<&'a str>
    where
        'context: 'a,
    {
        let mut current = Some(node);
        // The instance whose slot the walk entered.
        let mut via: Option<&'a Node> = None;
        // Expansion can concatenate several individually valid authored ancestor chains.
        for _ in 0..=self.node_count() {
            let Some(n) = current else { break };
            if let Some(value) = n.props.get("theme") {
                return self.theme_name(value);
            }
            let parent = n.parent_id.as_ref().and_then(|id| self.find(id));
            if let (Some(instance), Some(master)) = (via, parent) {
                if instance.props["componentId"].as_str() == Some(master.id.as_str()) {
                    let own = instance.props.get("theme");
                    if let Some(value) = own.or(master.props.get("theme")) {
                        return self.theme_name(value);
                    }
                    (via, current) = (None, Some(instance));
                    continue;
                }
            }
            if let Some(instance) = parent.filter(|p| p.kind == crate::NodeKind::Instance) {
                let master = instance.props["componentId"].as_str();
                // An instance's expanded root (here or in `properties`) drops `slotId`;
                // its authored row still names the slot.
                let lookup = self.lookup;
                let slot = (crate::slots::slot_id(n))
                    .or_else(|| lookup.node(&n.id).and_then(crate::slots::slot_id))
                    .filter(|slot| crate::slots::slot_master(|id| self.find(id), slot) == master);
                if let Some(slot) = slot {
                    (via, current) = (Some(instance), self.find(slot));
                    continue;
                }
            }
            current = parent;
        }
        Ok(self.theme)
    }

    /// A scoped theme name, which must be `default` or declared by a token.
    fn theme_name<'a>(&self, value: &'a serde_json::Value) -> Result<&'a str> {
        let name = value
            .as_str()
            .ok_or_else(|| StorageError::validation("props.theme", "Theme must be a string"))?;
        if name != "default" && !self.lookup.theme_declared(name) {
            let mut error =
                StorageError::new("UNKNOWN_THEME", "Scoped theme is not declared by any token");
            error.field = Some("props.theme".into());
            return Err(error);
        }
        Ok(name)
    }
    pub(super) fn resolve_scoped_props(&self, node: &Node) -> Result<Value> {
        Resolver {
            theme: self.effective_theme(node)?,
            ..*self
        }
        .resolve_props(node)
    }
    pub(super) fn ancestors(&self, id: &str) -> impl Iterator<Item = &'context Node> {
        let this = *self;
        let parent = move |node: &Node| node.parent_id.as_ref().and_then(|id| this.find(id));
        std::iter::successors(self.find(id).and_then(parent), move |node| parent(node)).take(128)
    }
    pub(super) fn is_root_frame(&self, id: &str) -> bool {
        self.find(id).is_some_and(|n| {
            n.kind == crate::NodeKind::Frame
                && n.parent_id
                    .as_ref()
                    .and_then(|id| self.find(id))
                    .is_some_and(|n| n.kind == crate::NodeKind::Page)
        })
    }
}
