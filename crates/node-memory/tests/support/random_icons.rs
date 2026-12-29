//! Vectors that are components (Task 61, phase 3): icons made, unmarked and deleted, instances of
//! them recolored, moved, pointed at frames and back, nested in masters, and given what they do
//! not take: keys of a box, a page as the parent, children.
use super::random_cases::MASTERS;
use super::random_ops::{Gen, Pool};
use fagent_node_memory::Operation;
use fagent_scene_input::NodeKind;
use serde_json::{json, Value};

impl Gen<'_> {
    pub(super) fn icon(&mut self, pool: &mut Pool) -> Operation {
        match self.rng.below(100) {
            0..=21 => self.new_icon(pool),
            22..=52 => self.new_use(pool),
            53..=67 => {
                let own = self.use_props();
                edit(self.a_use(pool), own)
            }
            68..=75 => {
                let target = self.target_master(pool);
                edit(self.a_use(pool), json!({ "componentId": target }))
            }
            76..=80 => {
                let component = [Value::Null, json!({"name":"Again"}), json!({"name":""})];
                let component = component[self.rng.below(3)].clone();
                edit(self.an_icon(pool), json!({ "component": component }))
            }
            81..=85 => {
                let props = self.vector_edit();
                edit(self.an_icon(pool), props)
            }
            86..=90 => Operation::ReparentNode {
                id: self.a_use(pool),
                parent_id: self.pick_of(pool, &[NodeKind::Page, NodeKind::Frame, NodeKind::Vector]),
                index: None,
            },
            91..=94 => Operation::DeleteSubtree {
                id: self.an_icon(pool),
            },
            95..=97 => self.child(pool),
            _ => {
                let patch = self.use_props();
                let (user, target) = (self.a_use(pool), self.a_use(pool));
                edit(user, json!({"overrides": {target: patch}}))
            }
        }
    }

    /// An icon of this generator, else any vector.
    fn an_icon(&mut self, pool: &Pool) -> String {
        self.named(pool, "ic")
            .unwrap_or_else(|| self.pick_of(pool, &[NodeKind::Vector]))
    }

    /// An instance of this generator, else any one.
    fn a_use(&mut self, pool: &Pool) -> String {
        self.named(pool, "us")
            .unwrap_or_else(|| self.pick_of(pool, &[NodeKind::Instance]))
    }

    fn named(&mut self, pool: &Pool, prefix: &str) -> Option<String> {
        let ids: Vec<&String> = (pool.nodes.iter().map(|(id, _)| id))
            .filter(|id| id.starts_with(prefix))
            .collect();
        let some = !ids.is_empty() && self.rng.chance(90);
        some.then(|| ids[self.rng.below(ids.len())].clone())
    }

    fn target_master(&mut self, pool: &Pool) -> String {
        match self.rng.chance(70) {
            true => self.an_icon(pool),
            false => MASTERS[self.rng.below(3)].into(),
        }
    }

    fn new_icon(&mut self, pool: &mut Pool) -> Operation {
        self.counter += 1;
        let id = format!("ic{}", self.counter);
        let stroke = json!({"color": self.ink(), "width": 2});
        let mut props = json!({"path": "M0 0h9", "component": {"name": "I"}, "stroke": stroke});
        if self.rng.chance(20) {
            props["states"] = json!({"hover": {"stroke": {"color": "#ff0000"}}});
        }
        let parent = self.pick_of(pool, &[NodeKind::Frame, NodeKind::Group]);
        pool.nodes.push((id.clone(), NodeKind::Vector));
        Operation::CreateNode {
            id,
            kind: NodeKind::Vector,
            parent_id: Some(parent),
            props,
            index: None,
        }
    }

    fn new_use(&mut self, pool: &mut Pool) -> Operation {
        self.counter += 1;
        let id = format!("us{}", self.counter);
        let mut props = match self.rng.chance(50) {
            true => self.use_props(),
            false => json!({}),
        };
        props["componentId"] = json!(self.target_master(pool));
        let parent = match self.rng.below(20) {
            0 | 1 => self.pick_of(pool, &[NodeKind::Page]),
            2..=5 => MASTERS[self.rng.below(3)].into(),
            _ => self.pick_of(pool, &[NodeKind::Frame, NodeKind::Group]),
        };
        pool.nodes.push((id.clone(), NodeKind::Instance));
        Operation::CreateNode {
            id,
            kind: NodeKind::Instance,
            parent_id: Some(parent),
            props,
            index: None,
        }
    }

    /// A color, or a token that may be missing or of another type.
    fn ink(&mut self) -> Value {
        match self.rng.chance(20) {
            true => json!({"tokenId": format!("col{}", self.rng.below(3))}),
            false => json!("#112233"),
        }
    }

    /// Mostly what an instance of an icon takes.
    fn use_props(&mut self) -> Value {
        match self.rng.below(14) {
            0..=3 => json!({"stroke": {"color": self.ink()}}),
            4 => json!({"stroke": {"width": {"tokenId": "dim0"}}}),
            5 => json!({"width": 16, "height": {"tokenId": "dim1"}}),
            6 => json!({"states": {"hover": {"stroke": {"width": 3}}}}),
            7 => json!({"states": {"hover": {"radius": 3}}}),
            8 => json!({"fill": "none", "opacity": 0.5}),
            9 => json!({"width": "fill"}),
            _ => {
                let key =
                    ["layout", "theme", "clip", "radius", "cornerSmoothing"][self.rng.below(5)];
                let value = match key {
                    "layout" => json!({"mode": "row"}),
                    "theme" => json!("default"),
                    "clip" => json!(true),
                    "radius" => json!(4),
                    _ => json!([]),
                };
                json!({ key: value })
            }
        }
    }

    fn child(&mut self, pool: &mut Pool) -> Operation {
        self.counter += 1;
        let id = format!("uc{}", self.counter);
        let slot = self.an_icon(pool);
        let parent = self.a_use(pool);
        pool.nodes.push((id.clone(), NodeKind::Rectangle));
        Operation::CreateNode {
            id,
            kind: NodeKind::Rectangle,
            parent_id: Some(parent),
            props: json!({ "slotId": slot }),
            index: None,
        }
    }
}

fn edit(id: String, props: Value) -> Operation {
    Operation::UpdateNode {
        id,
        props,
        merge: true,
    }
}
