//! Random projects read with random options: the OCD form says what the object form says, and
//! the pages of a self-contained frame make the same nodes in an empty project.
//! `OCD_SEEDS=<first>..<end>` runs other seeds than the committed ones.
use super::tests_compare::{pages, same_as_objects, same_outline, source};
use super::tests_copy::{operations, same_nodes, with_paths};
use super::tests_decode::all;
use super::tests_fixture::Project;
use super::tests_generate::{project, Kinds};
use super::tests_values::Random;
use crate::ocd::print::UNSAYABLE;
use fagent_storage::{NodeKind, Snapshot};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};

/// Seeds that each found a fault: masters printed twice, filtered or out of order, one split
/// over pages, and one inside another left without its values.
const FOUND: [u64; 7] = [3, 14, 17, 20, 23, 32, 39];
/// Seeds for projects with vectors.
const VECTORS: [u64; 6] = [1, 2, 3, 4, 5, 6];
/// Seeds for projects whose vectors are components too.
const ICONS: [u64; 6] = [1, 2, 3, 4, 5, 6];

/// Seeds that each test runs too, with what `project` calls extras: the tokens of a page, long
/// IDs and nodes without a line.
const EXTRAS: [u64; 3] = [100, 101, 102];

fn seeds(committed: &[u64]) -> Vec<u64> {
    let Ok(range) = std::env::var("OCD_SEEDS") else {
        return [committed, &EXTRAS].concat();
    };
    let (first, end) = range.split_once("..").unwrap();
    (first.parse().unwrap()..end.parse().unwrap()).collect()
}

fn options(r: &mut Random, s: &Snapshot, frame: &str) -> Value {
    let mut args = json!({ "frameId": frame });
    let themes = s.tokens.iter().flat_map(|t| t.value["themes"].as_object());
    let themes: BTreeSet<_> = themes.flat_map(|t| t.keys()).collect();
    let themes: Vec<_> = themes.into_iter().collect();
    if !themes.is_empty() && r.one_in(2) {
        args["theme"] = json!(r.pick(&themes));
    }
    if r.one_in(3) {
        args["statesMode"] = json!("resolved");
    }
    if r.one_in(3) {
        args["depth"] = json!(r.below(4));
    }
    if r.one_in(3) {
        let keys = [
            "name",
            "text",
            "fill",
            "visible",
            "opacity",
            "responsive",
            "states",
            "width",
            "fontId",
            "fontFamily",
            "fontWeight",
            "styleId",
            "theme",
            "component",
            "layout",
            "slotId",
            "path",
            "stroke",
        ];
        // The last two came with vectors; the seeds above keep their draws.
        let keys = match s.nodes.iter().any(|n| n.kind == NodeKind::Vector) {
            true => &keys[..],
            false => &keys[..keys.len() - 2],
        };
        let some: BTreeSet<_> = (0..1 + r.below(5)).map(|_| r.pick(keys)).collect();
        args["properties"] = json!(some);
    }
    if r.one_in(4) {
        args["instances"] = json!("expand");
    }
    if r.one_in(3) {
        args["viewports"] = json!([{"width":390,"height":800},{"width":320,"height":800}]);
    }
    if r.one_in(3) {
        args["notes"] = json!(r.pick(&["all", "none"]));
    }
    match r.below(3) {
        0 => args["limit"] = json!(1 + r.below(12)),
        // The longest text and the frame-wide fields fit.
        1 => args["budget"] = json!(16_000 + r.below(8000)),
        _ => {}
    }
    args
}

/// Some nodes of `s`, virtual ones among them, for `UNSAYABLE`.
fn some_nodes(r: &mut Random, s: &Snapshot) -> HashSet<String> {
    let nodes = fagent_storage::instances::expand(&s.nodes).unwrap();
    let nodes = nodes.into_iter().filter(|_| r.one_in(5));
    nodes.map(|node| node.id).collect()
}

/// Whether a copy can hold everything the source names: each parent and master comes before
/// its use, and no link leaves the source.
fn self_contained(operations: &Value) -> bool {
    let operations = operations.as_array().unwrap();
    let created = operations.iter().filter(|op| op["op"] == "create_node");
    let mut ids = BTreeSet::new();
    let mut links = Vec::new();
    for op in created {
        let named = [&op["parentId"], &op["props"]["componentId"]];
        let mut named = named.iter().filter_map(|id| id.as_str());
        if !named.all(|id| ids.contains(id)) {
            return false;
        }
        ids.insert(op["id"].as_str().unwrap());
        links.extend(op["props"]["links"].as_array().into_iter().flatten());
    }
    let mut targets = links.iter().filter_map(|link| link["to"].as_str());
    targets.all(|to| ids.contains(to))
}

/// Tokens before their aliases, then styles, then nodes.
fn targets_first(operations: Vec<Value>) -> Vec<Value> {
    let of = |name: &'static str| operations.iter().filter(move |op| op["op"] == name);
    let mut tokens: Vec<_> = of("upsert_token").cloned().collect();
    let mut out: Vec<Value> = Vec::new();
    while !tokens.is_empty() {
        let left: BTreeSet<_> = tokens
            .iter()
            .map(|op| op["token"]["id"].to_string())
            .collect();
        let waits = |op: &Value| {
            let value = op["token"]["value"].to_string();
            left.iter()
                .any(|id| value.contains(&format!("\"aliasId\":{id}")))
        };
        let (later, now) = tokens.into_iter().partition(waits);
        tokens = later;
        out.extend::<Vec<_>>(now);
    }
    out.extend(of("upsert_style").cloned());
    out.extend(of("create_node").cloned());
    out
}

fn copies(s: &Snapshot, frame: &str, limit: usize) -> bool {
    let args = json!({"frameId":frame,"nodeFormat":"ocd","limit":limit});
    let pages = pages(s, &args);
    if pages.iter().any(|page| page.get("nodes").is_some()) {
        panic!("{frame}: a node has no line");
    }
    let mut operations = with_paths(operations(&source(&pages)), s);
    if !self_contained(&operations) {
        return false;
    }
    // Resources without a line are in the response arrays, in their JSON form.
    let mut resources = Vec::new();
    for (field, op, key) in [
        ("tokens", "upsert_token", "token"),
        ("styles", "upsert_style", "style"),
    ] {
        for mut item in all(&pages, field) {
            item.as_object_mut().unwrap().remove("resolvedValue");
            resources.push(json!({"op":op,key:item}));
        }
    }
    resources.append(operations.as_array_mut().unwrap());
    let resources = targets_first(resources);
    let copy = Project::empty();
    if let Err(e) = copy.try_apply(json!(resources)) {
        panic!("{frame} limit {limit}: {e:?}\n{}", source(&pages));
    }
    same_nodes(
        &copy.snapshot(),
        s,
        frame,
        &format!("{frame} limit {limit}"),
    );
    true
}

#[test]
fn random_projects_read_the_same_in_both_forms_and_copy() {
    read_and_copy(&FOUND, Kinds::WithoutVectors);
}

#[test]
fn random_projects_with_vectors_read_the_same_in_both_forms_and_copy() {
    read_and_copy(&VECTORS, Kinds::Vectors);
}

#[test]
fn random_projects_with_icon_components_read_the_same_in_both_forms_and_copy() {
    read_and_copy(&ICONS, Kinds::Icons);
}

fn read_and_copy(committed: &[u64], kinds: Kinds) {
    let (mut reads, mut made, mut nodes) = (0, 0, 0);
    for seed in seeds(committed) {
        let r = &mut Random::new(seed);
        let extras = !committed.contains(&seed);
        let (project, frames) = project(r, kinds, extras);
        let s = project.snapshot();
        nodes += s.nodes.len();
        println!("seed {seed}: {} nodes", s.nodes.len());
        for _ in 0..12 {
            let frame = r.pick(&frames);
            same_as_objects(&s, options(r, &s, &frame));
            reads += 1;
            if r.one_in(4) {
                let mut args = json!({"nodeId":frame,"limit":1 + r.below(20)});
                args["properties"] = json!(["text", "layout", "fill"]);
                if r.one_in(2) {
                    args["depth"] = json!(r.below(3));
                }
                same_outline(&s, args);
            }
        }
        if extras {
            UNSAYABLE.set(some_nodes(r, &s));
            for _ in 0..6 {
                let frame = r.pick(&frames);
                same_as_objects(&s, options(r, &s, &frame));
                same_outline(&s, json!({"nodeId":frame,"depth":r.below(3)}));
                reads += 1;
            }
            UNSAYABLE.take();
        }
        for _ in 0..2 {
            let frame = r.pick(&frames);
            made += usize::from(copies(&s, &frame, 1 + r.below(30)));
        }
    }
    println!("{reads} reads, {made} copies, {nodes} nodes");
    assert!(made > 0 || std::env::var("OCD_SEEDS").is_ok());
}
