//! Turned nodes (Task 65, P8): what is hit is what is seen, and where the corners of a node are.
use super::*;
use fagent_paint_vello::vello_common::kurbo::Affine;
use fagent_paint_vello::vello_common::peniko::ImageAlphaType;
use fagent_paint_vello::{encode_prepared, EncodeOptions};
use vello_cpu::{Pixmap, RenderContext};

const SIDE: usize = 160;

/// Numbers that look random, the same in every run.
struct Random(u64);

impl Random {
    fn next(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next(10_000) as f64 / 10_000.0
    }
}

fn shown(nodes: &[Value]) -> Model {
    let mut project = snapshot(1, "");
    let list = project["nodes"].as_array_mut().unwrap();
    list.retain(|n| n["id"] == "page");
    let frame = json!({"width":SIDE,"height":SIDE,"fill":"#ffffff"});
    list.push(json!({"id":"frame","parentId":"page","sortKey":0,"kind":"frame","props":frame}));
    list.extend_from_slice(nodes);
    let mut model = Model::new();
    model.load_snapshot(&project.to_string()).unwrap();
    model.set_layout(vec![place("frame", 0.0)]);
    let side = SIDE as f64;
    model.compute(1, "frame", side, side, "d").unwrap();
    assert!(model.commit("frame"));
    model
}

/// Every node in a color of its own that hides what is behind it. A point where the picture has one of these
/// colors belongs to that node.
#[test]
fn the_node_that_is_hit_is_the_one_whose_pixel_is_there() {
    let mut random = Random(11);
    let (mut looked, mut turned) = (0, 0);
    for _ in 0..60 {
        let mut nodes: Vec<Value> = Vec::new();
        let mut sizes = vec![("frame".to_owned(), [160.0, 160.0])];
        for i in 0..14_u64 {
            let (parent, [w, h]) = sizes[random.next(sizes.len() as u64) as usize].clone();
            let size = [random.range(0.2, 1.1) * w, random.range(0.2, 1.1) * h];
            let mut props = json!({"x":random.range(-0.3, 0.8) * w,"y":random.range(-0.3, 0.8) * h,
                "width":size[0],"height":size[1],"clip":random.next(2) == 0,
                "fill":format!("#{:02x}{:02x}80", 10 * i + 5, 250 - 10 * i)});
            if random.next(2) == 0 {
                let angles = [90.0, 180.0, -45.0, random.range(-180.0, 180.0)];
                props["rotate"] = json!(angles[random.next(4) as usize]);
                turned += 1;
            }
            if random.next(4) == 0 {
                props["flip"] = json!(["x", "y", "xy"][random.next(3) as usize]);
            }
            let id = format!("n{i}");
            nodes.push(json!({"id":id,"parentId":parent,"sortKey":i,"kind":"frame","props":props}));
            sizes.push((id, size));
        }
        let mut model = shown(&nodes);
        let mut context = RenderContext::new(SIDE as u16, SIDE as u16);
        let (frames, paint) = model.frames_and_paint();
        let frame = frames[0];
        let options = EncodeOptions::default();
        let camera = Affine::IDENTITY;
        encode_prepared(
            &mut context,
            &frame.scene,
            &frame.prepared,
            paint,
            camera,
            options,
        );
        context.flush();
        let mut pixels = Pixmap::new(SIDE as u16, SIDE as u16);
        context.render(&mut pixels, &mut vello_cpu::Resources::new());
        let pixels = pixels.take_rgba8(ImageAlphaType::Alpha);
        let color = |x: usize, y: usize| -> [u8; 4] {
            let at = (y * SIDE + x) * 4;
            pixels[at..at + 4].try_into().unwrap()
        };
        for (x, y) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))) {
            // Not on an edge, whose pixels are of two nodes.
            let own = color(x, y);
            let near = [(x.max(1) - 1, y), (x + 1, y), (x, y.max(1) - 1), (x, y + 1)];
            let mut near = near.into_iter().filter(|(x, y)| *x < SIDE && *y < SIDE);
            if !near.all(|(x, y)| color(x, y) == own) {
                continue;
            }
            let expected = match own {
                [255, 255, 255, _] => "frame".to_owned(),
                [r, ..] => format!("n{}", (r - 5) / 10),
            };
            let at = (x as f64 + 0.5, y as f64 + 0.5);
            let found = hit(&model, at.0, at.1, 1).map(|(_, id)| id);
            assert_eq!(found.as_deref(), Some(&*expected), "{at:?} {own:?}");
            looked += 1;
        }
    }
    assert!(looked > 1_000_000 && turned > 300, "{looked} {turned}");
}

#[test]
fn a_turned_node_says_where_its_corners_are_and_copies_are_not_hit() {
    let boxed = |id: &str, parent: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":0,"kind":"frame","props":props});
    let model = shown(&[
        boxed(
            "a",
            "frame",
            json!({"x":60,"y":40,"width":40,"height":20,"rotate":90}),
        ),
        boxed(
            "b",
            "a",
            json!({"x":0,"y":0,"width":10,"height":10,"flip":"x"}),
        ),
        boxed(
            "c",
            "frame",
            json!({"x":10,"y":100,"width":20,"height":20,
            "repeat":{"type":"linear","count":3,"offset":[30,0]}}),
        ),
        boxed(
            "d",
            "frame",
            json!({"x":140,"y":70,"width":60,"height":10,"rotate":90}),
        ),
    ]);
    let ids: Vec<String> = ["a", "b", "c"].map(String::from).into();
    let [a, b, c] = model.bounds("frame", Some(1), &ids).try_into().unwrap();
    // Bounds are those of layout.
    assert_eq!((a.x, a.y, a.width, a.height), (60.0, 40.0, 40.0, 20.0));
    assert_eq!(
        a.quad,
        Some([[90.0, 30.0], [90.0, 70.0], [70.0, 70.0], [70.0, 30.0]])
    );
    // At the top left of the box, which is at the top right when it is turned.
    assert_eq!(
        b.quad,
        Some([[90.0, 40.0], [90.0, 30.0], [80.0, 30.0], [80.0, 40.0]])
    );
    assert_eq!(c.quad, None);
    let quads: Value = serde_json::to_value(&[a, c]).unwrap();
    assert_eq!(quads[0]["quad"][1], json!([90.0, 70.0]));
    assert!(quads[1].get("quad").is_none());

    assert_eq!(hit(&model, 85.0, 35.0, 1), pair("frame", "b"));
    assert_eq!(hit(&model, 80.0, 65.0, 1), pair("frame", "a"));
    assert_eq!(hit(&model, 65.0, 50.0, 1), pair("frame", "frame"));
    assert_eq!(hit(&model, 20.0, 110.0, 1), pair("frame", "c"));
    assert_eq!(hit(&model, 50.0, 110.0, 1), pair("frame", "frame"));
    // Upright it would reach beyond the frame on its right.
    let summary = &model.frame("frame").unwrap().summary;
    assert_eq!(summary.hit_area, Some([0.0, 0.0, 175.0, 160.0]));
}
