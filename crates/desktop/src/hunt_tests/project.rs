//! A small sound project with one of everything a design can have.
use crate::tab::fixture::{self, node, FONT, IMAGES};
use serde_json::{json, Value};

/// What a server would send for it.
pub fn sound(id: &str) -> Value {
    let nodes = json!([
        node("home", None, "page", json!({"name":"Home"})),
        node(
            "parts",
            None,
            "page",
            json!({"name":"Parts","layout":{"mode":"free"}})
        ),
        node("card", Some("home"), "frame", card()),
        node(
            "title",
            Some("card"),
            "text",
            json!({"text":"Crème brûlée 🙂","fontId":FONT,"fontSize":20,"lineHeight":28,
                "width":"fill","height":"hug","fill":{"tokenId":"ink"},"textAlign":"center",
                "letterSpacing":0.5,"maxLines":2,"textOverflow":"ellipsis"})
        ),
        node(
            "copy",
            Some("card"),
            "text",
            json!({"text":"One\ntwo","styleId":"body","width":200,"height":60,
                "responsive":[{"maxWidth":400,"props":{"visible":false}}]})
        ),
        node(
            "photo",
            Some("card"),
            "image",
            json!({"assetId":IMAGES[0],"width":120,"height":80,"radius":[4,8,12,16],
                "fit":"cover","links":[{"to":"other","on":"click"}]})
        ),
        node(
            "sky",
            Some("card"),
            "rectangle",
            json!({"width":90,"height":40,"fill":{"styleId":"dusk"},"opacity":0.7,
                "shadow":[{"x":0,"y":4,"blur":12,"color":"#17324d55"},
                    {"x":0,"y":1,"blur":2,"inset":true,"color":{"tokenId":"ink"}}],
                "states":{"hover":{"opacity":1,"fill":"#ff0000"}}})
        ),
        node(
            "group",
            Some("card"),
            "group",
            json!({"width":200,"height":60,"clip":true,"layout":{"mode":"row","gap":8,
                "padding":[4,8],"align":"center","justify":"between","wrap":true}})
        ),
        node("icon", Some("group"), "vector", vector()),
        node(
            "dial",
            Some("card"),
            "group",
            json!({"width":60,"height":40,"rotate":-30,"flip":"x","layout":{"mode":"free"},
                "repeat":{"type":"radial","count":5,"center":[0.5,2],"angle":20}})
        ),
        node(
            "tick",
            Some("dial"),
            "frame",
            json!({"x":4,"y":6,"width":12,"height":20,"fill":"#d62456","rotate":15,
                "effects":[{"type":"blur","radius":1}],
                "repeat":{"type":"linear","count":3,"offset":[{"tokenId":"round"},-2.5]}})
        ),
        node("use", Some("group"), "instance", instance()),
        node(
            "filled",
            Some("use"),
            "rectangle",
            json!({"slotId":"slot","width":10,"height":10,"fill":"#00aa66"})
        ),
        node(
            "other",
            Some("home"),
            "frame",
            json!({"width":300,"height":"hug","fill":"#17324d","theme":"dark",
                "layout":{"mode":"column","gap":8,"padding":16}})
        ),
        node(
            "nested",
            Some("other"),
            "instance",
            json!({"componentId":"panel","overrides":{"inner/label":{"text":"Deep"}}})
        ),
        node(
            "chip",
            Some("parts"),
            "frame",
            json!({"component":{"name":"Chip"},"width":120,"height":40,"radius":20,
                "fill":{"tokenId":"paper"},"layout":{"mode":"row","padding":8,"gap":4}})
        ),
        node(
            "label",
            Some("chip"),
            "text",
            json!({"text":"Daily","fontId":FONT,"fontSize":12,"lineHeight":16})
        ),
        node(
            "slot",
            Some("chip"),
            "frame",
            json!({"slot":true,"width":20,"height":20})
        ),
        node(
            "panel",
            Some("parts"),
            "frame",
            json!({"component":{"name":"Panel"},"width":200,"height":80})
        ),
        node(
            "inner",
            Some("panel"),
            "instance",
            json!({"componentId":"chip","x":10,"y":10})
        ),
        node("mark", Some("parts"), "vector", {
            let mut mark = vector();
            mark["component"] = json!({"name":"Mark"});
            mark
        }),
    ]);
    let snapshot = fixture::snapshot(id, "Hunted", 1, nodes);
    let mut snapshot: Value = serde_json::from_str(&snapshot).unwrap();
    for (order, node) in snapshot["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        node["sortKey"] = Value::from(order);
    }
    let color = |id: &str, light: &str, dark: &str| {
        json!({"id":id,"name":id,"type":"color",
            "value":{"default":light,"themes":{"dark":dark}}})
    };
    snapshot["tokens"] = json!([
        color("ink", "#17324d", "#f6f7fb"),
        color("paper", "#fffaf0", "#101418"),
        {"id":"alias","name":"Alias","type":"color","value":{"aliasId":"ink"}},
        {"id":"round","name":"Round","type":"dimension","value":{"default":12,"themes":{}}},
    ]);
    snapshot["styles"] = json!([
        {"id":"dusk","name":"Dusk","kind":"fill","value":{"type":"linear","angle":90,
            "stops":[[0,"#e9a15f"],[1,{"tokenId":"ink"}]]}},
        {"id":"body","name":"Body","kind":"text","value":{"fontId":FONT,"fontSize":14,
            "lineHeight":20,"fill":{"tokenId":"alias"}}},
    ]);
    snapshot["notes"] = json!([{"id":"n1","nodeId":"card","text":"The text may overflow"}]);
    snapshot
}

fn card() -> Value {
    json!({"name":"Card","width":342,"height":420,"radius":{"tokenId":"round"},"clip":true,
        "fill":{"tokenId":"paper"},"flowStart":"Start",
        "stroke":[{"color":{"tokenId":"ink"},"width":2,"align":"inside"},
            {"color":["#112233","#223344","#334455","#445566"],"width":[1,2,3,4],
             "align":"outside"}],
        "layout":{"mode":"column","padding":{"tokenId":"round"},"gap":12},
        "animations":[{"name":"fade-in","duration":300,"easing":"ease-out",
            "keyframes":[{"opacity":0,"fill":"#ffffff"},{"opacity":1}]}]})
}

fn vector() -> Value {
    json!({"width":24,"height":24,"viewBox":[0,0,24,24],"fill":"#2050d0",
        "path":[{"d":"M4 2h2v20H4z"},{"d":"M6 3h14v10H6z","fill":{"tokenId":"ink"},"opacity":0.4,
            "fillRule":"evenodd"}],
        "stroke":{"color":{"tokenId":"ink"},"width":1.5,"cap":"round","join":"bevel"}})
}

fn instance() -> Value {
    json!({"componentId":"chip","width":140,"stroke":{"color":"#d62456","width":1},
        "overrides":{"label":{"text":"Weekly","fill":"#d62456","opacity":0.9}}})
}
