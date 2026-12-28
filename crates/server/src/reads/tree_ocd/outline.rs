//! `get_outline` as lines: the same statements with only the name, the requested authored props
//! and, on an instance, its component and overrides. A comment has what a line of the full
//! frame would leave to its definitions or children: `childCount` and `omittedChildren`.
use super::facts::commented;
use super::{declare, page, Entries, Entry, Line, Parent};
use crate::error::Result;
use crate::ocd::print;
use crate::reads::{index::TreeIndex, path_data, tree_nodes::outline_entry, ReadRequest};
use fagent_storage::{Node, NodeKind};
use serde_json::{Map, Value};

pub(in crate::reads) struct Outline<'a, F> {
    pub req: &'a ReadRequest,
    pub index: &'a TreeIndex<'a>,
    /// The scope in preorder with depths, before the `depth` cut.
    pub ordered: Vec<(&'a Node, usize)>,
    /// The number of virtual nodes of an instance.
    pub virtual_nodes: F,
}

impl<F: Fn(&Node) -> Result<usize>> Outline<'_, F> {
    pub fn respond(mut self, mut response: Value, offset: usize, scope: &str) -> Result<Value> {
        let depth = self.req.depth;
        self.ordered
            .retain(|(_, d)| depth.is_none_or(|max| *d <= max));
        declare(&mut response);
        let budget = self.req.budget.unwrap_or(65536);
        page::page(response, &self, offset, self.req.limit, budget, scope)
    }

    fn shown(&self, node: &Node) -> Map<String, Value> {
        let instance = node.kind == NodeKind::Instance;
        let asked = |key: &String| {
            self.req
                .properties
                .as_ref()
                .is_some_and(|p| p.contains(key))
        };
        let mut shown = node.props.as_object().cloned().unwrap_or_default();
        shown.retain(|key, _| {
            key == "name"
                || asked(key)
                || (instance && matches!(&**key, "componentId" | "overrides"))
        });
        shown
    }
}

impl<F: Fn(&Node) -> Result<usize>> Entries for Outline<'_, F> {
    fn len(&self) -> usize {
        self.ordered.len()
    }

    fn entry(&self, offset: usize) -> Result<Option<Entry>> {
        let Some((node, depth)) = self.ordered.get(offset) else {
            return Ok(None);
        };
        let mut counts = Vec::new();
        if node.kind == NodeKind::Instance {
            counts.push(("childCount", (self.virtual_nodes)(node)?));
        }
        let children = self.index.child_count(&node.id);
        if self.req.depth == Some(*depth) && children > 0 {
            counts.push(("omittedChildren", children));
        }
        let shown = self.shown(node);
        let (text, item) = match print::node(node, &shown, None, None) {
            Some(line) => {
                let path = path_data::fact(node, self.req.properties.as_ref());
                let counts = counts.iter().map(|(key, count)| format!("{key}={count}"));
                (
                    commented(line, path.into_iter().chain(counts).collect()),
                    None,
                )
            }
            None => {
                let mut item = outline_entry(node, self.req.properties.as_ref());
                for (key, count) in counts {
                    item[key] = count.into();
                }
                if node.kind == NodeKind::Instance {
                    for key in ["componentId", "overrides"] {
                        if let Some(value) = shown.get(key) {
                            item[key] = value.clone();
                        }
                    }
                }
                (super::elsewhere(&node.id), Some(("nodes".to_owned(), item)))
            }
        };
        let line = Line {
            text,
            id: item.is_none().then(|| node.id.clone()),
            parent: node.parent_id.as_ref().map(|id| Parent {
                id: id.clone(),
                open: format!("@in {id}"),
            }),
        };
        Ok(Some(Entry {
            line: Some(line),
            item,
        }))
    }
}
