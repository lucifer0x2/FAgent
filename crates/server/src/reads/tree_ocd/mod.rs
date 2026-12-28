//! `nodeFormat:"ocd"` of `get_design_context`: the scope as OCD source in one `source` string
//! instead of `nodes`, `components`, `tokens` and `styles`. In order: the tokens and styles the
//! frame references, each needed master once, then the frame's tree. A statement holds authored
//! values only; what the JSON forms add beside `props` and the statement does not show follows
//! it as a comment (`facts`). Everything else keeps its own response field.
//!
//! Lines are printed by `crate::ocd::print`, which reads each one back. What OCD cannot say
//! stays in its JSON form (`nodes`, `tokens`, `styles`) on the same page, with a comment in its
//! place in the tree.
mod facts;
mod items;
mod outline;
mod page;
mod resolve;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_compare;
#[cfg(test)]
mod tests_copy;
#[cfg(test)]
mod tests_decode;
#[cfg(test)]
mod tests_fixture;
#[cfg(test)]
mod tests_generate;
#[cfg(test)]
mod tests_random;
#[cfg(test)]
mod tests_values;

use super::{
    animated, compact::Referenced, index::TreeIndex, pagination, viewports::Computed, NodeFormat,
    ReadRequest,
};
use crate::error::Result;
use fagent_storage::{Node, NodeKind, Snapshot};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const FORMAT: &str = "ocd-v1";
/// Declared in `computed`, so only a read with measurements pays for it.
const BOUNDS: &str =
    "x,y,width,height per viewport, split by ;. bounds and lines are written once when equal in all";

/// What one read prints from.
pub(super) struct Source<'a> {
    pub snapshot: &'a Snapshot,
    pub req: &'a ReadRequest,
    /// The requested theme.
    pub theme: &'a str,
    /// The tree of the scope: authored nodes, or expanded ones with `instances:"expand"`.
    pub index: &'a TreeIndex<'a>,
    pub authored: &'a TreeIndex<'a>,
    pub expanded: &'a TreeIndex<'a>,
    /// Resolved nodes with their `effectiveTheme`.
    pub resolved: &'a HashMap<&'a str, &'a Node>,
    pub computed: Option<&'a Computed>,
    /// The scope in preorder with depths, before the `depth` cut.
    pub ordered: &'a [(&'a Node, usize)],
    pub referenced: &'a Referenced,
}

/// Literal token values at the read's theme and at every theme a printed node is under.
type Themes = BTreeMap<String, BTreeMap<String, Value>>;

/// The entries of one read, printed when a page takes them.
pub(super) struct Writer<'a> {
    source: Source<'a>,
    themes: Themes,
    items: Vec<items::Item<'a>>,
}

/// The entries of a read, by offset.
trait Entries {
    fn len(&self) -> usize;
    /// `None` past the end.
    fn entry(&self, offset: usize) -> Result<Option<Entry>>;
}

/// One entry: a statement of the source, an item of a response array, or both when the
/// statement is only a comment that points at the item.
struct Entry {
    line: Option<Line>,
    item: Option<(String, Value)>,
}

struct Line {
    /// The statement and its comment. Further lines are comments about its virtual children.
    text: String,
    /// The node that later lines may nest under; `None` for tokens, styles and a line that is
    /// only a comment.
    id: Option<String>,
    /// `None` at the root of the source.
    parent: Option<Parent>,
}

struct Parent {
    id: String,
    /// The line that opens it when no line above on this page does.
    open: String,
}

impl<'a> Writer<'a> {
    /// `tokens` gives every token's literal value at a theme; `fields` are the entries of the
    /// response arrays (notes, assets, fonts), which follow the source.
    fn new(
        source: Source<'a>,
        tokens: impl Fn(&str) -> Result<BTreeMap<String, Value>>,
        fields: Vec<(String, Value)>,
    ) -> Result<Self> {
        let items = items::items(&source, fields);
        let printed = items.iter().filter_map(|item| match item {
            items::Item::Node(placed) => source.resolved.get(placed.node.id.as_str()),
            _ => None,
        });
        let mut themes = Themes::new();
        let used = printed.map(|n| resolve::effective(n));
        for theme in used.chain([source.theme]) {
            if !themes.contains_key(theme) {
                themes.insert(theme.to_owned(), tokens(theme)?);
            }
        }
        Ok(Self {
            source,
            themes,
            items,
        })
    }

    /// The entry at `offset` as a page item, for measuring what must fit beside it: no smaller
    /// than what `page` writes for it when it is the first.
    fn item(&self, offset: usize) -> Result<Option<(String, Value)>> {
        let Some(entry) = self.entry(offset)? else {
            return Ok(None);
        };
        let Some(line) = entry.line else {
            return Ok(entry.item);
        };
        let mut parts = vec![json!(page::place(&line, &[]).0)];
        parts.extend(entry.item.map(|(field, item)| json!({ field: [item] })));
        Ok(Some(("source".into(), Value::Array(parts))))
    }
}

pub(super) use outline::Outline;

/// The pages this form prints above the scope and above the `masters` it needs, none for
/// another form. A page stands there with all its props, so what they name is referenced too.
pub(super) fn pages<'a>(
    index: &TreeIndex<'a>,
    scope: &Node,
    masters: &[&Node],
    req: &ReadRequest,
) -> Vec<&'a Node> {
    if !matches!(req.node_format, Some(NodeFormat::Ocd)) {
        return Vec::new();
    }
    let expand = req.instances.as_deref() == Some("expand");
    let printed = masters.iter().copied().filter(|_| !expand).chain([scope]);
    let above = printed.filter_map(|node| index.get(node.parent_id.as_deref()?));
    above.filter(|node| node.kind == NodeKind::Page).collect()
}

/// Turns the start of a response into this form: `source` instead of the arrays it replaces,
/// and no echo of request fields.
pub(super) fn declare(response: &mut Value) {
    if let Some(fields) = response.as_object_mut() {
        fields.remove("nodes");
        fields.remove("limits");
        fields.remove("resolvedPropsMode");
        fields.retain(|key, value| key != "viewport" || !value.is_null());
    }
    response["nodeFormat"] = json!(FORMAT);
    response["source"] = json!("");
}

/// The comment in place of a node that no line can say.
fn elsewhere(id: &str) -> String {
    format!("// {id} is in nodes: OCD cannot say it")
}

/// Whether an entry of a JSON context keeps its own array here.
pub(super) fn is_item((field, _): &(String, Value)) -> bool {
    matches!(field.as_str(), "notes" | "assets" | "fonts")
}

/// The page of the read at `offset`: `response` with the frame-wide fields, the statements the
/// budget holds and then `fields`.
pub(super) fn respond(
    mut response: Value,
    source: Source,
    tokens: impl Fn(&str) -> Result<BTreeMap<String, Value>>,
    fields: Vec<(String, Value)>,
    offset: usize,
    scope: &str,
) -> Result<Value> {
    let budget = source.req.budget.unwrap_or(65536);
    let limit = source.req.limit;
    let ordered = source.ordered;
    if source.computed.is_some() {
        response["computed"]["boundsFormat"] = json!(BOUNDS);
    }
    let writer = Writer::new(source, tokens, fields)?;
    if animated::has_tracks(ordered) {
        let first = writer.item(offset)?;
        let headroom =
            pagination::metadata_headroom(&response, first.as_ref(), offset, budget, scope)?;
        animated::include(&mut response, ordered, headroom.min(budget / 4))?;
    }
    page::page(response, &writer, offset, limit, budget, scope)
}
