//! Two screens with the looks of Task 65: glass, growing blurs, masks, blend modes, made textures, turns
//! and copies, joined shapes, tapers and text along a path.
use super::{node, picture};
use fagent_storage::{BatchRequest, Storage};
use serde_json::{json, Value};

pub fn effects(storage: &Storage) {
    let project = storage.create_project("effects", "Effects").unwrap();
    let photo = picture(&project);
    let on = |id: &str, kind: &str, parent: &str, at: [f64; 4], look: Value| {
        let [x, y, width, height] = at;
        let mut props = json!({"name":id,"x":x,"y":y,"width":width,"height":height});
        let look = look.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(look);
        node(id, kind, Some(parent), props)
    };
    let word = |id: &str, parent: &str, at: [f64; 4], words: &str, size: f64, look: Value| {
        let mut all = json!({"text":words,"fontId":"font_bundled","fontSize":size,
            "lineHeight":1.25 * size,"fill":"#ffffff"});
        let look = look.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(look);
        on(id, "text", parent, at, all)
    };
    let sunset = json!([{"type":"mesh","points":[[0,0,"#1d3f8f"],[1,0,"#5856d6"],[0.5,0.45,"#e0567a"],[0,1,"#ff9f45"],[1,1,"#ffd36b"]]},
        {"type":"noise","size":1,"density":0.5,"colors":["#ffffff18"]}]);
    let rays = json!({"type":"radial","count":12,"center":[0.5,4.2]});
    let star = "M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z";
    let operations = vec![
        node("home", "page", None, json!({"name":"Home"})),
        node(
            "trip",
            "frame",
            Some("home"),
            json!({"name":"Trip","width":390,"height":844,"radius":40,"cornerSmoothing":0.6,"fill":sunset}),
        ),
        on(
            "sun",
            "rectangle",
            "trip",
            [150., 150., 90., 90.],
            json!({"radius":45,"fill":"#ffe7a8"}),
        ),
        on(
            "rays",
            "frame",
            "trip",
            [192., 106., 6., 28.],
            json!({"radius":3,"fill":"#ffe7a8","repeat":rays}),
        ),
        word(
            "arc",
            "trip",
            [75., 60., 240., 120.],
            "Along the coast",
            26.,
            json!({"textAlign":"center",
            "textPath":{"path":"M0 118A120 118 0 0 1 240 118"}}),
        ),
        on(
            "list",
            "frame",
            "trip",
            [24., 320., 342., 250.],
            json!({"clip":true,
            "mask":{"type":"linear","stops":[[0.7,"#000"],[1,"#0000"]]}}),
        ),
        on(
            "photo",
            "image",
            "trip",
            [234., 600., 130., 96.],
            json!({"assetId":photo,"fit":"cover","radius":18,"rotate":8,
            "adjust":{"saturation":0.6,"contrast":0.3},"shadow":[{"y":10,"blur":24,"color":"#00000060"}]}),
        ),
        on(
            "badge",
            "vector",
            "trip",
            [40., 596., 104., 104.],
            json!({"viewBox":[24,24],"rotate":-12,
            "path":[{"d":"M12 0a12 12 0 1 0 0 24 12 12 0 1 0 0-24z"},{"d":star,"op":"subtract"}],
            "fill":{"type":"linear","angle":135,"stops":[[0,"#ffffff"],[1,"#ffd36b"]]},
            "shadow":[{"y":6,"blur":14,"color":"#00000055"}]}),
        ),
        on(
            "stroke",
            "vector",
            "trip",
            [150., 640., 80., 50.],
            json!({"viewBox":[80,50],"path":"M4 40C26-10 46 70 76 10","fill":"none",
            "stroke":{"color":"#ffffff","width":7,"taper":[1,0.1]}}),
        ),
        on(
            "bar",
            "frame",
            "trip",
            [24., 736., 342., 72.],
            json!({"radius":36,"cornerSmoothing":0.6,"fill":"#ffffff1a",
            "effects":[{"type":"glass"}],"shadow":[{"y":10,"blur":30,"color":"#00000033"}]}),
        ),
        word(
            "bar-title",
            "bar",
            [0., 22., 342., 28.],
            "Start the trip",
            20.,
            json!({"textAlign":"center"}),
        ),
        node(
            "poster",
            "frame",
            Some("home"),
            json!({"name":"Poster","width":390,"height":844,"radius":40,"fill":"#f4efe6"}),
        ),
        on(
            "disc",
            "rectangle",
            "poster",
            [40., 60., 220., 220.],
            json!({"radius":110,"fill":"#e0567a"}),
        ),
        on(
            "multiply",
            "rectangle",
            "poster",
            [130., 130., 220., 220.],
            json!({"radius":110,"fill":"#35a8c2","blendMode":"multiply"}),
        ),
        on(
            "halftone",
            "rectangle",
            "poster",
            [24., 380., 160., 110.],
            json!({"fill":{"type":"linear","angle":90,"stops":[[0,"#13182a"],[1,"#f4efe6"]]},
            "effects":[{"type":"halftone","size":7,"colors":["#13182a"]}]}),
        ),
        on(
            "paper",
            "rectangle",
            "poster",
            [206., 380., 160., 110.],
            json!({"fill":"#ffcc4d","effects":[{"type":"texture","size":10,"radius":5}]}),
        ),
        on(
            "tile",
            "rectangle",
            "poster",
            [330., 20., 14., 14.],
            json!({"radius":7,"fill":"#5856d6","opacity":0}),
        ),
        on(
            "dots",
            "rectangle",
            "poster",
            [24., 520., 342., 70.],
            json!({"radius":18,"stroke":{"color":"#5856d6","width":2,"dash":[10,6]},
            "fill":["#ffffff",{"type":"pattern","nodeId":"tile","gap":10,"offset":"row","opacity":0.35}]}),
        ),
        word(
            "headline",
            "poster",
            [24., 620., 342., 90.],
            "Print",
            84.,
            json!({
            "fill":{"type":"conic","stops":[[0,"#e0567a"],[0.5,"#5856d6"],[1,"#e0567a"]]},"stroke":{"color":"#13182a","width":2}}),
        ),
        word(
            "small",
            "poster",
            [24., 730., 342., 40.],
            "underlined by hand",
            24.,
            json!({"fill":"#13182a",
            "textDecoration":{"line":"underline","style":"wavy","color":"#e0567a","thickness":2}}),
        ),
        on(
            "shade",
            "frame",
            "poster",
            [0., 684., 390., 160.],
            json!({"effects":[{"type":"backdrop-blur","radius":[0,8]}]}),
        ),
    ];
    let cards = (0..4).flat_map(|i| {
        let (card, line) = (format!("stop-{i}"), format!("stop-{i}-name"));
        let names = ["Lighthouse", "Harbour", "Old bridge", "Pine beach"];
        [
            on(&card, "frame", "list", [0., 68. * f64::from(i), 342., 58.], json!({"radius":18,"cornerSmoothing":0.6,"fill":"#ffffff30",
                "stroke":{"color":{"type":"linear","angle":160,"stops":[[0,"#ffffffa0"],[1,"#ffffff10"]]},"width":1}})),
            word(&line, &card, [18., 17., 280., 24.], names[i as usize], 18., json!({})),
        ]
    });
    let request: BatchRequest = serde_json::from_value(json!({
        "projectId":project.id(),"idempotencyKey":"seed","expectedRevision":1,
        "operations":operations.into_iter().chain(cards).collect::<Vec<_>>()
    }))
    .unwrap();
    project.apply_batch(request).unwrap();
}
