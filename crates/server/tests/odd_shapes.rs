//! Whatever a commit takes of `cornerSmoothing`, dashes, tapers and `op` is drawn, at rest and in every
//! state: a value that a later step refuses would take its whole frame along. The numbers are those
//! at which `f64`, which JSON has, and `f32`, which a scene has, may say something different.
#[allow(dead_code)]
mod native_support;
use native_support::Server;
use serde_json::{json, Map, Value};

struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % count
    }

    /// One of a JSON list.
    fn of(&mut self, all: Value) -> Value {
        let all = all.as_array().unwrap();
        all[self.below(all.len())].clone()
    }

    /// Some of `keys`, each with one of its values.
    fn some(&mut self, keys: Value) -> Map<String, Value> {
        let mut out = Map::new();
        for (key, values) in keys.as_object().unwrap() {
            if self.below(3) == 0 {
                out.insert(key.clone(), self.of(values.clone()));
            }
        }
        out
    }

    /// A stroke, or with `whole` false what an entry or an override changes of one.
    fn stroke(&mut self, vector: bool, whole: bool) -> Value {
        let mut stroke = self.some(json!({
            "width": [0, 1, 2.5, 1e-50, 1e-40, 100000],
            "dash": [[], [2, 2], [0.01, 10000], [1e-50, 3], [1e-40, 1e-40], [10000.0000001, 1],
                [4, 2, 1e-30, 3], [1, 2, 3, 4, 5, 6, 7, 8]],
            "dashOffset": [0, -0.0, 3.3, 1e-50, 100000, -100000, 100000.0000001],
            "cap": ["butt", "round", "square"],
        }));
        let own = match vector {
            true => json!({
                "taper": [[1, 0], [0.2, 0.7], [1, 1], [0.999999999999, 1], [1e-50, 0], [0, 1e-40],
                    [1.0000000001, 1]],
                "join": ["miter", "round", "bevel"],
                "miterLimit": [1, 4, 100, 100.00000001, 0.99999999999],
            }),
            false => {
                json!({"align": ["inside", "center", "outside"], "width": [[1, 2], [4, 20, 4, 4], 6]})
            }
        };
        stroke.extend(self.some(own));
        if whole || self.below(3) == 0 {
            stroke.insert("color".into(), self.of(json!(["#111111", "#ff000080"])));
        }
        Value::Object(stroke)
    }

    fn path(&mut self) -> Value {
        const PATHS: [&str; 7] = [
            "M2 12h20",
            "M12 12h0",
            "M2 2h20v20z",
            "M0 0h1e-30",
            "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z",
            "M0 0C1e5 0-1e5 1e-13 0 1e-13M0 0",
            "M2 2L22 22V2L2 22z",
        ];
        let entries = (0..1 + self.below(4)).map(|i| {
            let mut entry = Map::from_iter([("d".into(), json!(PATHS[self.below(7)]))]);
            match self.below(3) {
                0 => entry.extend([("stroke".into(), self.stroke(true, false))]),
                1 if i > 0 => {
                    let op = self.of(json!(["union", "subtract", "intersect", "exclude"]));
                    entry.extend([("op".into(), op)]);
                }
                _ => {}
            }
            Value::Object(entry)
        });
        Value::Array(entries.collect())
    }

    /// What a node or an instance of `vector` or a box says about its looks.
    fn look(&mut self, vector: bool) -> Map<String, Value> {
        let mut look = match vector {
            true => self.some(json!({"fill": ["none", "#2456d6"]})),
            false => self.some(json!({
                "radius": [0, 8, 1e-50, 100000, [16, 0, 1e-50, 100000]],
                "cornerSmoothing": [0, 1, 0.6, 1e-50, 1e-40, 0.9999999999999999],
            })),
        };
        if self.below(3) > 0 {
            let whole = self.below(9) > 0;
            look.insert("stroke".into(), self.stroke(vector, whole));
        }
        look
    }

    fn node(&mut self, id: String) -> Value {
        let vector = self.below(3) > 0;
        let mut props = self.look(vector);
        let states = ["hover", "pressed"].map(|state| (state.into(), self.look(vector).into()));
        props.insert("states".into(), Value::Object(Map::from_iter(states)));
        let size = json!([0, 1e-20, 60, 60, 60]);
        props.extend([
            ("width".into(), self.of(size.clone())),
            ("height".into(), self.of(size)),
        ]);
        let kind = match (self.below(3), vector) {
            (0, true) => ("instance", "componentId", json!("line")),
            (0, false) => ("instance", "componentId", json!("box")),
            (_, true) => ("vector", "path", self.path()),
            (_, false) => ("rectangle", "fill", json!("#00a35c")),
        };
        props.insert(kind.1.into(), kind.2);
        json!({"op":"create_node","id":id,"kind":kind.0,"parentId":"frame","props":props})
    }
}

const ROUNDS: usize = 60;
const NODES: usize = 24;

#[tokio::test]
async fn what_a_commit_takes_is_drawn() {
    let s = Server::start().await;
    let p = s.project().await;
    let frame = |id: &str, more: Value| {
        let mut props = json!({"width":320,"height":200,"layout":{"mode":"free"}});
        props
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":props})
    };
    let line = json!({"component":{"name":"Line"},"path":[{"d":"M2 12h20"},{"d":"M2 20h20","stroke":{"taper":[1, 1]}}],
        "stroke":{"color":"#111111","taper":[1, 0]}});
    let ring = json!({"component":{"name":"Box"},"radius":16,"cornerSmoothing":0.6,
        "stroke":{"color":"#111111","dash":[6, 3],"cap":"round"}});
    let ops = json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        frame("icons", json!({"x":400})),
        {"op":"create_node","id":"line","kind":"vector","parentId":"icons","props":line},
        frame("box", ring),
        frame("frame", json!({})),
    ]);
    let mut revision = s.batch(&p, 0, ops).await["committedRevision"]
        .as_u64()
        .unwrap();
    let commit = |key: String, revision: u64, ops: Value| {
        let (s, p) = (&s, &p);
        async move {
            let args = json!({"projectId":p,"expectedRevision":revision,"idempotencyKey":key,"operations":ops});
            let answer = s.call("apply_batch", args).await;
            let code = answer["error"]["code"].as_str().unwrap_or_default();
            answer["committedRevision"].as_u64().ok_or(code.to_owned())
        }
    };
    let mut random = Random(65);
    let mut there: Vec<String> = Vec::new();
    let (mut taken, mut refused) = (0, 0);
    for round in 0..ROUNDS {
        if !there.is_empty() {
            let ops: Vec<Value> = (there.drain(..))
                .map(|id| json!({"op":"delete_subtree","id":id}))
                .collect();
            revision = commit(format!("clear{round}"), revision, json!(ops))
                .await
                .unwrap();
        }
        // Each by itself, so that one that is refused is alone.
        let mut nodes = Vec::new();
        for i in 0..NODES {
            let id = format!("n{round}-{i}");
            let node = random.node(id.clone());
            match commit(id.clone(), revision, json!([node])).await {
                Ok(next) => {
                    revision = next;
                    there.push(id);
                    nodes.push(node);
                }
                Err(code) => {
                    assert_eq!(code, "VALIDATION_FAILED", "{node}");
                    refused += 1;
                }
            }
        }
        taken += nodes.len();
        for state in ["default", "hover", "pressed"] {
            let job = s.render(&p, revision, state).await;
            let drawn = job["status"] == "ready" && job["imageUrl"].is_string();
            let nodes: Vec<String> = nodes.iter().map(Value::to_string).collect();
            assert!(drawn, "{state}: {}\n{}", job["error"], nodes.join("\n"));
        }
    }
    println!("{taken} taken, {refused} refused");
    assert!(taken > 400 && refused > 400, "{taken} {refused}");
}
