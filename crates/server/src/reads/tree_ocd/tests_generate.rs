//! Random committed projects for the OCD form: nested masters on pages, inside frames and
//! inside each other, slots, overrides through nested instances, themes, breakpoints, hidden
//! ancestors, links, notes and IDs that look like syntax. A project follows from its seed and its
//! [`Kinds`].
use super::tests_fixture::Project;
use super::tests_values::Random;
use serde_json::{json, Map, Value};

const THEMES: [&str; 4] = ["night", "day", "type", "resolved"];
/// IDs that look like something else on a line.
const ODD: [&str; 24] = [
    "fill",
    "w",
    "row",
    "text",
    "index",
    "props",
    "name",
    "p",
    "x",
    "true",
    "null",
    "5x10",
    "page",
    "use",
    "-dash",
    "_u",
    "0",
    "clip",
    "overrides",
    "comp",
    "layout",
    "visible",
    "h",
    "wrap",
];

struct Master {
    id: String,
    /// Override targets with their kind, through nested instances too.
    targets: Vec<(String, &'static str)>,
    slots: Vec<String>,
}

struct Generator<'r> {
    r: &'r mut Random,
    ops: Vec<Value>,
    masters: Vec<Master>,
    /// Pages and frames directly under one.
    frames: Vec<String>,
    odd: Vec<&'static str>,
    next: usize,
    image: String,
    /// Pages with props of their own, and IDs that pass 128 characters inside an instance.
    extras: bool,
    kinds: Kinds,
}

/// The vectors in a project. A seed gives the project it gave before a value here existed.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Kinds {
    WithoutVectors,
    Vectors,
    /// Also vectors that are components, and their instances.
    Icons,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Page,
    Master,
    Screen,
}

/// A committed random project and the frames to read. Without `extras` a seed still gives the
/// project it always did.
pub fn project(r: &mut Random, kinds: Kinds, extras: bool) -> (Project, Vec<String>) {
    let project = Project::empty();
    let odd = ODD.to_vec();
    let mut g = Generator {
        r,
        ops: Vec::new(),
        masters: Vec::new(),
        frames: Vec::new(),
        odd,
        next: 0,
        image: project.image.clone(),
        extras,
        kinds,
    };
    g.resources();
    for page in ["library", "home"] {
        let mut props = if g.r.one_in(2) {
            json!({"name":page})
        } else {
            json!({})
        };
        if extras {
            let own = g.r.page_props();
            props.as_object_mut().unwrap().extend(own);
        }
        g.create(page, "page", None, props);
    }
    for _ in 0..1 + g.r.below(4) {
        let parent = g.r.pick(&["library", "library", "home"]);
        g.master(parent, Place::Page, 0);
    }
    for _ in 0..1 + g.r.below(3) {
        let page = g.r.pick(&["library", "home", "home"]);
        let id = g.id();
        g.frames.push(id.clone());
        let mut props = g.box_props(Place::Page, "frame");
        props["width"] = json!(300 + g.r.below(200));
        if props["height"] != "hug" || props.get("layout").is_none() {
            props["height"] = json!(400);
        }
        g.create(&id, "frame", Some(page), props);
        g.children(&id, Place::Screen, 0);
    }
    g.notes();
    let ops = settle(&project, std::mem::take(&mut g.ops));
    let created: Vec<_> = ops.iter().filter(|op| op["op"] == "create_node").collect();
    let frames = created.iter().filter(|op| op["kind"] == "frame");
    let frames = frames.map(|op| op["id"].as_str().unwrap().to_owned());
    (project, frames.collect())
}

/// Commits what storage accepts, one operation after the other: a prop it names in an error
/// goes, else the whole operation.
fn settle(project: &Project, ops: Vec<Value>) -> Vec<Value> {
    let mut done = Vec::new();
    for mut op in ops {
        while let Err(error) = project.try_apply(json!([op])) {
            let field = error.field.unwrap_or_default();
            let field = field.trim_start_matches("props.");
            let key = field.split(['.', '[']).next().unwrap();
            let props = op["props"].as_object_mut();
            if props.and_then(|props| props.remove(key)).is_none() {
                op = Value::Null;
                break;
            }
        }
        done.extend((!op.is_null()).then_some(op));
    }
    done
}

impl Generator<'_> {
    fn box_props(&mut self, place: Place, kind: &str) -> Value {
        let links = (place == Place::Screen).then_some(&self.frames[..]);
        self.r.box_props(kind, links)
    }

    fn id(&mut self) -> String {
        if self.r.one_in(6) && !self.odd.is_empty() {
            let at = self.r.below(self.odd.len());
            return self.odd.remove(at).to_owned();
        }
        self.next += 1;
        // Not in creation order.
        let id = format!("{}{}", self.r.pick(&["a", "m-", "z_", "k"]), self.next);
        match self.extras && self.r.one_in(4) {
            true => format!("{id}{}", "-long".repeat(8 + self.r.below(10))),
            false => id,
        }
    }

    fn create(&mut self, id: &str, kind: &str, parent: Option<&str>, props: Value) {
        let mut op =
            json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props});
        if parent.is_some() && self.r.one_in(4) {
            op["index"] = json!(0);
        }
        self.ops.push(op);
    }

    fn resources(&mut self) {
        for (id, kind, values) in [
            ("ink", "color", ["#111", "#EEE", "#0f08"]),
            ("9", "color", ["#222222", "#ffffff", "#22222280"]),
            ("gap", "dimension", ["8", "12", "0"]),
            ("half", "number", ["0.5", "0.25", "1"]),
            ("bold", "number", ["700", "400", "700"]),
        ] {
            let literal = |text: &str| serde_json::from_str(text).unwrap_or(json!(text));
            for alias in [false, true] {
                let own = if alias {
                    format!("a-{id}")
                } else {
                    id.to_owned()
                };
                let value = |r: &mut Random| match alias && r.one_in(2) {
                    true => json!({ "aliasId": id }),
                    false => literal(r.pick(&values)),
                };
                let mut token = value(self.r);
                if self.r.one_in(2) {
                    let themes = (0..1 + self.r.below(3))
                        .map(|_| (self.r.pick(&THEMES).to_owned(), value(self.r)))
                        .collect::<Map<_, _>>();
                    token = json!({"default":token,"themes":themes});
                }
                let name = self.r.pick(&[own.as_str(), "A \"name\""]);
                self.ops.push(json!({"op":"upsert_token","token":{"id":own,"name":name,"type":kind,"value":token}}));
            }
        }
        for (id, kind, value) in [
            (
                "t1",
                "text",
                json!({"fontId":"lato","fontSize":14,"lineHeight":20,"fill":{"tokenId":"ink"}}),
            ),
            (
                "t2",
                "text",
                json!({"fontFamily":"Lato","fontWeight":{"tokenId":"bold"},"fontSize":{"tokenId":"gap"},"lineHeight":24}),
            ),
            ("t3", "text", json!({"fill":{"tokenId":"a-ink"}})),
            ("f1", "fill", json!({"tokenId":"a-9"})),
            (
                "5x1",
                "fill",
                json!({"type":"linear","stops":[[0,"#fff"],[1,{"tokenId":"ink"}]]}),
            ),
        ] {
            self.ops.push(
                json!({"op":"upsert_style","style":{"id":id,"name":id,"kind":kind,"value":value}}),
            );
        }
    }

    /// A component frame under `parent` with its tree, and what an instance may override.
    fn master(&mut self, parent: &str, place: Place, depth: usize) {
        let id = self.id();
        let mut props = self.box_props(Place::Master, "frame");
        props["component"] = json!({"name": self.r.pick(&["Card", "a b", "m"])});
        if place == Place::Page {
            props["width"] = json!(100);
            props["height"] = json!(60);
        }
        self.create(&id, "frame", Some(parent), props);
        let start = self.ops.len();
        self.children(&id, Place::Master, depth + 1);
        let (mut targets, mut slots) = (Vec::new(), Vec::new());
        for op in &self.ops[start..] {
            let own = op["id"].as_str().unwrap().to_owned();
            let kind = KINDS.iter().find(|kind| op["kind"] == **kind).unwrap();
            if op["props"]["slot"] == true {
                slots.push(own.clone());
            }
            if let Some(nested) = op["props"]["componentId"].as_str() {
                let nested = self.masters.iter().find(|m| m.id == nested).unwrap();
                let through = nested.targets.iter();
                targets.extend(through.map(|(t, kind)| (format!("{own}/{t}"), *kind)));
            }
            targets.push((own, *kind));
        }
        self.masters.push(Master { id, targets, slots });
    }

    fn children(&mut self, parent: &str, place: Place, depth: usize) {
        if depth > 4 {
            return;
        }
        let choices = match self.kinds {
            Kinds::WithoutVectors => 12,
            Kinds::Vectors => 15,
            Kinds::Icons => 18,
        };
        for _ in 0..1 + self.r.below(5) {
            match self.r.below(choices) {
                15.. => self.icon(parent),
                12.. => {
                    let id = self.id();
                    let props = self.r.vector_props();
                    self.create(&id, "vector", Some(parent), props);
                }
                0..=2 => {
                    let id = self.id();
                    let props = self.r.text_props();
                    self.create(&id, "text", Some(parent), props);
                }
                3 | 4 => {
                    let id = self.id();
                    let props = self.box_props(place, "rectangle");
                    self.create(&id, "rectangle", Some(parent), props);
                }
                5 | 6 => {
                    let id = self.id();
                    let kind = self.r.pick(&["frame", "group"]);
                    let mut props = self.box_props(place, kind);
                    if place == Place::Master && kind == "frame" && self.r.one_in(2) {
                        props["slot"] = json!(true);
                        self.create(&id, kind, Some(parent), props);
                        continue;
                    }
                    self.create(&id, kind, Some(parent), props);
                    self.children(&id, place, depth + 1);
                }
                7 => {
                    let id = self.id();
                    let mut props = self.box_props(place, "image");
                    props["assetId"] = json!(self.image);
                    self.create(&id, "image", Some(parent), props);
                }
                8 if self.r.one_in(2) => self.master(parent, place, depth),
                _ => self.instance(parent, place, depth),
            }
        }
    }

    /// A vector that is a component: nothing in it can be overridden or filled.
    fn icon(&mut self, parent: &str) {
        let id = self.id();
        let mut props = self.r.vector_props();
        props["component"] = json!({"name": self.r.pick(&["Search", "a b", &id])});
        self.create(&id, "vector", Some(parent), props);
        let (targets, slots) = (Vec::new(), Vec::new());
        self.masters.push(Master { id, targets, slots });
    }

    fn instance(&mut self, parent: &str, place: Place, depth: usize) {
        if self.masters.is_empty() {
            return;
        }
        let at = self.r.below(self.masters.len());
        let (component, slots) = (self.masters[at].id.clone(), self.masters[at].slots.clone());
        let targets = self.masters[at].targets.clone();
        let id = self.id();
        let mut props = self.box_props(place, "instance");
        props["componentId"] = json!(component);
        let mut overrides = Map::new();
        for _ in 0..self.r.below(6) {
            if targets.is_empty() {
                break;
            }
            let through: Vec<_> = targets.iter().filter(|(t, _)| t.contains('/')).collect();
            let (target, kind) = match through.is_empty() || self.r.one_in(2) {
                true => self.r.pick(&targets),
                false => self.r.pick(&through).clone(),
            };
            overrides.insert(target, self.r.patch(kind));
        }
        if !overrides.is_empty() || self.r.one_in(9) {
            props["overrides"] = Value::Object(overrides);
        }
        self.create(&id, "instance", Some(parent), props);
        if place == Place::Master || slots.is_empty() {
            return;
        }
        let start = self.ops.len();
        self.children(&id, Place::Screen, depth + 2);
        for op in &mut self.ops[start..] {
            if op["parentId"] == *id {
                op["props"]["slotId"] = json!(self.r.pick(&slots));
            }
        }
    }

    fn notes(&mut self) {
        let ids: Vec<_> = self
            .ops
            .iter()
            .filter(|op| op["op"] == "create_node")
            .cloned()
            .collect();
        for i in 0..self.r.below(4) {
            let node = self.r.pick(&ids);
            let mut anchor = node["id"].as_str().unwrap().to_owned();
            let master = self
                .masters
                .iter()
                .find(|m| node["props"]["componentId"] == *m.id);
            if let Some(master) = master.filter(|m| !m.targets.is_empty()) {
                anchor = format!("{anchor}/{}", self.r.pick(&master.targets).0);
            }
            let text = self.r.text();
            self.ops.push(json!({"op":"create_note","id":format!("note{i}"),"nodeId":anchor,"text":format!("n{text}")}));
        }
    }
}

const KINDS: [&str; 7] = [
    "frame",
    "group",
    "rectangle",
    "text",
    "image",
    "instance",
    "vector",
];
