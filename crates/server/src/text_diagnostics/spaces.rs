//! FB-34: leading/trailing spaces of a paragraph collapse in both text measurers
//! (`crates/text/src/wrap.rs`, `renderer/text-wrap.ts`). This advisory names the
//! visible text nodes whose authored edges will not render, without echoing the text.
//! It is fixed metadata on every context page, so like measured overflow it is fitted
//! into a share of the read's byte budget and never makes a read fail on its own.
use fagent_storage::{Node, NodeKind};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) const ITEM: &str = "TEXT_SPACE_COLLAPSED";
pub(super) const SUMMARY: &str = "TEXT_SPACE_COLLAPSED_SUMMARY";
const SCOPE: &str = "full-effective-expanded-frame-before-pagination";
pub(super) const MAX_ITEMS: usize = 8;
/// These advisories may use at most this fraction (1/n) of a read's byte budget: half of
/// the measured-overflow share, so both fit next to the page in the minimum budget.
pub(super) const BUDGET_SHARE: usize = 2 * super::BUDGET_SHARE;
const MESSAGE: &str = "Leading/trailing spaces, tabs, FF and VT of a paragraph do not render (NBSP is kept). Indent with the parent container's layout padding or gap; for an instance descendant, a layout override on its parent or the instance's own layout.";

/// The characters the wrap algorithm collapses; NBSP and other spaces are kept.
fn collapsible(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{000c}' | '\u{000b}')
}

/// Edges of the paragraphs (split on LF/CR) that hold visible content and lose a space.
fn edges(text: &str) -> (bool, bool, usize) {
    let (mut leading, mut trailing, mut count) = (false, false, 0);
    for paragraph in text.split(['\n', '\r']) {
        if !paragraph.chars().any(|c| !collapsible(c)) {
            continue;
        }
        let starts = paragraph.starts_with(collapsible);
        let ends = paragraph.ends_with(collapsible);
        leading |= starts;
        trailing |= ends;
        count += usize::from(starts || ends);
    }
    (leading, trailing, count)
}

/// Scans the frame and fits the items and their summary into `budget / BUDGET_SHARE`.
pub(super) fn collapsed(nodes: &[Node], frame: &str, budget: usize) -> Vec<Value> {
    fit(scan(nodes, frame), frame, budget / BUDGET_SHARE)
}

/// Flagged visible text in the frame: authored nodes first, then virtual instance copies.
/// Copies of one master descendant (the last ID segment) with the same text fold into the
/// first one reported (`copies`); a copy whose text override differs is its own item.
pub(super) fn scan(nodes: &[Node], frame: &str) -> Vec<Value> {
    if ancestors_hidden(nodes, frame) {
        return Vec::new();
    }
    let mut children: HashMap<&str, Vec<&Node>> = HashMap::new();
    let mut root = None;
    for node in nodes {
        if node.id == frame {
            root = Some(node);
        }
        if let Some(parent) = node.parent_id.as_deref() {
            children.entry(parent).or_default().push(node);
        }
    }
    // Siblings in sort_key order, as TreeIndex::from_nodes reads them.
    for siblings in children.values_mut() {
        siblings.sort_by_key(|n| n.sort_key);
    }
    // Preorder from the frame; a hidden node prunes its whole subtree.
    let (mut authored, mut copies) = (Vec::new(), Vec::new());
    let mut pending: Vec<&Node> = root.into_iter().collect();
    while let Some(node) = pending.pop() {
        if node.props["visible"] == false {
            continue;
        }
        if node.kind == NodeKind::Text {
            let text = node.props["text"].as_str().unwrap_or("");
            if edges(text).2 > 0 {
                let list = if node.id.contains('/') {
                    &mut copies
                } else {
                    &mut authored
                };
                list.push((node, text));
            }
        }
        if let Some(list) = children.get(node.id.as_str()) {
            pending.extend(list.iter().rev());
        }
    }
    let mut items: Vec<Value> = Vec::new();
    let mut first: HashMap<(&str, &str), usize> = HashMap::new();
    for (node, text) in authored.into_iter().chain(copies) {
        let source = node.id.rsplit('/').next().unwrap_or(&node.id);
        if let Some(&at) = first.get(&(source, text)) {
            let count = items[at]["copies"].as_u64().unwrap_or(0) + 1;
            items[at]["copies"] = json!(count);
            continue;
        }
        first.insert((source, text), items.len());
        let (leading, trailing, paragraphs) = edges(text);
        let sides: Vec<&str> = [(leading, "leading"), (trailing, "trailing")]
            .into_iter()
            .filter_map(|(on, side)| on.then_some(side))
            .collect();
        items.push(json!({"code":ITEM,"nodeId":node.id,"edges":sides,"paragraphCount":paragraphs}));
    }
    items
}

/// A frame below a hidden ancestor renders nothing; walks up at most the tree depth.
fn ancestors_hidden(nodes: &[Node], frame: &str) -> bool {
    let mut current = nodes.iter().find(|n| n.id == frame);
    while let Some(node) = current {
        if node.props["visible"] == false {
            return true;
        }
        current = node
            .parent_id
            .as_deref()
            .and_then(|parent| nodes.iter().find(|n| n.id == parent));
    }
    false
}

/// Steps, the first that fits wins: up to `MAX_ITEMS` items with the full summary, fewer
/// items; then the same without the summary's message, frame and scope. The last step is
/// the compact summary alone, with counts only, returned even when it does not fit.
pub(super) fn fit(items: Vec<Value>, frame: &str, allowance: usize) -> Vec<Value> {
    if items.is_empty() {
        return items;
    }
    // Counts are nodes: each item stands for itself plus its folded `copies`.
    let nodes = |items: &[Value]| -> u64 {
        items
            .iter()
            .map(|item| 1 + item["copies"].as_u64().unwrap_or(0))
            .sum()
    };
    let total = nodes(&items);
    let shown = items.len().min(MAX_ITEMS);
    for full in [true, false] {
        for kept in (0..=shown).rev() {
            let reported = nodes(&items[..kept]);
            let mut summary = json!({"code":SUMMARY,"severity":"info",
                "reportedNodes":reported,"omittedNodes":total - reported});
            if full {
                summary["frameId"] = json!(frame);
                summary["scope"] = json!(SCOPE);
                summary["message"] = json!(MESSAGE);
            }
            let mut out = vec![summary];
            out.extend(items[..kept].iter().cloned());
            if size(&out) <= allowance || (!full && kept == 0) {
                return out;
            }
        }
    }
    unreachable!("the compact summary alone is always returned")
}

fn size(issues: &[Value]) -> usize {
    serde_json::to_vec(issues).map_or(usize::MAX, |b| b.len())
}
