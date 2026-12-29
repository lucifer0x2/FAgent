//! One node line into `create_node`: its ID (written, or from `auto_id`), parent, props and
//! the defaults written for it. Every `comp` above it in the source records it as a master
//! descendant, so a later `use` of that comp can check its override targets; `@in` a node of
//! this source goes on with the masters that node is in. An `icon` is a master without any.
use super::auto_id::Siblings;
use super::defaults::{self, Parent};
use super::error::{Class, Result};
use super::instance_keys;
use super::keys::effective_key;
use super::parser::{Kind, NodeStmt, Part};
use super::props::{self, Target};
use super::value::{self, is_null};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// An open container: the node (or `@in` target) that deeper lines nest under.
pub struct Open {
    /// The depth of its line. A line that jumps to the right leaves out the levels between.
    pub depth: usize,
    pub id: String,
    /// The nearest ID written with `#id` (or the `@in` parent) at or above this node.
    pub anchor: String,
    pub children: usize,
    pub siblings: Siblings,
    /// The container's layout, or `None` under `@in` (stored parent unknown here) and
    /// under `use` (its children fill master slots).
    pub parent: Option<Parent>,
    /// The `@in` line: its children name their own IDs, and it must have at least one.
    pub within: Option<super::lexer::Token>,
    /// The masters this line adds a descendant to for each line under it: a master itself, or
    /// all those around the node an `@in` line names.
    pub masters: Vec<String>,
    /// A page line: frames directly under it are root frames.
    pub page: bool,
}

/// What the compiler knows across lines: used IDs (with their line), descendants of each
/// `comp` and `icon`, and the IDs it generated (with their line).
#[derive(Default)]
pub struct Batch {
    pub ids: HashMap<String, usize>,
    masters: HashMap<String, Vec<String>>,
    /// Masters with a descendant not known here: an error kept it from being read, or it was
    /// moved or copied there.
    partial: HashSet<String>,
    /// The masters each node of this source is in, itself included; none has no entry.
    around: HashMap<String, Vec<String>>,
    /// Nothing is kept of masters any more (see `forget_masters`).
    forgotten: bool,
    pub auto_ids: Vec<(usize, String)>,
}

/// The parent of lines under one that could not be read.
pub const UNKNOWN: &str = "-";

impl Open {
    /// A container at `depth` nothing is known about.
    pub fn unknown(depth: usize) -> Self {
        Self {
            depth,
            id: UNKNOWN.into(),
            anchor: UNKNOWN.into(),
            children: 0,
            siblings: Siblings::default(),
            parent: None,
            within: None,
            masters: Vec::new(),
            page: false,
        }
    }

    /// `@in id` at `depth`, written at `at`.
    pub fn within(depth: usize, id: String, at: super::lexer::Token, batch: &Batch) -> Self {
        Self {
            depth,
            anchor: id.clone(),
            children: 0,
            siblings: Siblings::default(),
            parent: None,
            within: Some(at),
            masters: batch.around(&id),
            // The stored parent's kind is not known here.
            page: false,
            id,
        }
    }
}

impl Batch {
    /// Registers `id`, created on `line` under `stack`; without one, the masters above miss a
    /// descendant this source does not name.
    fn created(&mut self, id: Option<&str>, kind: Option<Kind>, line: usize, stack: &[Open]) {
        if self.forgotten {
            if let Some(id) = id {
                self.ids.entry(id.to_owned()).or_insert(line);
            }
            return;
        }
        // What is above an `@in` line is not above its children.
        let start = stack.iter().rposition(|open| open.within.is_some());
        let mut around: Vec<String> = Vec::new();
        for master in stack[start.unwrap_or(0)..].iter().flat_map(|o| &o.masters) {
            let descendants = self.masters.entry(master.clone()).or_default();
            match id {
                Some(id) => descendants.push(id.to_owned()),
                None => drop(self.partial.insert(master.clone())),
            }
            around.push(master.clone());
        }
        let Some(id) = id else { return };
        self.ids.entry(id.to_owned()).or_insert(line);
        if kind.is_some_and(Kind::master) {
            around.push(id.to_owned());
        }
        if kind == Some(Kind::Icon) {
            // No node goes into a vector, so all its descendants are known: none.
            self.masters.entry(id.to_owned()).or_default();
        }
        if !around.is_empty() {
            self.around.insert(id.to_owned(), around);
        }
    }

    /// Which descendants a master has is unknown once any nesting is wrong. Nothing is kept of
    /// them from then on: a line may be in very many masters, and lines with an error have no
    /// limit of their own.
    pub fn forget_masters(&mut self) {
        if !self.forgotten {
            self.forgotten = true;
            self.masters.clear();
            self.partial.clear();
            self.around.clear();
        }
    }

    /// The IDs held for masters.
    #[cfg(test)]
    pub fn kept(&self) -> usize {
        let lists = self.masters.values().chain(self.around.values());
        lists.map(Vec::len).sum()
    }

    /// Notes that a node with descendants of its own came to stand in or beside `id`.
    pub fn joined(&mut self, id: &str) {
        self.partial.extend(self.around(id));
    }

    /// The masters node `id` of this source is in, itself included.
    pub fn around(&self, id: &str) -> Vec<String> {
        self.around.get(id).cloned().unwrap_or_default()
    }

    /// The descendants of a master written in this source, when all of them are known.
    fn descendants(&self, master: &str) -> Option<&[String]> {
        let known = !self.partial.contains(master);
        let descendants = self.masters.get(master).filter(|_| known);
        descendants.map(Vec::as_slice)
    }
}

/// The deepest a line may be nested under `stack`.
pub fn depth(stack: &[Open]) -> usize {
    stack.last().map_or(0, |open| open.depth + 1)
}

/// Checks that `node` may sit under `parent`.
pub fn placement(node: &NodeStmt, parent: Option<&Open>) -> Result<()> {
    let head = &node.head;
    let (class, message) = match (parent, node.kind) {
        (None, Kind::Page) if node.id.is_none() => (
            Class::Placed,
            "A root page needs #id, e.g. page#home; a generated ID would collide with the next batch's",
        ),
        (None, Kind::Page) => return Ok(()),
        (None, _) => (
            Class::Nesting,
            "Only pages sit at the root; nest this under a page, or under @in <parentId>",
        ),
        (Some(_), Kind::Page) => (Class::Nesting, "A page must not be indented"),
        (Some(open), _) if open.within.is_some() && node.id.is_none() => {
            (Class::Placed, "Nodes directly under @in need #id")
        }
        (Some(_), _) => return Ok(()),
    };
    Err(head.error(message).class(class))
}

/// What a node line says on its own.
pub struct Written {
    id: Option<String>,
    index: Option<Value>,
    component_name: Option<String>,
    props: Map<String, Value>,
}

/// Reads the parts of `node` into props and checks a `use` against its master.
pub fn read(node: &NodeStmt, batch: &Batch) -> Result<Written> {
    let (index, component_name, parts) = take_special(node)?;
    let target = match node.kind {
        Kind::Use => Target::Instance,
        _ => Target::Node,
    };
    let text_key = if node.kind == Kind::Text {
        "text"
    } else {
        "name"
    };
    let mut props = props::build(&parts, target, Some(text_key))?;
    let id = node.id.as_ref().map(value::id).transpose()?;
    if let Some(component) = &node.component {
        let master = value::id(component)?;
        instance_keys::check(&parts, batch.descendants(&master))?;
        props.insert("componentId".into(), json!(master));
    }
    Ok(Written {
        id,
        index,
        component_name,
        props,
    })
}

/// Fails when an earlier line of the source wrote the same `#id`.
pub fn unused(node: &NodeStmt, batch: &Batch) -> Result<()> {
    let Some(at) = &node.id else { return Ok(()) };
    match batch.ids.get(&at.text) {
        Some(first) => {
            let id = &at.text;
            Err(at.error(format!("Duplicate ID `{id}` (first used on line {first})")))
        }
        None => Ok(()),
    }
}

/// Compiles `node` under the innermost open container and opens it in turn.
pub fn create(
    node: &NodeStmt,
    written: Written,
    stack: &mut Vec<Open>,
    batch: &mut Batch,
) -> Result<Value> {
    let head = &node.head;
    let mut props = written.props;
    let under_page = stack.last().is_some_and(|open| open.page);
    if node.kind == Kind::Frame && under_page && !props.contains_key("height") {
        if !defaults::root_hugs(&props) {
            let error = head.error("root frames need h=<n>, or h=hug with row/col");
            return Err(error.class(Class::Placed));
        }
        props.insert("height".into(), json!("hug"));
    }
    let parent = stack.last_mut();
    let parent_id = parent.as_ref().map(|open| open.id.clone());
    let id = match (&written.id, parent) {
        (Some(id), _) => id.clone(),
        (None, None) => unreachable!("a root page has #id"),
        (None, Some(open)) => {
            let taken = |id: &str| batch.ids.contains_key(id);
            let source_kind = head.text.split(['#', '.']).next().unwrap_or("node");
            let id = open
                .siblings
                .next(&open.anchor, &open.id, source_kind, &props, taken);
            batch.auto_ids.push((head.line, id.clone()));
            id
        }
    };
    let text_size = match stack.last_mut() {
        Some(open) => {
            open.children += 1;
            defaults::text_size(open.parent.as_ref())
        }
        None => (None, None),
    };
    let master = node.kind.master();
    batch.created(Some(&id), Some(node.kind), head.line, stack);
    match node.kind {
        Kind::Text => {
            let (width, height) = text_size;
            for (key, size) in [("width", width), ("height", height)] {
                if let Some(size) = size {
                    props.entry(key).or_insert(json!(size));
                }
            }
            // `w=null`, `h=null`: the size stays unset instead of taking its default.
            for key in node.parts.iter().filter_map(null_size) {
                if props.get(key) == Some(&Value::Null) {
                    props.remove(key);
                }
            }
        }
        Kind::Comp | Kind::Icon => {
            let name = written.component_name.unwrap_or_else(|| id.clone());
            props.entry("component").or_insert(json!({ "name": name }));
        }
        _ => {}
    }
    let anchor = match (&written.id, stack.last()) {
        (None, Some(open)) => open.anchor.clone(),
        _ => id.clone(),
    };
    stack.push(Open {
        depth: depth(stack),
        id: id.clone(),
        anchor,
        children: 0,
        siblings: Siblings::default(),
        // Slot content under a `use` takes its layout from a master slot, unknown here,
        // so no size defaults are written (as under `@in`).
        parent: (node.kind != Kind::Use).then(|| Parent::of(&props)),
        within: None,
        masters: master.then(|| id.clone()).into_iter().collect(),
        page: node.kind == Kind::Page,
    });
    let mut op = json!({"op":"create_node","id":id,"kind":kind(node.kind),
        "parentId":parent_id,"props":props});
    if let Some(index) = written.index {
        op["index"] = index;
    }
    Ok(op)
}

/// The size an attribute writes as a bare `null`.
fn null_size(part: &Part) -> Option<&'static str> {
    match part {
        Part::Attr(key, raw) if is_null(raw) => {
            effective_key(&key.text).filter(|key| matches!(*key, "width" | "height"))
        }
        _ => None,
    }
}

/// The attributes of a line in which a bare `null` is a mistake.
pub fn without_text_sizes(node: &NodeStmt) -> impl Iterator<Item = &Part> {
    let sizes = node.kind == Kind::Text;
    let parts = node.parts.iter();
    parts.filter(move |part| !sizes || null_size(part).is_none())
}

/// Opens a line with an error, so that the lines under it are still checked: with its ID and
/// kind when its head could be read, else as a container nothing is known about.
pub fn recover(node: Option<&NodeStmt>, line: usize, stack: &mut Vec<Open>, batch: &mut Batch) {
    let id = node.and_then(|node| value::id(node.id.as_ref()?).ok());
    let kind = node.map(|node| node.kind);
    batch.created(id.as_deref(), kind, line, stack);
    if let Some(parent) = stack.last_mut() {
        parent.children += 1;
    }
    let mut open = Open::unknown(depth(stack));
    if let Some(node) = node {
        open.page = node.kind == Kind::Page;
    }
    if let Some(id) = id {
        let master = kind.is_some_and(Kind::master);
        open.masters.extend(master.then(|| id.clone()));
        open.anchor = id.clone();
        open.id = id;
    }
    stack.push(open);
}

/// Splits off `index=` (an operation field, not a prop) and a component's `name=`.
fn take_special(node: &NodeStmt) -> Result<(Option<Value>, Option<String>, Vec<Part>)> {
    let (mut index, mut name, mut parts) = (None, None, Vec::new());
    for part in &node.parts {
        match part {
            Part::Attr(key, raw) if key.text == "index" => index = Some(value::index(raw)?),
            Part::Attr(key, raw) if key.text == "name" && node.kind.master() => {
                match value::literal(raw)? {
                    Value::String(text) => name = Some(text),
                    _ => {
                        return Err(
                            raw.error("A component name is text: name=Input or name=\"Sign in\"")
                        )
                    }
                }
            }
            _ => parts.push(part.clone()),
        }
    }
    Ok((index, name, parts))
}

fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Page => "page",
        Kind::Frame | Kind::Comp => "frame",
        Kind::Group => "group",
        Kind::Rect => "rectangle",
        Kind::Text => "text",
        Kind::Image => "image",
        Kind::Use => "instance",
        Kind::Vector | Kind::Icon => "vector",
    }
}
