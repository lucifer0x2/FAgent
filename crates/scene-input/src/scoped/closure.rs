use super::{ReadScope, ScopeStats, ScopedNodes, ScopedSnapshot};
use crate::{node_links, Node, NodeKind, Result, StorageError};
use std::collections::BTreeSet;

impl<'a> ScopedSnapshot<'a> {
    /// Iterative: corrupt stored rows can form arbitrarily deep chains. A node may be selected
    /// already, as the ancestor of another one, without the nodes under it.
    fn descendants(&self, id: &str, selected: &mut BTreeSet<usize>) {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<usize> = self.index.positions.get(id).copied().into_iter().collect();
        while let Some(position) = stack.pop() {
            if !seen.insert(position) {
                continue;
            }
            selected.insert(position);
            let id = &self.snapshot.nodes[position].id;
            stack.extend(self.index.children.get(id).into_iter().flatten());
        }
    }

    fn ancestors(&self, position: usize, selected: &mut BTreeSet<usize>) {
        let mut position = Some(position);
        for _ in 0..=self.snapshot.nodes.len() {
            let Some(current) = position else { break };
            selected.insert(current);
            position = self.snapshot.nodes[current]
                .parent_id
                .as_deref()
                .and_then(|id| self.index.positions.get(id).copied());
        }
    }

    /// The authored target (outer instance for virtual IDs), its descendants and
    /// ancestors, after the page/existence checks shared by every expansion.
    fn select<'s>(&self, scope: ReadScope<'s>) -> Result<(&'s str, BTreeSet<usize>)> {
        let (id, page) = match scope {
            ReadScope::Page(id) => (id, true),
            ReadScope::Target(id) => (id, false),
        };
        let authored_id = id.split('/').next().unwrap_or(id);
        let (&position, root) = self
            .index
            .positions
            .get(authored_id)
            .map(|position| (position, &self.snapshot.nodes[*position]))
            .ok_or_else(|| StorageError::new("INVALID_REQUEST", "Scope node does not exist"))?;
        if page && root.kind != NodeKind::Page {
            return Err(StorageError::new(
                "INVALID_REQUEST",
                "Scope node must identify a page",
            ));
        }
        let mut selected = BTreeSet::new();
        self.descendants(authored_id, &mut selected);
        self.ancestors(position, &mut selected);
        Ok((id, selected))
    }

    /// Transitive masters (descendants and ancestry) reachable from `selected`, with the
    /// slot content of every instance reached (Task 59): expansion places it, so the
    /// masters of instances inside it are dependencies too.
    fn masters(&self, selected: &BTreeSet<usize>) -> BTreeSet<usize> {
        let mut closure = selected.clone();
        let mut scanned = BTreeSet::new();
        let mut walked = BTreeSet::new();
        loop {
            let pending: Vec<_> = closure.difference(&scanned).copied().collect();
            if pending.is_empty() {
                return closure;
            }
            for position in pending {
                scanned.insert(position);
                let node = &self.snapshot.nodes[position];
                if node.kind == NodeKind::Instance {
                    let content = crate::slots::slot_content(self, &[node]);
                    let positions = content
                        .iter()
                        .filter_map(|id| self.index.positions.get(*id));
                    closure.extend(positions);
                }
                let master = node.props["componentId"].as_str();
                if let Some(master) = master.filter(|id| walked.insert(*id)) {
                    self.descendants(master, &mut closure);
                    if let Some(&position) = self.index.positions.get(master) {
                        self.ancestors(position, &mut closure);
                    }
                }
            }
        }
    }

    /// Expansion reads masters through the revision-bound index, so no per-call
    /// dependency maps are built; output equals the closure-restricted expansion.
    /// A view applies its source's cap (the engine's configured node limit).
    pub(super) fn expand_authored(
        &self,
        id: &str,
        authored: &[&'a Node],
        limit: usize,
    ) -> Result<Vec<Node>> {
        let limit = limit.min(self.max_expanded());
        let expanded = crate::instances::expand_with(self, authored, limit)?;
        if !expanded.iter().any(|n| n.id == id) {
            return Err(StorageError::new(
                "INVALID_REQUEST",
                "Scope node does not exist",
            ));
        }
        Ok(expanded)
    }

    /// The expansion of one authored instance alone: its root, virtual nodes and slot
    /// content, without its ancestors (whose expansion would include it again), so a
    /// caller visiting many instances does work linear in their expansions.
    pub fn expand_instance(&self, id: &str) -> Result<Vec<Node>> {
        let node = ScopedSnapshot::node(self, id)
            .ok_or_else(|| StorageError::new("INVALID_REQUEST", "Scope node does not exist"))?;
        crate::instances::expand_with(self, &[node], self.max_expanded())
    }

    fn max_expanded(&self) -> usize {
        self.view
            .map_or(crate::MAX_NODES, |v| v.source.max_expanded())
    }

    /// Include transitive masters as lookup dependencies. `definitions` additionally
    /// expands/resolves their authored trees for MCP reference-mode component metadata.
    /// Target IDs may be virtual; only their outer authored instance is expanded,
    /// rather than every frame on the containing page.
    pub fn expand(&self, scope: ReadScope<'_>, definitions: bool) -> Result<ScopedNodes<'a>> {
        if let Some(view) = self.view {
            return self.expand_view(view, scope, definitions);
        }
        let (id, mut selected) = self.select(scope)?;
        let closure = self.masters(&selected);
        if definitions {
            selected = closure.clone();
        }
        let authored: Vec<_> = selected.iter().map(|&i| &self.snapshot.nodes[i]).collect();
        let dependencies: Vec<_> = closure.iter().map(|&i| &self.snapshot.nodes[i]).collect();
        let expanded = self.expand_authored(id, &authored, self.max_expanded())?;
        let stats = ScopeStats {
            closure_nodes: closure.len(),
            expanded_nodes: expanded.len(),
            resolved_nodes: 0,
        };
        Ok(ScopedNodes {
            authored,
            dependencies,
            expanded,
            stats,
        })
    }

    /// Expanded nodes only, for callers that need neither dependency nodes nor
    /// definitions (find). No master closure is walked: work is the selected
    /// authored nodes plus their own expansion, so many roots sharing one
    /// component library never repeat library-sized work. `closure_nodes`
    /// reports the selected authored nodes.
    pub fn expand_nodes(&self, scope: ReadScope<'_>) -> Result<(Vec<Node>, ScopeStats)> {
        self.expand_within(scope, self.max_expanded())
    }

    /// [`Self::expand_nodes`] of at most `limit` nodes, the ancestors included: one more fails
    /// before it is made (`INSTANCE_LIMIT`).
    pub(super) fn expand_within(
        &self,
        scope: ReadScope<'_>,
        limit: usize,
    ) -> Result<(Vec<Node>, ScopeStats)> {
        if let Some(view) = self.view {
            return self.expand_view_nodes(view, scope, limit);
        }
        let (id, selected) = self.select(scope)?;
        let authored: Vec<_> = selected.iter().map(|&i| &self.snapshot.nodes[i]).collect();
        let expanded = self.expand_authored(id, &authored, limit)?;
        let stats = ScopeStats {
            closure_nodes: selected.len(),
            expanded_nodes: expanded.len(),
            resolved_nodes: 0,
        };
        Ok((expanded, stats))
    }

    /// Shallow navigation metadata: outgoing target names and indexed incoming
    /// sources/screens. It does not expand destination frames or unrelated pages.
    pub fn navigation_nodes(&self, nodes: &[&Node], frame: &str) -> Vec<&'a Node> {
        if let Some(view) = self.view {
            return view.navigation(nodes, frame);
        }
        let mut selected = BTreeSet::new();
        for node in nodes {
            for link in node_links(&node.props) {
                if let Some(position) = link
                    .to
                    .as_deref()
                    .and_then(|id| self.index.positions.get(id))
                {
                    self.ancestors(*position, &mut selected);
                }
            }
        }
        for &position in self.index.incoming.get(frame).into_iter().flatten() {
            self.ancestors(position, &mut selected);
        }
        selected
            .into_iter()
            .map(|i| &self.snapshot.nodes[i])
            .collect()
    }
}

impl crate::instances::Lookup for ScopedSnapshot<'_> {
    fn node(&self, id: &str) -> Option<&Node> {
        ScopedSnapshot::node(self, id)
    }
    fn children(&self, id: &str) -> crate::instances::Children<'_> {
        if self.view.is_some() {
            return crate::instances::Children::Indexed(ScopedSnapshot::children(self, id));
        }
        let positions = self.index.children.get(id).map_or(&[][..], Vec::as_slice);
        crate::instances::Children::Positions(positions.iter(), &self.snapshot.nodes)
    }
}
