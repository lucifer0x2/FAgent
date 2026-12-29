//! The layers card's state: the frames of one page as a tree that opens one level at a time.
//!
//! The rows on show are the whole state. A node is open only while its children have rows, so
//! closing a row forgets what was open below it.
use crate::board::{Document, Node};
use std::{collections::HashSet, sync::Arc};

/// One line of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    /// 0 for a frame of the page.
    pub depth: usize,
    /// It has children, so it can open.
    pub expandable: bool,
    pub open: bool,
    /// The node, or one around it, is authored with `visible: false`.
    pub hidden: bool,
    /// It is not drawn: the siblings after it are seen through it.
    pub mask: bool,
}

#[derive(Default)]
pub struct Layers {
    document: Option<Arc<Document>>,
    rows: Vec<Row>,
    /// The selection [`Layers::follow`] has dealt with.
    selection: Option<String>,
}

impl Layers {
    /// Shows the frames of `page`, all closed except what was open and still has a row.
    pub fn load(&mut self, document: Arc<Document>, page: &str) {
        let rows = std::mem::take(&mut self.rows);
        let open = rows.into_iter().filter(|row| row.open).map(|row| row.id);
        let mut open: HashSet<String> = open.collect();
        let frames = document.page(page).map_or(&[][..], |page| &page.frames);
        let frames = frames.iter().rev();
        let mut left: Vec<Row> = frames
            .filter_map(|frame| Some(row(&document, document.node(&frame.id)?, 0, false)))
            .collect();
        while let Some(mut row) = left.pop() {
            // Taken out of the set: a node that a broken project lists twice opens once.
            row.open = row.expandable && open.remove(&row.id);
            if row.open {
                left.extend(children(&document, &row).rev());
            }
            self.rows.push(row);
        }
        self.document = Some(document);
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn open(&mut self, index: usize) {
        let (Some(document), Some(row)) = (&self.document, self.rows.get_mut(index)) else {
            return;
        };
        if row.expandable && !row.open {
            row.open = true;
            let below: Vec<Row> = children(document, row).collect();
            self.rows.splice(index + 1..index + 1, below);
        }
    }

    pub fn close(&mut self, index: usize) {
        let Some(row) = self.rows.get_mut(index) else {
            return;
        };
        row.open = false;
        let depth = row.depth;
        let below = self.rows[index + 1..].iter();
        let below = below.take_while(|row| row.depth > depth).count();
        self.rows.drain(index + 1..index + 1 + below);
    }

    pub fn toggle(&mut self, index: usize) {
        match self.rows.get(index) {
            Some(row) if row.open => self.close(index),
            _ => self.open(index),
        }
    }

    pub fn close_all(&mut self) {
        self.rows.retain_mut(|row| {
            row.open = false;
            row.depth == 0
        });
    }

    /// Opens the rows around a selection made elsewhere, once per selection, so the user can
    /// close them again. Returns the row to bring into view.
    pub fn follow(&mut self, selection: Option<&str>) -> Option<usize> {
        if self.selection.as_deref() == selection {
            return None;
        }
        // Without a document the selection waits for it.
        let document = self.document.clone()?;
        self.keep(selection);
        let path = document.path(selection?)?;
        let (node, around) = path.split_last()?;
        for ancestor in around {
            let index = self.position(ancestor.id())?;
            self.open(index);
        }
        self.position(node.id())
    }

    /// Takes a selection made in the tree itself: no row opens and nothing scrolls.
    pub fn keep(&mut self, selection: Option<&str>) {
        self.selection = selection.map(str::to_owned);
    }

    /// The node whose row stands for the selection: a virtual instance child has none of its
    /// own, so it is its instance.
    pub fn selected(&self) -> Option<&str> {
        self.selection.as_deref()?.split('/').next()
    }

    /// Where the keyboard is: the selection's row, or while that is closed away, the row of
    /// the closest node around it.
    pub fn current(&self) -> Option<usize> {
        let path = self.document.as_ref()?.path(self.selected()?)?;
        path.iter().rev().find_map(|node| self.position(node.id()))
    }

    pub fn parent(&self, index: usize) -> Option<usize> {
        let depth = self.rows.get(index)?.depth;
        self.rows[..index].iter().rposition(|row| row.depth < depth)
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }
}

/// A closed row.
fn row(document: &Document, node: Node<'_>, depth: usize, hidden: bool) -> Row {
    Row {
        id: node.id().to_owned(),
        depth,
        expandable: document.has_children(node.id()),
        open: false,
        hidden: hidden || !node.is_visible(),
        mask: node.is_mask(),
    }
}

fn children<'a>(document: &'a Document, parent: &Row) -> impl DoubleEndedIterator<Item = Row> + 'a {
    let (depth, hidden) = (parent.depth + 1, parent.hidden);
    let nodes = document.children(&parent.id).into_iter();
    nodes.map(move |node| row(document, node, depth, hidden))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::fixture;
    use serde_json::{json, Value};

    /// `(id, parent, kind, visible)`, siblings in list order.
    type Spec<'a> = (&'a str, &'a str, &'a str, bool);

    const PROJECT: [Spec; 13] = [
        ("app", "", "page", true),
        ("other", "", "page", true),
        ("home", "app", "frame", true),
        ("cart", "app", "frame", true),
        ("elsewhere", "other", "frame", true),
        ("bar", "home", "group", true),
        ("body", "home", "group", true),
        ("time", "bar", "text", true),
        ("list", "body", "group", false),
        ("card", "body", "instance", true),
        ("item", "list", "group", true),
        ("label", "item", "text", true),
        ("total", "cart", "text", true),
    ];

    fn document(nodes: &[Spec]) -> Arc<Document> {
        let node = |(at, (id, parent, kind, visible)): (usize, &Spec)| {
            let parent = (!parent.is_empty()).then_some(*parent);
            let props = if *visible {
                json!({})
            } else {
                json!({"visible":false})
            };
            json!({"id":id,"parentId":parent,"sortKey":at,"kind":kind,"props":props})
        };
        let nodes: Vec<Value> = nodes.iter().enumerate().map(node).collect();
        Arc::new(fixture::document(json!({"nodes":nodes})))
    }

    fn layers() -> Layers {
        let mut layers = Layers::default();
        layers.load(document(&PROJECT), "app");
        layers
    }

    fn at(layers: &Layers, id: &str) -> usize {
        layers.position(id).expect(id)
    }

    /// Row IDs, indented by depth.
    fn shown(layers: &Layers) -> Vec<String> {
        let line = |row: &Row| format!("{}{}", " ".repeat(row.depth), row.id);
        layers.rows().iter().map(line).collect()
    }

    #[test]
    fn a_page_starts_closed_and_opens_one_level_at_a_time() {
        let mut layers = layers();
        assert_eq!(shown(&layers), ["home", "cart"]);
        layers.toggle(0);
        assert_eq!(shown(&layers), ["home", " bar", " body", "cart"]);
        layers.toggle(2);
        assert_eq!(
            shown(&layers),
            ["home", " bar", " body", "  list", "  card", "cart"]
        );
        let card = at(&layers, "card");
        assert!(!layers.rows()[card].expandable);
        layers.toggle(card);
        assert!(!layers.rows()[card].open && layers.rows().len() == 6);
    }

    #[test]
    fn closing_a_row_forgets_what_was_open_below_it() {
        let mut layers = layers();
        layers.follow(Some("label"));
        layers.toggle(at(&layers, "bar"));
        layers.toggle(0);
        assert_eq!(shown(&layers), ["home", "cart"]);
        layers.toggle(0);
        assert_eq!(shown(&layers), ["home", " bar", " body", "cart"]);
        layers.follow(Some("total"));
        layers.close_all();
        assert_eq!(shown(&layers), ["home", "cart"]);
        assert!(layers.rows().iter().all(|row| !row.open));
    }

    #[test]
    fn a_selection_opens_its_ancestors_only_and_only_once() {
        let mut layers = layers();
        let list = layers.follow(Some("list"));
        assert_eq!(
            shown(&layers),
            ["home", " bar", " body", "  list", "  card", "cart"]
        );
        assert_eq!(list, Some(3));
        assert!(!layers.rows()[3].open, "the node itself stays closed");
        layers.close(0);
        assert_eq!(layers.follow(Some("list")), None);
        assert_eq!(shown(&layers), ["home", "cart"]);
        assert_eq!(layers.current(), Some(0), "the keyboard starts at `home`");
        assert_eq!(layers.follow(Some("time")), Some(2));
        assert_eq!(
            shown(&layers),
            ["home", " bar", "  time", " body", "cart"],
            "what was closed stays closed"
        );
    }

    #[test]
    fn a_virtual_child_is_shown_by_its_instance() {
        let mut layers = layers();
        let row = layers.follow(Some("card/slot/title"));
        assert_eq!(row, Some(at(&layers, "card")));
        assert_eq!(layers.selected(), Some("card"));
        assert_eq!(layers.current(), row);
    }

    #[test]
    fn a_selection_made_in_the_tree_moves_nothing() {
        let mut layers = layers();
        layers.keep(Some("home"));
        assert_eq!(layers.follow(Some("home")), None);
        assert_eq!(shown(&layers), ["home", "cart"]);
    }

    #[test]
    fn a_selection_waits_for_the_document_and_ignores_other_pages() {
        let mut layers = Layers::default();
        assert_eq!(layers.follow(Some("bar")), None);
        layers.load(document(&PROJECT), "app");
        assert_eq!(layers.follow(Some("bar")), Some(1));
        assert_eq!(layers.follow(Some("elsewhere")), None);
        assert_eq!(layers.follow(Some("gone")), None);
        assert_eq!(layers.current(), None);
        assert_eq!(shown(&layers), ["home", " bar", " body", "cart"]);
    }

    #[test]
    fn a_new_revision_keeps_what_is_open_and_drops_what_is_gone() {
        let mut layers = layers();
        layers.follow(Some("label"));
        layers.toggle(at(&layers, "bar"));
        let mut next: Vec<Spec> = PROJECT.to_vec();
        next.retain(|(id, ..)| !["list", "item", "label"].contains(id));
        next.insert(5, ("new", "home", "group", true));
        next.push(("inner", "new", "text", true));
        layers.load(document(&next), "app");
        assert_eq!(
            shown(&layers),
            ["home", " new", " bar", "  time", " body", "  card", "cart"]
        );
        // A row that comes back is closed: it was forgotten with the revision that dropped it.
        layers.load(document(&PROJECT), "app");
        assert!(!layers.rows()[at(&layers, "list")].open);
        layers.load(document(&PROJECT), "other");
        layers.load(document(&PROJECT), "app");
        assert_eq!(shown(&layers), ["home", "cart"]);
    }

    #[test]
    fn hidden_nodes_hide_everything_inside() {
        let mut layers = layers();
        layers.follow(Some("label"));
        let hidden = layers.rows().iter().filter(|row| row.hidden);
        let hidden: Vec<_> = hidden.map(|row| row.id.as_str()).collect();
        assert_eq!(hidden, ["list", "item", "label"]);
    }

    #[test]
    fn a_layer_that_masks_others_is_marked() {
        let node = |id: &str, parent: Option<&str>, kind: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props});
        let nodes = json!([
            node("app", None, "page", json!({})),
            node("home", Some("app"), "frame", json!({})),
            node("a", Some("home"), "text", json!({"isMask":true})),
            node("b", Some("home"), "text", json!({"isMask":"luminance"})),
            node(
                "c",
                Some("home"),
                "text",
                json!({"isMask":false,"mask":"#000"})
            ),
        ]);
        let mut layers = Layers::default();
        layers.load(Arc::new(fixture::document(json!({"nodes":nodes}))), "app");
        layers.open(0);
        let masks = layers.rows().iter().filter(|row| row.mask);
        assert_eq!(masks.map(|row| &*row.id).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn broken_parents_do_not_loop() {
        let broken = [
            ("app", "", "page", true),
            ("home", "app", "frame", true),
            // Its own child as well as the page's.
            ("home", "home", "frame", true),
            ("a", "b", "group", true),
            ("b", "a", "group", true),
        ];
        let mut layers = Layers::default();
        layers.load(document(&broken), "app");
        assert_eq!(layers.follow(Some("a")), None);
        layers.open(0);
        layers.load(document(&broken), "app");
        assert_eq!(shown(&layers), ["home", " home"]);
    }

    #[test]
    fn parents_are_found_from_any_depth() {
        let mut layers = layers();
        layers.follow(Some("label"));
        let parents = |id: &str| {
            let index = layers.parent(at(&layers, id))?;
            Some(layers.rows()[index].id.as_str())
        };
        assert_eq!(parents("label"), Some("item"));
        assert_eq!(parents("card"), Some("body"));
        assert_eq!(parents("cart"), None);
    }
}
