//! The authored project as the panels read it: pages, their root frames and every node's
//! read-only properties. Nodes stay in the [`ReadView`] that the engine draws from too, and in
//! local mode node memory: this process holds them once.
use super::registry::Registry;
use crate::source::Design;
use fagent_storage::{ReadView, Snapshot, StorageError};
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, LazyLock},
};

const DEFAULT_SIZE: (f64, f64) = (800.0, 600.0);

pub struct Document {
    pub project_id: String,
    pub name: String,
    pub revision: u64,
    pub pages: Vec<Page>,
    view: Arc<ReadView>,
    /// Asset id → media type, for the images a scene names.
    media: HashMap<String, String>,
    registry: Registry,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub frames: Vec<FrameSpec>,
}

/// A root frame and the viewport it is computed at.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameSpec {
    pub id: String,
    pub name: String,
    pub width: f64,
    pub height: f64,
    /// The frame takes its content height, known once its scene is computed.
    pub hug: bool,
}

/// An authored node of a document.
#[derive(Debug, Clone, Copy)]
pub struct Node<'a>(&'a fagent_storage::Node);

impl<'a> Node<'a> {
    pub fn id(self) -> &'a str {
        &self.0.id
    }

    pub fn parent_id(self) -> Option<&'a str> {
        self.0.parent_id.as_deref()
    }

    pub fn kind(self) -> &'static str {
        self.0.kind.as_str()
    }

    /// Empty when a broken project stores something else than an object.
    pub fn props(self) -> &'a Map<String, Value> {
        static NONE: LazyLock<Map<String, Value>> = LazyLock::new(Map::new);
        self.0.props.as_object().unwrap_or(&NONE)
    }

    pub fn name(self) -> &'a str {
        let name = self.props().get("name").and_then(Value::as_str);
        name.unwrap_or(self.id())
    }

    /// False when the node itself is authored with `visible: false`.
    pub fn is_visible(self) -> bool {
        self.props().get("visible") != Some(&Value::Bool(false))
    }

    /// Whether the siblings after it are seen through it.
    pub fn is_mask(self) -> bool {
        let mask = self.props().get("isMask");
        mask.is_some_and(|mask| mask != &Value::Bool(false))
    }

    fn frame(self) -> FrameSpec {
        let props = self.props();
        let side = |key: &str, fallback: f64| {
            let side = props.get(key).and_then(Value::as_f64);
            side.filter(|side| *side > 0.0).unwrap_or(fallback)
        };
        FrameSpec {
            id: self.id().to_owned(),
            name: self.name().to_owned(),
            width: side("width", DEFAULT_SIZE.0),
            height: side("height", DEFAULT_SIZE.1),
            hug: props.get("height").is_some_and(|height| height == "hug"),
        }
    }
}

impl Document {
    /// Reads what a source answered; parsing the JSON of another server takes a while.
    pub fn read(design: Design) -> Result<Self, StorageError> {
        match design {
            Design::Shared(view) => Ok(Self::new(view)),
            Design::Json(json) => Self::parse(&json),
        }
    }

    /// Parses an object-format snapshot (`GET /api/v1/projects/{project}/snapshot`).
    pub fn parse(json: &str) -> Result<Self, StorageError> {
        let snapshot: Snapshot = serde_json::from_str(json)?;
        Ok(Self::new(Arc::new(ReadView::new(snapshot))))
    }

    pub fn new(view: Arc<ReadView>) -> Self {
        let header = Arc::clone(view.metadata());
        let pages = view.source().roots().map(Node);
        let pages = pages.filter(|node| node.kind() == "page");
        let page = |page: Node| {
            let frames = view.source().children(page.id()).map(Node);
            let frames = frames.filter(|node| node.kind() == "frame");
            Page {
                id: page.id().to_owned(),
                name: page.name().to_owned(),
                frames: frames.map(Node::frame).collect(),
            }
        };
        Self {
            project_id: header.project_id.clone(),
            name: header.name.clone(),
            revision: header.revision,
            pages: pages.map(page).collect(),
            media: (header.assets.iter())
                .map(|asset| (asset.id.clone(), asset.media_type.clone()))
                .collect(),
            registry: Registry::new(header),
            view,
        }
    }

    /// The nodes, for whoever else reads this revision.
    pub fn view(&self) -> &Arc<ReadView> {
        &self.view
    }

    pub fn page(&self, id: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == id)
    }

    pub fn media_type(&self, asset: &str) -> Option<&str> {
        self.media.get(asset).map(String::as_str)
    }

    /// The tokens, styles and fonts that properties refer to.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    fn authored(&self, id: &str) -> Option<Node<'_>> {
        self.view.node(id).map(Node)
    }

    /// The node behind `id`. A virtual instance child (`card/title`) answers the master's node
    /// it is drawn from, whose properties the instance may override.
    pub fn node(&self, id: &str) -> Option<Node<'_>> {
        self.authored(id)
            .or_else(|| self.authored(id.rsplit('/').next()?))
    }

    /// The instance's own overrides for a virtual child, by the path inside the instance.
    pub fn overrides(&self, id: &str) -> Option<&Map<String, Value>> {
        let (instance, path) = id.split_once('/')?;
        let overrides = self.authored(instance)?.props().get("overrides")?;
        overrides.get(path)?.as_object()
    }

    /// Whether a node of any page, or a change that an instance makes, names the asset.
    pub fn uses_asset(&self, id: &str) -> bool {
        let mut users = self.view.reference_users(&format!("asset:{id}"));
        users.next().is_some()
    }

    /// Whether `id` still names a node. A virtual instance child has to be in the component that
    /// its instance has now, at every step of its path.
    pub fn has(&self, id: &str) -> bool {
        let mut steps = id.split('/');
        let Some(mut node) = steps.next().and_then(|id| self.authored(id)) else {
            return false;
        };
        for step in steps {
            let component = node.props().get("componentId").and_then(Value::as_str);
            let inner = self.authored(step);
            let Some((component, inner)) = component.zip(inner) else {
                return false;
            };
            if !self.is_part(inner, component) {
                return false;
            }
            node = inner;
        }
        true
    }

    /// Whether `node` is below `component`, and not inside another instance there.
    fn is_part(&self, node: Node<'_>, component: &str) -> bool {
        let mut above = node.parent_id();
        // Bounded by the node count, in case a parent chain loops.
        for _ in 0..self.view.len() {
            let Some(parent) = above.and_then(|id| self.authored(id)) else {
                return false;
            };
            if parent.id() == component {
                return true;
            }
            if parent.kind() == "instance" {
                return false;
            }
            above = parent.parent_id();
        }
        false
    }

    /// The authored children of a node, in sibling order.
    pub fn children(&self, id: &str) -> Vec<Node<'_>> {
        self.view.source().children(id).map(Node).collect()
    }

    pub fn has_children(&self, id: &str) -> bool {
        self.view.source().child_count(id) > 0
    }

    /// The nodes from the page's own child down to `id`, both included. A virtual instance
    /// child ends at its instance.
    pub fn path(&self, id: &str) -> Option<Vec<Node<'_>>> {
        let mut path = vec![self.authored(id.split('/').next()?)?];
        // Bounded by the node count, in case a parent chain loops.
        while path.len() <= self.view.len() {
            let parent = self.authored(path.last()?.parent_id()?)?;
            if parent.kind() == "page" {
                path.reverse();
                return Some(path);
            }
            path.push(parent);
        }
        None
    }

    /// The page and root frame that hold `id`.
    pub fn locate(&self, id: &str) -> Option<(&Page, &FrameSpec)> {
        let top = *self.path(id)?.first()?;
        let page = self.page(top.parent_id()?)?;
        let frame = page.frames.iter().find(|frame| frame.id == top.id())?;
        Some((page, frame))
    }
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut document = f.debug_struct("Document");
        document.field("project_id", &self.project_id);
        document.field("revision", &self.revision);
        document.finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::fixture;
    use serde_json::json;

    fn document() -> Document {
        let node = |id: &str, parent: Option<&str>, sort: u32, kind: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":sort,"kind":kind,"props":props});
        fixture::document(json!({"name":"Fixture","revision":7,
            "nodes":[
                node("late", Some("home"), 2, "frame", json!({"width":320,"height":"hug"})),
                node("early", Some("home"), 1, "frame", json!({"name":"Early","width":390,"height":844})),
                node("card", Some("early"), 0, "instance",
                     json!({"componentId":"m","overrides":{"title":{"text":"Hi"}}})),
                node("home", None, 1, "page", json!({"name":"Home"})),
                node("masters", None, 0, "page", json!({"name":"Masters"})),
                node("m", Some("masters"), 0, "frame", json!({"component":{"name":"Card"}})),
                node("title", Some("m"), 0, "text", json!({"text":"Title"}))
            ],
            "assets":[{"id":"logo","mediaType":"image/png"}]
        }))
    }

    #[test]
    fn pages_and_frames_keep_sibling_order_and_sizes() {
        let doc = document();
        let pages: Vec<_> = doc.pages.iter().map(|page| page.name.as_str()).collect();
        assert_eq!(pages, ["Masters", "Home"]);
        let frames = &doc.page("home").unwrap().frames;
        assert_eq!(frames[0].name, "Early");
        assert_eq!((frames[0].width, frames[0].height), (390.0, 844.0));
        assert_eq!(frames[1].name, "late", "an unnamed node shows its ID");
        assert!(frames[1].hug && frames[1].height == DEFAULT_SIZE.1);
        assert_eq!(doc.media_type("logo"), Some("image/png"));
    }

    #[test]
    fn virtual_children_resolve_to_their_master_and_locate_their_instance() {
        let doc = document();
        assert_eq!(doc.node("card/title").unwrap().kind(), "text");
        assert_eq!(doc.overrides("card/title").unwrap()["text"], "Hi");
        assert!(doc.overrides("card").is_none());
        let (page, frame) = doc.locate("card/title").unwrap();
        assert_eq!((page.id.as_str(), frame.id.as_str()), ("home", "early"));
        assert!(doc.locate("home").is_none());
        assert!(doc.locate("gone").is_none());
        let path = doc.path("card/title").unwrap();
        let path: Vec<_> = path.iter().map(|node| node.id()).collect();
        assert_eq!(path, ["early", "card"]);
    }

    #[test]
    fn children_are_in_sibling_order() {
        let doc = document();
        let ids = |id| doc.children(id).iter().map(|n| n.id()).collect::<Vec<_>>();
        assert_eq!(ids("home"), ["early", "late"]);
        assert_eq!(ids("early"), ["card"]);
        assert!(ids("title").is_empty() && !doc.has_children("title"));
        assert!(doc.has_children("home"));
    }
}
