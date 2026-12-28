//! Vectors (Task 61): created, edited, moved and overridden, with paint from the tokens and
//! styles the other generators change, in one entry of a list as well as on the node. A share is
//! wrong: path data, a stroke of a box, keys a vector does not take, a page as the parent.
use super::random_cases::MASTERS;
use super::random_ops::{Gen, Pool};
use fagent_node_memory::Operation;
use fagent_scene_input::NodeKind;
use serde_json::{json, Value};

const SEARCH: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";

impl Gen<'_> {
    pub(super) fn vector(&mut self, pool: &mut Pool) -> Operation {
        match self.rng.below(100) {
            0..=44 => self.new_vector(pool),
            45..=74 => Operation::UpdateNode {
                id: self.pick_of(pool, &[NodeKind::Vector]),
                props: self.vector_edit(),
                merge: self.rng.chance(80),
            },
            75..=89 => Operation::ReparentNode {
                id: self.pick_of(pool, &[NodeKind::Vector]),
                parent_id: self.vector_parent(pool),
                index: None,
            },
            _ => self.vector_override(pool),
        }
    }

    fn vector_parent(&mut self, pool: &Pool) -> String {
        match self.rng.below(20) {
            0 | 1 => self.pick_of(pool, &[NodeKind::Page]),
            2 => self.pick_of(pool, &[NodeKind::Vector, NodeKind::Rectangle]),
            3..=8 => MASTERS[self.rng.below(3)].into(),
            _ => self.pick_of(pool, &[NodeKind::Frame, NodeKind::Group]),
        }
    }

    fn new_vector(&mut self, pool: &mut Pool) -> Operation {
        self.counter += 1;
        let id = format!("v{}", self.counter);
        let mut props = json!({ "path": self.path() });
        for (key, chance) in [("stroke", 50), ("fill", 30), ("states", 25)] {
            if self.rng.chance(chance) {
                props[key] = match key {
                    "stroke" => self.vector_stroke(),
                    "fill" => self.vector_paint(),
                    _ => json!({ "hover": self.vector_state() }),
                };
            }
        }
        if self.rng.chance(15) {
            props["width"] =
                [json!("fill"), json!("50%"), json!({"tokenId":"dim1"})][self.rng.below(3)].clone();
        }
        let parent_id = Some(self.vector_parent(pool));
        pool.nodes.push((id.clone(), NodeKind::Vector));
        Operation::CreateNode {
            id,
            kind: NodeKind::Vector,
            parent_id,
            props,
            index: None,
        }
    }

    pub(super) fn vector_edit(&mut self) -> Value {
        match self.rng.below(12) {
            0 | 1 => json!({ "path": self.path() }),
            2 | 3 => json!({ "stroke": self.vector_stroke() }),
            4 => json!({ "stroke": null }),
            5 => json!({ "fill": self.vector_paint() }),
            6 => json!({"states": {"hover": self.vector_state(), "focus": self.vector_state()}}),
            7 => {
                let boxes = [[0, -960, 960, 960], [24, 0, 1, 1], [120, 24, 0, 0]];
                json!({ "viewBox": boxes[self.rng.below(3)] })
            }
            8 => json!({ "fillRule": (["evenodd", "nonzero", "odd"][self.rng.below(3)]) }),
            9 => json!({ "path": null }),
            10 => {
                let key = ["radius", "clip", "layout", "component"][self.rng.below(4)];
                json!({ key: true })
            }
            _ => json!({"opacity": 0.5, "name": "icon"}),
        }
    }

    /// Mostly path data that is right; one of two in a list with paint of its own.
    fn path(&mut self) -> Value {
        match self.rng.below(12) {
            0 => json!("M0 0L5 5#junk"),
            1 => json!(["M0 0h9"]),
            2 => json!([]),
            3..=6 => {
                let mut entry = json!({"d": SEARCH});
                match self.rng.below(4) {
                    0 => entry["fill"] = self.vector_paint(),
                    1 => entry["stroke"] = self.vector_stroke(),
                    2 => entry["stroke"] = json!({"width": 2}),
                    _ => entry["opacity"] = json!(0.4),
                }
                json!([{"d": "M4 4h16", "fill": "none"}, entry])
            }
            _ => json!(SEARCH),
        }
    }

    fn vector_paint(&mut self) -> Value {
        match self.rng.below(30) {
            0..=7 => json!({"tokenId": format!("tok{}", self.rng.below(4))}),
            8..=11 => json!({"tokenId": format!("col{}", self.rng.below(3))}),
            12 => json!({"tokenId": format!("dim{}", self.rng.below(3))}),
            13..=15 => json!({"styleId": format!("sty{}", self.rng.below(3))}),
            16 => json!("none"),
            17 => json!("red"),
            _ => json!("#112233"),
        }
    }

    fn vector_stroke(&mut self) -> Value {
        let mut stroke = json!({ "color": self.vector_paint() });
        match self.rng.below(8) {
            0 => stroke["align"] = json!("inside"),
            1 => stroke["width"] = json!([1, 2]),
            2 => stroke["cap"] = json!("butt"),
            3 => stroke["dash"] = json!([4, 2]),
            4 => stroke["width"] = json!({"tokenId": format!("dim{}", self.rng.below(3))}),
            _ => stroke["width"] = json!(2),
        }
        stroke
    }

    fn vector_state(&mut self) -> Value {
        match self.rng.below(6) {
            0 => json!({ "fill": self.vector_paint() }),
            1 => json!({"opacity": 0.5}),
            2 => json!({"stroke": {"width": 3}}),
            3 => json!({"radius": 4}),
            _ => json!({"stroke": {"color": self.vector_paint()}}),
        }
    }

    /// An override of an instance that recolors a vector, or whatever else is in the master.
    fn vector_override(&mut self, pool: &Pool) -> Operation {
        let target = self.pick_of(pool, &[NodeKind::Vector]);
        let patch = match self.rng.below(4) {
            0 => json!({"stroke": {"color": self.vector_paint()}}),
            1 => json!({ "fill": self.vector_paint() }),
            2 => json!({"states": {"hover": self.vector_state()}}),
            _ => json!({ "path": SEARCH }),
        };
        Operation::UpdateNode {
            id: self.pick_of(pool, &[NodeKind::Instance]),
            props: json!({"overrides": {target: patch}}),
            merge: true,
        }
    }
}
