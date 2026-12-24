//! The authored project as the panels read it: pages, their root frames and every node's
//! read-only properties, parsed once per snapshot off the UI thread.
use super::registry::{Font, Registry, Style, Token};
use fagent_server::ApiError;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::HashMap;

const DEFAULT_SIZE: (f64, f64) = (800.0, 600.0);

#[derive(Debug, Default)]
pub struct Document {
    pub project_id: String,
    pub name: String,
    pub revision: u64,
    pub pages: Vec<Page>,
    nodes: HashMap<String, Node>,
    /// Parent ID → its children's IDs, in sibling order.
    children: HashMap<String, Vec<String>>,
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    pub parent_id: Option<String>,
    sort_key: f64,
    pub kind: String,
    #[serde(default)]
    pub props: Map<String, Value>,
}

impl Node {
    pub fn name(&self) -> &str {
        self.props
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&self.id)
    }

    /// False when the node itself is authored with `visible: false`.
    pub fn is_visible(&self) -> bool {
        self.props.get("visible") != Some(&Value::Bool(false))
    }

    fn frame(&self) -> FrameSpec {
        let side = |key: &str, fallback: f64| {
            self.props
                .get(key)
                .and_then(Value::as_f64)
                .filter(|side| *side > 0.0)
                .unwrap_or(fallback)
        };
        FrameSpec {
            id: self.id.clone(),
            name: self.name().to_owned(),
            width: side("width", DEFAULT_SIZE.0),
            height: side("height", DEFAULT_SIZE.1),
            hug: self
                .props
                .get("height")
                .is_some_and(|height| height == "hug"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wire {
    project_id: String,
    name: String,
    revision: u64,
    nodes: Vec<Node>,
    #[serde(default)]
    assets: Vec<WireAsset>,
    #[serde(default)]
    tokens: Vec<Token>,
    #[serde(default)]
    styles: Vec<Style>,
    #[serde(default)]
    fonts: Vec<Font>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireAsset {
    id: String,
    media_type: String,
}

impl Document {
    /// Parses an object-format snapshot (`GET /api/v1/projects/{project}/snapshot`).
    pub fn parse(json: &str) -> Result<Self, ApiError> {
        let mut wire: Wire = serde_json::from_str(json)?;
        // Children in sibling order, ties by ID, as storage reads them.
        wire.nodes
            .sort_by(|a, b| a.sort_key.total_cmp(&b.sort_key).then(a.id.cmp(&b.id)));
        let mut children: HashMap<String, Vec<String>> = HashMap::new();
        for node in &wire.nodes {
            if let Some(parent) = &node.parent_id {
                children
                    .entry(parent.clone())
                    .or_default()
                    .push(node.id.clone());
            }
        }
        let mut frames: HashMap<&str, Vec<FrameSpec>> = HashMap::new();
        for node in wire.nodes.iter().filter(|node| node.kind == "frame") {
            if let Some(parent) = &node.parent_id {
                frames.entry(parent).or_default().push(node.frame());
            }
        }
        let pages = wire
            .nodes
            .iter()
            .filter(|node| node.kind == "page" && node.parent_id.is_none())
            .map(|page| Page {
                id: page.id.clone(),
                name: page.name().to_owned(),
                frames: frames.get(page.id.as_str()).cloned().unwrap_or_default(),
            })
            .collect();
        Ok(Self {
            project_id: wire.project_id,
            name: wire.name,
            revision: wire.revision,
            pages,
            children,
            media: wire
                .assets
                .into_iter()
                .map(|asset| (asset.id, asset.media_type))
                .collect(),
            registry: Registry::new(wire.tokens, wire.styles, wire.fonts),
            nodes: wire
                .nodes
                .into_iter()
                .map(|node| (node.id.clone(), node))
                .collect(),
        })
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

    /// The node behind `id`. A virtual instance child (`card/title`) answers the master's node
    /// it is drawn from, whose properties the instance may override.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes
            .get(id)
            .or_else(|| self.nodes.get(id.rsplit('/').next()?))
    }

    /// The instance's own overrides for a virtual child, by the path inside the instance.
    pub fn overrides(&self, id: &str) -> Option<&Map<String, Value>> {
        let (instance, path) = id.split_once('/')?;
        self.nodes
            .get(instance)?
            .props
            .get("overrides")?
            .get(path)?
            .as_object()
    }

    /// The authored children of a node, in sibling order.
    pub fn children(&self, id: &str) -> &[String] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }

    /// The nodes from the page's own child down to `id`, both included. A virtual instance
    /// child ends at its instance.
    pub fn path(&self, id: &str) -> Option<Vec<&Node>> {
        let mut path = vec![self.nodes.get(id.split('/').next()?)?];
        // Bounded by the node count, in case a parent chain loops.
        while path.len() <= self.nodes.len() {
            let parent = self.nodes.get(path.last()?.parent_id.as_deref()?)?;
            if parent.kind == "page" {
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
        let page = self.page(top.parent_id.as_deref()?)?;
        let frame = page.frames.iter().find(|frame| frame.id == top.id)?;
        Some((page, frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn document() -> Document {
        let node = |id: &str, parent: Option<&str>, sort: u32, kind: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":sort,"kind":kind,"props":props});
        let snapshot = json!({
            "projectId":"p","name":"Fixture","revision":7,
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
        });
        Document::parse(&snapshot.to_string()).unwrap()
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
        assert_eq!(doc.node("card/title").unwrap().kind, "text");
        assert_eq!(doc.overrides("card/title").unwrap()["text"], "Hi");
        assert!(doc.overrides("card").is_none());
        let (page, frame) = doc.locate("card/title").unwrap();
        assert_eq!((page.id.as_str(), frame.id.as_str()), ("home", "early"));
        assert!(doc.locate("home").is_none());
        assert!(doc.locate("gone").is_none());
        let path = doc.path("card/title").unwrap();
        let path: Vec<_> = path.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(path, ["early", "card"]);
    }

    #[test]
    fn children_are_in_sibling_order() {
        let doc = document();
        assert_eq!(doc.children("home"), ["early", "late"]);
        assert_eq!(doc.children("early"), ["card"]);
        assert!(doc.children("title").is_empty());
    }
}
