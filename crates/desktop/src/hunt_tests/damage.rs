//! Random damage to a project, the same for a seed on every machine.
use serde_json::{json, Map, Value};

/// SplitMix64.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

const KINDS: [&str; 7] = [
    "page",
    "frame",
    "group",
    "rectangle",
    "text",
    "image",
    "vector",
];

/// Every ID in the project, some of virtual nodes, and one that is nowhere.
pub fn ids(project: &Value) -> Vec<String> {
    let nodes = project["nodes"].as_array().into_iter().flatten();
    let ids = nodes.filter_map(|node| node["id"].as_str().map(str::to_owned));
    let others = [
        "use/label",
        "use/slot",
        "nested/inner/label",
        "use/gone",
        "gone",
    ];
    ids.chain(others.map(str::to_owned)).collect()
}

/// Up to six things go wrong.
pub fn apply(project: &mut Value, rng: &mut Rng) {
    for _ in 0..=rng.below(6) {
        match rng.below(12) {
            0 | 1 => value(project, "nodes", rng),
            2 | 3 => number(project, rng),
            4 => property(project, rng),
            5 => parent(project, rng),
            6 => identity(project, rng),
            7 => reference(project, rng),
            8 => whole(project, rng),
            9 => {
                let list = *rng.pick(&["tokens", "styles", "assets", "fonts", "notes"]);
                value(project, list, rng);
            }
            10 => chain(project, rng),
            _ => missing(project, rng),
        }
    }
}

/// Anything where something else belongs.
fn anything(rng: &mut Rng) -> Value {
    let all = [
        json!(null),
        json!(true),
        json!(false),
        json!(""),
        json!("x"),
        json!("hug"),
        json!("fill"),
        json!("#zzzzzz"),
        json!("#ff000080"),
        json!("\u{202e}é🙂\0\n"),
        json!("a very long word ".repeat(100)),
        json!([]),
        json!([[], {}, null]),
        json!({}),
        json!({"a":{"b":[1]}}),
        json!({"tokenId":"ink"}),
        json!({"tokenId":"round"}),
        json!({"tokenId":"gone"}),
        json!({"styleId":"dusk"}),
        json!({"styleId":7}),
        json!({"mode":"row","gap":-5,"padding":[1,2,3,4,5]}),
        json!({"type":"linear","angle":1e300,"stops":[]}),
        json!({"type":"linear","angle":0,"stops":[[2,"#fff"],[-1,"#000"]]}),
        json!([{"d":"M0 0L1e308 1e308zz"},{"d":"garbage"}]),
        json!("M0 0h1e9v1e9z"),
        json!([0, 0, 0, 0]),
        json!([-1, 1e300, 5, null]),
        json!({"type":"linear","count":100,"offset":[3e38,-3e38]}),
        json!({"type":"radial","count":u64::MAX,"center":[1e300,0],"angle":1e300}),
    ];
    match rng.below(3) {
        0 => extreme(rng),
        _ => rng.pick(&all).clone(),
    }
}

/// A number no design has.
fn extreme(rng: &mut Rng) -> Value {
    let all = [
        json!(0),
        json!(-1),
        json!(-0.0),
        json!(1e-300),
        json!(1e9),
        json!(-1e9),
        json!(3.5e38),
        json!(1e300),
        json!(-1e300),
        json!(f64::MAX),
        json!(i64::MAX),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(16_777_217),
    ];
    rng.pick(&all).clone()
}

fn list<'a>(project: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    project[name].as_array_mut().expect("lists stay lists")
}

fn one<'a>(project: &'a mut Value, name: &str, rng: &mut Rng) -> Option<&'a mut Value> {
    let list = list(project, name);
    let at = rng.below(list.len());
    list.get_mut(at)
}

/// The properties of a node, which are an object unless they were damaged.
fn props<'a>(project: &'a mut Value, rng: &mut Rng) -> Option<&'a mut Value> {
    one(project, "nodes", rng).map(|node| &mut node["props"])
}

/// Walks down from `value` and calls `change` on something on the way that `is` one.
fn somewhere<'a>(
    value: &'a mut Value,
    rng: &mut Rng,
    is: fn(&Value) -> bool,
) -> Option<&'a mut Value> {
    let count = count(value, is);
    let mut left = rng.below(count);
    (count > 0).then(|| nth(value, is, &mut left)).flatten()
}

fn count(value: &Value, is: fn(&Value) -> bool) -> usize {
    let below: usize = match value {
        Value::Array(items) => items.iter().map(|item| count(item, is)).sum(),
        Value::Object(items) => items.values().map(|item| count(item, is)).sum(),
        _ => 0,
    };
    below + usize::from(is(value))
}

fn nth<'a>(
    value: &'a mut Value,
    is: fn(&Value) -> bool,
    left: &mut usize,
) -> Option<&'a mut Value> {
    if is(value) {
        if *left == 0 {
            return Some(value);
        }
        *left -= 1;
    }
    match value {
        Value::Array(items) => items.iter_mut().find_map(|item| nth(item, is, left)),
        Value::Object(items) => items.values_mut().find_map(|item| nth(item, is, left)),
        _ => None,
    }
}

fn value(project: &mut Value, name: &str, rng: &mut Rng) {
    let of = match name {
        "nodes" => props(project, rng),
        "tokens" | "styles" => one(project, name, rng).map(|item| &mut item["value"]),
        _ => one(project, name, rng),
    };
    if let Some(value) = of.and_then(|of| somewhere(of, rng, |_| true)) {
        *value = anything(rng);
    }
}

fn number(project: &mut Value, rng: &mut Rng) {
    let node = props(project, rng);
    if let Some(value) = node.and_then(|node| somewhere(node, rng, Value::is_number)) {
        *value = extreme(rng);
    }
}

/// A property where it does not belong.
fn property(project: &mut Value, rng: &mut Rng) {
    let keys = [
        "width",
        "height",
        "x",
        "y",
        "minWidth",
        "maxHeight",
        "radius",
        "fill",
        "stroke",
        "shadow",
        "opacity",
        "rotate",
        "flip",
        "repeat",
        "clip",
        "layout",
        "states",
        "responsive",
        "animations",
        "links",
        "overrides",
        "componentId",
        "component",
        "slot",
        "slotId",
        "path",
        "viewBox",
        "text",
        "fontId",
        "fontSize",
        "lineHeight",
        "letterSpacing",
        "maxLines",
        "assetId",
        "fit",
        "theme",
        "name",
        "visible",
        "flowStart",
        "styleId",
    ];
    let (key, value) = (*rng.pick(&keys), anything(rng));
    if let Some(Value::Object(props)) = props(project, rng) {
        props.insert(key.into(), value);
    }
}

fn parent(project: &mut Value, rng: &mut Rng) {
    let ids = ids(project);
    let id = match rng.below(6) {
        0 => Value::Null,
        _ => json!(rng.pick(&ids)),
    };
    if let Some(node) = one(project, "nodes", rng) {
        node["parentId"] = id;
    }
}

/// Another node has the ID, or nobody can have it.
fn identity(project: &mut Value, rng: &mut Rng) {
    let ids = ids(project);
    let id = match rng.below(5) {
        0 => json!(""),
        1 => json!("a/b//"),
        _ => json!(rng.pick(&ids)),
    };
    let Some(node) = one(project, "nodes", rng) else {
        return;
    };
    match rng.below(2) {
        0 => node["id"] = id,
        _ => {
            let mut twin = node.clone();
            twin["sortKey"] = extreme(rng);
            list(project, "nodes").push(twin);
        }
    }
}

fn reference(project: &mut Value, rng: &mut Rng) {
    let ids = ids(project);
    let id = rng.pick(&ids).clone();
    let is_reference = |value: &Value| {
        let keys = [
            "tokenId",
            "styleId",
            "componentId",
            "assetId",
            "fontId",
            "to",
        ];
        let has = |object: &Map<_, _>| keys.iter().any(|key| object.contains_key(*key));
        value.as_object().is_some_and(has)
    };
    let keys = [
        "tokenId",
        "styleId",
        "componentId",
        "assetId",
        "fontId",
        "to",
    ];
    let nodes = &mut project["nodes"];
    if let Some(Value::Object(object)) = somewhere(nodes, rng, is_reference) {
        for key in keys {
            if let Some(value) = object.get_mut(key) {
                *value = json!(id);
            }
        }
    }
}

/// The node is of another kind, at another place, or has no properties to speak of.
fn whole(project: &mut Value, rng: &mut Rng) {
    let (kind, value) = (*rng.pick(&KINDS), anything(rng));
    let sort = *rng.pick(&[i64::MIN, -1, 0, i64::MAX]);
    let part = rng.below(3);
    if let Some(node) = one(project, "nodes", rng) {
        match part {
            0 => node["kind"] = json!(kind),
            1 => node["sortKey"] = json!(sort),
            _ => node["props"] = value,
        }
    }
}

/// Nodes in nodes, deeper than a batch may put them, or components in components.
fn chain(project: &mut Value, rng: &mut Rng) {
    let levels = *rng.pick(&[3, 126, 200, 1500]);
    let kind = *rng.pick(&["frame", "group", "instance"]);
    let ids = ids(project);
    let mut above = rng.pick(&ids).clone();
    let from = rng.next();
    let nodes = list(project, "nodes");
    for level in 0..levels {
        let id = format!("deep-{from}-{level}");
        let next = format!("deep-{from}-{}", level + 1);
        let props = match kind {
            "instance" => json!({"width":10,"height":10,"component":{"name":"C"}}),
            _ => json!({"width":10,"height":10,"layout":{"mode":"column"}}),
        };
        let is_component = kind == "instance";
        let parent = if is_component {
            "parts"
        } else {
            above.as_str()
        };
        let shell = if is_component { "frame" } else { kind };
        nodes.push(json!({"id":id,"parentId":parent,"sortKey":0,"kind":shell,"props":props}));
        if is_component {
            let props = json!({"componentId":next});
            for twin in 0..2 {
                nodes.push(
                    json!({"id":format!("{id}-{twin}"),"parentId":id,"sortKey":twin,
                    "kind":"instance","props":props}),
                );
            }
        }
        above = id;
    }
}

fn missing(project: &mut Value, rng: &mut Rng) {
    let node = props(project, rng);
    let Some(Value::Object(object)) = node.and_then(|node| somewhere(node, rng, Value::is_object))
    else {
        return;
    };
    let keys: Vec<String> = object.keys().cloned().collect();
    if !keys.is_empty() {
        object.remove(rng.pick(&keys));
    }
}
