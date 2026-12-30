//! Evidence from immutable measured lines. Advance width is never called glyph ink. What a clip cuts of a
//! turned text is looked at where it is seen, in the box of the clip as layout has it.
use fagent_layout::{turned, Flip};
use fagent_vector::kurbo::{Affine, Rect};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Items a job stores; the summary counts the rest as `omittedNodes`. Responses that repeat a
/// job's diagnostics (render records, context) show the first 12; `inspect_layout` pages all.
/// Items are stored warnings first, so every cap keeps warnings before info.
const MAX_NODES: usize = 500;
/// Advance and clip checks, and the silent ink floor, stay this strict.
const EDGE_TOLERANCE: f64 = 0.5;
/// Ink-only overhang of an edge up to max(INK_INFO_MIN px, INK_INFO_EM × fontSize) is `info`.
const INK_INFO_MIN: f64 = 1.5;
const INK_INFO_EM: f64 = 0.1;
const LAYOUT_GRID: f64 = 1. / 64.;

/// Text past its own box, cut by a default clip or the text's own clip, or with small ink
/// overhang only (`inkOnly`).
pub const TEXT_CONTENT_OUTSIDE_BOX: &str = "TEXT_CONTENT_OUTSIDE_BOX";
/// Text that fits its own box, cut only by ancestors with an authored `clip:true` (FB-36).
pub const TEXT_CLIPPED_BY_ANCESTOR: &str = "TEXT_CLIPPED_BY_ANCESTOR";
/// One per job: counts and provenance for the items above.
pub const TEXT_OVERFLOW_SUMMARY: &str = "TEXT_OVERFLOW_SUMMARY";

/// How a line's measured ink relates to its own box.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Ink {
    Fits,
    /// Every edge overhangs by at most the ink tolerance.
    Info,
    Warn,
}

/// What cuts a line: a clip, or the edge of a picture, which only counts past `ink` pixels of
/// glyph overhang.
struct Cut<'a> {
    id: &'a Value,
    bounds: [f64; 4],
    authored: bool,
    ink: f64,
    /// From where layout has the text to where `bounds` are, when something between them is turned.
    way: Option<Affine>,
}

impl Cut<'_> {
    /// Whether it cuts anything of a line with this `advance` and `ink`.
    fn cuts(&self, advance: [f64; 4], ink: Option<[f64; 4]>) -> bool {
        let Some(way) = self.way else {
            return outside_x(advance, self.bounds, EDGE_TOLERANCE)
                || ink.is_some_and(|r| outside(r, self.bounds, self.ink));
        };
        let seen = |[x, y, width, height]: [f64; 4]| {
            let r = way.transform_rect_bbox(Rect::new(x, y, x + width, y + height));
            [r.x0, r.y0, r.width(), r.height()]
        };
        // Its line may stand upright there.
        outside(seen(advance), self.bounds, EDGE_TOLERANCE)
            || ink.is_some_and(|r| outside(seen(r), self.bounds, self.ink))
    }
}

/// The `rotate` and `flip` of `node` as [`fagent_layout::SceneNode::turn`] has them.
fn turn(node: &Value) -> Option<Affine> {
    let (angle, flip) = (node.get("rotate"), node.get("flip"));
    if angle.is_none() && flip.is_none() {
        return None;
    }
    let [x, y, width, height] = rect(&node["bounds"])?;
    let flip = flip.and_then(|flip| Flip::deserialize(flip).ok());
    let [across, down] = flip.unwrap_or_default().scale();
    let middle = (x + width / 2.0, y + height / 2.0);
    let turn = turned(angle.and_then(finite).unwrap_or(0.0));
    let turn = turn * Affine::scale_non_uniform(across, down);
    Some(Affine::translate(middle) * turn * Affine::translate((-middle.0, -middle.1)))
}

/// Adds the items of the whole scene to its diagnostics, at most [`MAX_NODES`], and a summary.
pub fn append(scene: &mut Value, intentional: &[String]) {
    let mut issues = measured(scene, None, intentional);
    let total = issues.len();
    if total == 0 {
        return;
    }
    issues.truncate(MAX_NODES);
    // One summary per job carries the full provenance once; items reference it by key.
    issues.push(
        json!({"code":TEXT_OVERFLOW_SUMMARY,"scope":"complete-measured-scene-before-pagination",
        "sourceSceneKey":scene["provenance"]["sourceSceneKey"],"reportedNodes":issues.len(),
        "omittedNodes":total-issues.len(),"provenance":scene["provenance"]}),
    );
    if let Some(diagnostics) = scene["diagnostics"].as_array_mut() {
        diagnostics.extend(issues);
    }
}

/// All items of a picture of the node `root`: it and what it holds, drawn without its ancestors
/// and cut at its edges, as an export or the PNG of a frame shows them.
pub fn of_picture(scene: &Value, root: &str, intentional: &[String]) -> Vec<Value> {
    measured(scene, Some(root), intentional)
}

/// The items of the scene, or of the picture of one node, warnings first.
fn measured(scene: &Value, picture: Option<&str>, intentional: &[String]) -> Vec<Value> {
    let Some(nodes) = scene["nodes"].as_array() else {
        return Vec::new();
    };
    let by_id: HashMap<_, _> = nodes
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let intentional: HashSet<_> = intentional.iter().map(String::as_str).collect();
    let mut issues = Vec::new();
    // Along a path the lines are not where their `x` and `y` say; layout reports what does not fit.
    let straight = |n: &&Value| n["kind"] == "text" && n["textPath"].is_null();
    for node in nodes.iter().filter(straight) {
        let id = node["id"].as_str().unwrap_or("");
        let Some(own) = rect(&node["bounds"]) else {
            continue;
        };
        let tolerance = ink_tolerance(node);
        // Only an ancestor's authored `clip:true` is a deliberate cut; a frame's default clip
        // and the text's own clip stay warnings.
        let mut clips = Vec::new();
        let mut current = Some(node);
        let mut hidden = false;
        let mut shown = picture.is_none();
        let mut way: Option<Affine> = None;
        while let Some(ancestor) = current {
            hidden |= ancestor["opacity"].as_f64() == Some(0.);
            shown |= picture.is_some_and(|root| ancestor["id"] == root);
            let clip = ancestor["clip"] == true;
            let edge = shown && picture.is_some();
            if let Some(bounds) = rect(&ancestor["bounds"]).filter(|_| clip || edge) {
                clips.push(Cut {
                    id: &ancestor["id"],
                    bounds,
                    authored: ancestor["clipAuthored"] == true && !std::ptr::eq(ancestor, node),
                    ink: if clip { EDGE_TOLERANCE } else { tolerance },
                    way,
                });
            }
            if edge {
                break;
            }
            if let Some(turn) = turn(ancestor) {
                way = Some(turn * way.unwrap_or_default());
            }
            current = ancestor["parentId"]
                .as_str()
                .and_then(|p| by_id.get(p).copied());
        }
        if hidden || !shown {
            continue;
        }
        let mut examples = Vec::new();
        let mut count = 0;
        let mut has_ink = false;
        let (mut own_warn, mut ink_info, mut default_cut, mut authored_cut) =
            (false, false, false, false);
        for (index, line) in node["lines"].as_array().into_iter().flatten().enumerate() {
            let (Some(x), Some(y), Some(width)) = (
                finite(&line["x"]),
                finite(&line["y"]),
                finite(&line["width"]),
            ) else {
                continue;
            };
            let advance = [own[0] + x, own[1] + y, width, 0.];
            let ink = rect(&line["inkBounds"])
                .map(|r| [advance[0] + r[0], advance[1] + r[1], r[2], r[3]]);
            has_ink |= ink.is_some();
            let advance_outside = outside_x(advance, own, EDGE_TOLERANCE);
            let ink_class = ink.map_or(Ink::Fits, |r| classify(r, advance, own, tolerance));
            let cuts: Vec<_> = clips.iter().filter(|cut| cut.cuts(advance, ink)).collect();
            if !advance_outside && ink_class == Ink::Fits && cuts.is_empty() {
                continue;
            }
            own_warn |= advance_outside || ink_class == Ink::Warn;
            ink_info |= ink_class == Ink::Info;
            default_cut |= cuts.iter().any(|cut| !cut.authored);
            authored_cut |= cuts.iter().any(|cut| cut.authored);
            count += 1;
            if examples.len() < 2 {
                let clip_ids: Vec<_> = cuts.iter().map(|cut| cut.id).collect();
                examples.push(json!({"lineIndex":index,"advance":{"x":advance[0],"baselineY":advance[1],"width":width,"outsideOwnBox":advance_outside},
                    "ink":ink.map(|r| json!({"x":r[0],"y":r[1],"width":r[2],"height":r[3],"outsideOwnBox":ink_class != Ink::Fits})),"clipNodeIds":clip_ids}));
            }
        }
        if count == 0 {
            continue;
        }
        let deliberate = intentional.contains(id);
        let mut issue = json!({"code":TEXT_CONTENT_OUTSIDE_BOX,"severity":"warning",
            "nodeId":id,"fontId":node["fontId"],"scope":"complete-measured-scene-before-pagination",
            "intentionalOverflow":deliberate,"outsideLineCount":count,"examples":examples,"box":node["bounds"],
            "inkEvidence":if has_ink {"measured"}else{"unavailable"},
            "sourceSceneKey":scene["provenance"]["sourceSceneKey"],
            "message":"Measured text exceeds its box or a clip. Advance is layout width; ink is measured glyph extent when available. Overflow can be intentional; this advisory never changes authoring."});
        if own_warn || default_cut {
            if deliberate {
                issue["severity"] = json!("info");
            }
        } else {
            issue["severity"] = json!("info");
            if ink_info {
                issue["inkOnly"] = json!(true);
                issue["inkTolerance"] = json!(tolerance);
            }
            issue["message"] = json!(match (authored_cut, ink_info) {
                (true, false) => "Measured text fits its box, but an ancestor with an authored clip:true hides part of it. Set clip:false on that ancestor or move the text if it should show; this advisory never changes authoring.",
                (true, true) => "Measured text fits its box apart from glyph ink overhanging it by no more than inkTolerance per edge, and an ancestor with an authored clip:true hides part of it. Set clip:false on that ancestor or move the text if it should show; this advisory never changes authoring.",
                _ => "Measured glyph ink overhangs the text box by no more than inkTolerance per edge; the advance fits. A clip flush with the box would cut it; this advisory never changes authoring.",
            });
            if authored_cut {
                issue["code"] = json!(TEXT_CLIPPED_BY_ANCESTOR);
            } else {
                debug_assert!(ink_info);
            }
        }
        issues.push(issue);
    }
    // Warnings first (stable, so node order holds within a severity): every cap or drop
    // downstream keeps the first items, so info can never push a warning out.
    issues.sort_by_key(|issue| issue["severity"] != "warning");
    issues
}
fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}
fn rect(v: &Value) -> Option<[f64; 4]> {
    Some([
        finite(&v["x"])?,
        finite(&v["y"])?,
        finite(&v["width"])?,
        finite(&v["height"])?,
    ])
}
/// Per-edge ink overhang reported as `info` rather than `warning` (FB-47): glyph bearings
/// (a leading "J", italics) reach past the advance by a fraction of an em.
fn ink_tolerance(node: &Value) -> f64 {
    let size = finite(&node["fontSize"]).unwrap_or(0.);
    INK_INFO_MIN.max(INK_INFO_EM * size)
}
/// Fits when every edge stays within its silent floor; `Warn` when any edge passes
/// `tolerance`; otherwise `Info`.
fn classify(ink: [f64; 4], advance: [f64; 4], own: [f64; 4], tolerance: f64) -> Ink {
    let horizontal = own_ink_tolerance(advance, own);
    let edges = [
        (own[0] - ink[0], horizontal),
        (ink[0] + ink[2] - own[0] - own[2], horizontal),
        (own[1] - ink[1], EDGE_TOLERANCE),
        (ink[1] + ink[3] - own[1] - own[3], EDGE_TOLERANCE),
    ];
    edges
        .iter()
        .map(|&(overhang, floor)| match overhang {
            o if o <= floor => Ink::Fits,
            o if o <= tolerance => Ink::Info,
            _ => Ink::Warn,
        })
        .max()
        .unwrap_or(Ink::Fits)
}
fn own_ink_tolerance(advance: [f64; 4], own: [f64; 4]) -> f64 {
    // Silent floor for ink past the own box. Canvas ink is independent of layout advance:
    // a snug measured-advance box (e.g. hug text) may have a small glyph bearing/raster
    // metric overhang, so allow one measurement pixel horizontally in that case only.
    // Overhang past this floor up to `ink_tolerance` is reported as `info`, beyond it as a
    // warning. Clips and advance overflow keep the strict EDGE_TOLERANCE.
    let snug = (advance[0] - own[0]).abs() <= LAYOUT_GRID
        && (advance[0] + advance[2] - own[0] - own[2]).abs() <= LAYOUT_GRID;
    if snug {
        1.
    } else {
        EDGE_TOLERANCE
    }
}
fn outside_x(r: [f64; 4], b: [f64; 4], tolerance: f64) -> bool {
    r[0] < b[0] - tolerance || r[0] + r[2] > b[0] + b[2] + tolerance
}
fn outside(r: [f64; 4], b: [f64; 4], tolerance: f64) -> bool {
    outside_x(r, b, tolerance) || r[1] < b[1] - tolerance || r[1] + r[3] > b[1] + b[3] + tolerance
}
