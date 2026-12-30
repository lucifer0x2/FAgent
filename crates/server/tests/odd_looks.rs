//! Whatever a commit takes of paints, shadows, effects, blend modes, masks, turns, copies and
//! adjustments is painted, at rest, in a state and in an instance: a value that a later step refuses
//! would take its whole frame along. The numbers are those at which `f64`, which JSON has, and `f32`,
//! which a scene has, may say something different, those that Python writes for whole ones, and sizes of
//! nothing.
#[allow(dead_code)]
mod native_support;
use base64::{engine::general_purpose::STANDARD, Engine};
use native_support::Server;
use serde_json::{json, Map, Value};

struct Random(u64);

/// Of the numbers that a limit of 0 and of 1 lets through or not.
fn shares() -> Value {
    json!([
        0,
        1,
        0.5,
        1.0,
        -0.0,
        1e-50,
        1e-40,
        0.9999999999999999,
        1.0000000000000002
    ])
}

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

    /// Some of `keys`, each with one of its values, over `all` of the others.
    fn some(&mut self, all: Value, keys: Value) -> Value {
        let mut out = all.as_object().unwrap().clone();
        for (key, values) in keys.as_object().unwrap() {
            if self.below(3) == 0 {
                out.insert(key.clone(), self.of(values.clone()));
            }
        }
        Value::Object(out)
    }

    fn color(&mut self) -> Value {
        self.of(json!(["#111111", "#ff000080", "#0000", "#0af", {"tokenId":"ink"}]))
    }

    fn stops(&mut self) -> Value {
        let at = self.of(json!([
            [0, 1],
            [0, 0],
            [1, 1],
            [1e-50, 1e-40],
            [0.5, 0.5000000001],
            [1, 0]
        ]));
        json!([[at[0], self.color()], [at[1], self.color()]])
    }

    fn paint(&mut self, asset: &str) -> Value {
        let place = || {
            json!([
                [0.5, 0.5],
                [0, 1],
                [-10, 10],
                [1e-50, 1e-40],
                [10.0000001, 0]
            ])
        };
        let turns = || json!([0, 45.5, -360, 360.0, 360.00000001, 1e-50]);
        let rings = || {
            json!({"center":place(),"angle":turns(),
            "radius":[40, 1e-46, 1e-40, 0, 100000, [20, 1e-46], [1e-30, 100000]]})
        };
        let mut paint = match self.below(10) {
            0 => return self.color(),
            1 => json!({"type":"solid","color":self.color()}),
            2 => {
                let ends = self.of(json!([
                    {},
                    {"angle":1e-50},
                    {"from":[0,0],"to":[1,1]},
                    {"from":[0.5,0.5],"to":[0.5,0.50000001]},
                    {"from":[1e-50,0],"to":[0,1e-46]},
                    {"from":[0,0],"to":[1e-40,0]},
                    {"from":[0.5,-10],"to":[0.5,10]},
                ]));
                self.some(ends, json!({}))
            }
            3 => self.some(json!({"type":"radial"}), rings()),
            4 => self.some(json!({"type":"diamond"}), rings()),
            5 => self.some(json!({"type":"conic"}), json!({"center":place(),"angle":turns()})),
            6 => {
                let part = json!([{"x":0,"y":0,"width":1,"height":1},
                    {"x":0.1,"y":0.9,"width":0.9,"height":0.1},
                    {"x":0.3,"y":0,"width":0.7000000000000001,"height":0.000001},
                    {"x":0,"y":1,"width":1,"height":0.000001}]);
                let adjust = self.adjust();
                let fits = json!({"fit":["cover","contain","fit","tile"],"crop":part,"adjust":[adjust],
                    "scale":[1, 0.01, 100.0, 0.009999999999]});
                self.some(json!({"type":"image","assetId":asset}), fits)
            }
            7 => self.some(
                json!({"type":"noise"}),
                json!({"size":[0.5, 100, 0.49999999999, 3.3],"density":shares(),
                    "seed":[0, 4294967295u32, 3.0, 4294967296u64],"colors":[["#fff"],["#fff","#0008","#0000"],[]]}),
            ),
            8 => self.some(
                json!({"type":"pattern"}),
                json!({"scale":[0.01, 100, 1.0, 0.00999999999],"gap":[0, 1e-50, 10000, 7.5],
                    "offset":["row", "column"]}),
            ),
            _ => {
                let [x, y] = [0, 1].map(|_| self.of(shares()));
                json!({"type":"mesh","points":[[x, y, "#fff"],[0, 1.0, "#000"],[1, 0, self.color()]]})
            }
        };
        let own = paint.as_object_mut().unwrap();
        // What has none so far is a linear gradient.
        let kind = own.entry("type").or_insert(json!("linear")).clone();
        if ["linear", "radial", "diamond", "conic"]
            .iter()
            .any(|name| kind == *name)
        {
            own.insert("stops".into(), self.stops());
        }
        if kind == "pattern" {
            own.insert("nodeId".into(), self.of(json!(["dots", "dots", "flat"])));
        }
        if self.below(4) == 0 {
            own.insert("opacity".into(), self.of(shares()));
        }
        paint
    }

    fn adjust(&mut self) -> Value {
        let all = json!([-1, 1, 0, 0.3, -1.0, 1e-50, 1.0000000000000002]);
        self.some(
            json!({}),
            json!({"exposure":all,"contrast":all,"saturation":all,"temperature":all,
            "tint":all,"highlights":all,"shadows":all}),
        )
    }

    fn effect(&mut self) -> Value {
        let lengths = json!([0, 4, 3.0, 1e-50, 1e-40, [0, 6], [1e-50, 1e-40], [8, 0]]);
        let turns = json!([0, 90, -360, 1e-50]);
        match self.below(6) {
            0 => {
                let radius = self.of(lengths);
                self.some(json!({"type":"blur","radius":radius}), json!({"angle":turns}))
            }
            1 => {
                let radius = self.of(lengths);
                self.some(json!({"type":"backdrop-blur","radius":radius}), json!({"angle":turns}))
            }
            2 => self.some(json!({"type":"glass"}), json!({"radius":[0, 1e-50, 4.0],"refraction":shares(),
                "depth":[0, 200, 1e-50, 5.5],"dispersion":shares(),"splay":shares(),
                "lightIntensity":shares(),"lightAngle":turns})),
            3 => json!({"type":"texture","size":self.of(json!([0.5, 100, 4.0])),
                "radius":self.of(json!([0, 50, 1e-50, 3]))}),
            4 => self.some(json!({"type":"halftone","size":4.0}),
                json!({"size":[0.5, 100, 0.49999999999],"colors":[["#000"],["#0008","#0000"],[]]})),
            _ => self.some(json!({"type":"dither","size":2}),
                json!({"size":[0.5, 100],"colors":[["#000","#fff"],["#0008","#0000","#f00"],["#000"]]})),
        }
    }

    fn effects(&mut self) -> Value {
        let list = (0..self.below(3)).map(|_| self.effect());
        Value::Array(list.collect())
    }

    fn shadow(&mut self) -> Value {
        let list = (0..self.below(3)).map(|_| {
            let color = self.color();
            self.some(
                json!({"color":color}),
                json!({"x":[0, 4.0, -10000, 1e-50],"y":[0, 6, 10000],"blur":[0, 8, 1e-50, 1e-40, 1000],
                    "spread":[0, 0.0, -0.0, 3, -1000, 1e-50],"inset":[true, false],
                    "showBehind":[true, false],"blendMode":["multiply", "normal", "plus-lighter"]}),
            )
        });
        Value::Array(list.collect())
    }

    fn fill(&mut self, asset: &str) -> Value {
        if self.below(3) > 0 {
            return self.paint(asset);
        }
        let list = (0..self.below(4)).map(|_| {
            let mut paint = self.paint(asset);
            if let Some(paint) = paint.as_object_mut().filter(|p| p.contains_key("type")) {
                if self.below(3) == 0 {
                    paint.insert("blendMode".into(), json!("screen"));
                }
            }
            paint
        });
        Value::Array(list.collect())
    }

    fn stroke(&mut self, asset: &str) -> Value {
        let stroke = json!({"color":self.paint(asset)});
        self.some(
            stroke,
            json!({"width":[0, 1, 2.0, 1e-50, 1e-40, 300, [1, 0, 1e-50, 4]],
            "align":["inside", "center", "outside"],"dash":[[], [4, 2.0], [1e-50, 1]]}),
        )
    }

    /// Something that has no place in the property.
    fn wrong(&mut self) -> Value {
        self.of(json!([{}, [], {"tokenId":"half"}, {"tokenId":"ink"}, {"radius":4}, {"color":"#fff"},
            {"stops":[[0,"#fff"],[1,"#000"]]}, {"type":4}, [{}], [[]], "", true, null, 1e39, {"styleId":"red"}]))
    }

    /// What a state may set, which the others may as well.
    fn look(&mut self, kind: &str, asset: &str) -> Map<String, Value> {
        let mut look = Map::new();
        for key in [
            "fill",
            "stroke",
            "shadow",
            "effects",
            "blendMode",
            "opacity",
            "radius",
        ] {
            let value = match key {
                "radius" if ["text", "vector"].contains(&kind) => continue,
                _ if self.below(4) > 0 => continue,
                _ if self.below(8) == 0 => self.wrong(),
                "fill" => self.fill(asset),
                "stroke" => self.stroke(asset),
                "shadow" => self.shadow(),
                "effects" => self.effects(),
                "blendMode" => self.of(json!([
                    "normal",
                    "color-burn",
                    "luminosity",
                    "plus-lighter"
                ])),
                "opacity" => self.of(shares()),
                _ => self.of(json!([0, 8.0, 1e-50, 100000, [16, 0, 1e-50, 100000]])),
            };
            look.insert(key.into(), value);
        }
        look
    }

    /// And what only a node or an override may.
    fn rest(&mut self, kind: &str, asset: &str) -> Map<String, Value> {
        let mut look = self.look(kind, asset);
        for key in ["mask", "isMask", "rotate", "flip", "repeat", "adjust"] {
            let is_apart = (key == "repeat" && !["frame", "group"].contains(&kind))
                || (key == "adjust" && kind != "image");
            let value = match key {
                _ if is_apart || self.below(5) > 0 => continue,
                _ if self.below(16) == 0 => self.wrong(),
                "mask" if self.below(6) == 0 => json!("none"),
                "mask" => self.paint(asset),
                "isMask" => self.of(json!([true, false, "alpha", "luminance"])),
                "rotate" => {
                    self.of(json!([0, 45.0, -360, 1e-50, 360.0000000001, {"tokenId":"half"}]))
                }
                "flip" => self.of(json!(["x", "y", "xy", "none"])),
                "adjust" => self.adjust(),
                _ if self.below(2) == 0 => {
                    json!({"type":"linear","count":self.of(json!([2, 3.0, 5, 2.5, 101])),
                    "offset":self.of(json!([[4, 0], [1e-50, 0.0], [-10000, 10000], [0, 10000.00001]]))})
                }
                _ => {
                    let around = json!({"type":"radial","count":self.of(json!([2, 3.0, 4.0, 1]))});
                    self.some(
                        around,
                        json!({"center":[[0.5, 0.5], [100, -100], [1e-50, 0]],
                        "angle":[0, 360, 1e-50, -12.5]}),
                    )
                }
            };
            look.insert(key.into(), value);
        }
        look
    }

    fn node(&mut self, id: &str, asset: &str) -> Value {
        let kind = self.of(json!([
            "frame",
            "group",
            "rectangle",
            "text",
            "vector",
            "image",
            "instance"
        ]));
        let kind = kind.as_str().unwrap();
        let mut props = self.rest(kind, asset);
        if self.below(3) > 0 {
            let states =
                ["hover", "pressed"].map(|state| (state.into(), self.look(kind, asset).into()));
            props.insert("states".into(), Value::Object(Map::from_iter(states)));
        }
        let own = match kind {
            "text" => {
                json!({"text":self.of(json!(["Ay", "", " "])),"fontId":"font_bundled","fontSize":20,"lineHeight":28})
            }
            "vector" => {
                json!({"path":self.of(json!(["M2 2h20v20z", "M12 12h0", "M2 12h20", "M0 0h1e-30"]))})
            }
            "image" => json!({"assetId":asset}),
            "instance" => {
                let of = self.below(2) == 0;
                let target = if of { "tile" } else { "button/tile" };
                json!({"componentId":if of { "card" } else { "panel" },
                    "overrides":{target:self.rest("rectangle", asset)}})
            }
            _ => json!({}),
        };
        props.extend(own.as_object().unwrap().clone());
        let sizes = json!([0, 1e-20, 40, 40, 40, 40]);
        for key in ["width", "height"] {
            props.insert(key.into(), self.of(sizes.clone()));
        }
        for key in ["x", "y"] {
            props.insert(key.into(), self.of(json!([0, 60, 130, 200])));
        }
        json!({"op":"create_node","id":id,"kind":kind,"parentId":"frame","props":props})
    }
}

/// A picture of 2 × 2 pixels.
fn picture() -> String {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    let pixels = [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 0, 0, 0, 0];
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    STANDARD.encode(bytes)
}

const ROUNDS: usize = 40;
const NODES: usize = 24;

#[tokio::test]
async fn what_a_commit_takes_is_painted() {
    let s = Server::start().await;
    let p = s.project().await;
    let args = json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"picture","mediaType":"image/png",
        "base64":picture()});
    let asset = s.call("import_asset", args).await["asset"]["id"].clone();
    let asset = asset.as_str().unwrap();
    let boxed = |id: &str, kind: &str, parent: &str, more: Value| {
        let mut props = json!({"width":40,"height":40});
        let more = more.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(more);
        json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
    };
    let token = |id: &str, kind: &str, value: Value| json!({"op":"upsert_token","token":{"id":id,"name":id,"type":kind,"value":value}});
    let ops = json!([
        token("ink", "color", json!("#2456d6c0")),
        token("half", "number", json!(0.5)),
        {"op":"upsert_style","style":{"id":"red","name":"Red","kind":"fill","value":"#ff0000"}},
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        boxed("card", "frame", "page", json!({"x":400,"component":{"name":"Card"}})),
        boxed("tile", "rectangle", "card", json!({"fill":"#00a35c","effects":[{"type":"blur","radius":2}]})),
        boxed("panel", "frame", "page", json!({"x":500,"component":{"name":"Panel"},"width":60})),
        boxed("button", "instance", "panel", json!({"componentId":"card"})),
        boxed("frame", "frame", "page", json!({"width":320,"height":200,"fill":"#ffffff","layout":{"mode":"free"}})),
        boxed("dots", "rectangle", "frame", json!({"x":280,"width":8,"height":8,"fill":"#4338ca"})),
        boxed("flat", "rectangle", "frame", json!({"x":280,"y":20,"width":8,"height":0})),
    ]);
    let done = s.batch(&p, 1, ops).await;
    let mut revision = done["committedRevision"].as_u64().expect("a design");
    let commit = |key: String, revision: u64, ops: Value| {
        let (s, p) = (&s, &p);
        async move {
            let args = json!({"projectId":p,"expectedRevision":revision,"idempotencyKey":key,"operations":ops});
            let answer = s.call("apply_batch", args).await;
            answer["committedRevision"].as_u64().ok_or(answer)
        }
    };
    let mut random = Random(65);
    let mut there: Vec<String> = Vec::new();
    let (mut taken, mut refused) = (0, 0);
    for round in 0..ROUNDS {
        if !there.is_empty() {
            let gone = there.drain(..);
            let ops: Value = gone
                .map(|id| json!({"op":"delete_subtree","id":id}))
                .collect();
            revision = commit(format!("clear{round}"), revision, ops)
                .await
                .unwrap();
        }
        // Each by itself, so that one that is refused is alone.
        let mut nodes = Vec::new();
        for i in 0..NODES {
            let id = format!("n{round}-{i}");
            let node = random.node(&id, asset);
            match commit(id.clone(), revision, json!([node])).await {
                Ok(next) => {
                    revision = next;
                    there.push(id);
                    nodes.push(node);
                }
                Err(answer) => {
                    let code = answer["error"]["code"].as_str().unwrap_or_default();
                    assert!(
                        ["VALIDATION_FAILED", "MISSING_REFERENCE"].contains(&code),
                        "{answer}\n{node}"
                    );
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
        let export = json!({"projectId":p,"nodeIds":["frame"],"settings":[{"format":"svg"}]});
        let export = s.call("export_nodes", export).await;
        assert_eq!(
            export["exports"][0]["status"], "ready",
            "{export}\n{nodes:?}"
        );
    }
    println!("{taken} taken, {refused} refused");
    assert!(taken > 200 && refused > 200, "{taken} {refused}");
}
