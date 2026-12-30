use super::{super::vector::long_path, *};
use crate::tab::fixture;
use serde_json::json;

/// A page with two frames and an instance of an instance.
fn document() -> Document {
    let node = |id: &str, parent: Option<&str>, kind: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props});
    let snapshot = json!({
        "projectId":"p","name":"Fixture","revision":3,
        "nodes":[
            node("home", None, "page", json!({"name":"Home"})),
            node("screen", Some("home"), "frame", json!({"name":"Screen","width":390,"height":844,
                "radius":32,"clip":true,"fill":"#fafbf6","layout":{"mode":"free"}})),
            node("panel", Some("screen"), "group", json!({"x":24,"y":{"tokenId":"gap"},
                "width":"fill","height":"hug","opacity":0.5,"visible":false,
                "layout":{"mode":"row","gap":{"tokenId":"gap"},"padding":[8,16],"justify":"space-between",
                    "breakpoints":[{"maxWidth":400,"layout":{"mode":"column"}}]},
                "stroke":[{"color":"#000","width":2,"align":"outside","dash":[4,2,1,2],
                    "dashOffset":3,"cap":"round"},{"color":"#fff"}],
                "shadow":[{"y":4,"blur":16,"color":"#1d243322"}],
                "states":{"hover":{"opacity":1}},"links":[]})),
            node("title", Some("screen"), "text", json!({"text":"Hello","styleId":"heading",
                "lineHeight":40,"textAlign":"center","maxLines":2})),
            node("photo", Some("screen"), "image", json!({"assetId":"logo","fit":"cover",
                "crop":{"x":0,"y":0.25,"width":1,"height":0.5}})),
            node("tint", Some("screen"), "rectangle", json!({"styleId":"sky"})),
            node("button", Some("home"), "frame", json!({"component":{"name":"Button"}})),
            node("label", Some("button"), "text", json!({"name":"Label","text":"Go","fill":"#111",
                "fontId":"f","fontSize":14})),
            node("card", Some("home"), "frame", json!({"component":{"name":"Card"},"name":"Card"})),
            node("ok", Some("card"), "instance", json!({"componentId":"button",
                "overrides":{"label":{"text":"OK","fill":"#222"}}})),
            node("one", Some("screen"), "instance", json!({"componentId":"card",
                "overrides":{"ok/label":{"text":"Pay"}}}))
        ],
        "tokens":[{"id":"gap","name":"space/2","type":"dimension","value":8}],
        "styles":[
            {"id":"heading","name":"Heading","kind":"text",
             "value":{"fontId":"f","fontSize":32,"lineHeight":36}},
            {"id":"sky","name":"Sky","kind":"fill","value":"#88bbff"}
        ],
        "assets":[{"id":"logo","mediaType":"image/png"}],
        "fonts":[{"id":"f","family":"Lato","weight":700,"style":"italic"}]
    });
    fixture::document(snapshot)
}

/// The same theme everywhere.
fn default(_: &str) -> String {
    "default".into()
}

fn read(id: &str) -> Sheet {
    sheet(&document(), id, &default).unwrap()
}

/// `label=text` of every row.
fn lines(rows: &[Row]) -> Vec<String> {
    let line = |row: &Row| match row {
        Row::Value { label, value } => format!("{label}={}", value.text),
        Row::Paint { label, paint } | Row::Entry { label, paint, .. } => {
            let opacity = paint.opacity.as_deref().unwrap_or("-");
            format!("{label}={} {opacity}", paint.shown.text)
        }
        Row::Change { label, steps, .. } => {
            let steps: Vec<_> = steps.iter().map(|step| &*step.text).collect();
            format!("{label}={}", steps.join(">"))
        }
        Row::Node { name, kind } => format!("[{kind}] {name}"),
        Row::Block { label, text, .. } => format!("{}={text}", label.as_deref().unwrap_or("")),
    };
    rows.iter().map(line).collect()
}

fn section(sheet: &Sheet, title: &str) -> Vec<String> {
    let found = sheet.sections.iter().find(|section| section.title == title);
    lines(&found.unwrap_or_else(|| panic!("no {title}")).rows)
}

#[test]
fn a_frame_reads_as_in_the_design() {
    let sheet = read("screen");
    assert_eq!(
        (sheet.name.as_str(), sheet.kind.as_str()),
        ("Screen", "Frame")
    );
    assert_eq!(
        section(&sheet, "Layout"),
        [
            "Width=390 px",
            "Height=844 px",
            "Corner radius=32 px",
            "Clip content=On",
            "Fill=#FAFBF6 100%"
        ]
    );
    assert_eq!(sheet.sections.len(), 1);
    assert!(sheet.motions.is_empty());
    assert_eq!(lines(&sheet.more), ["layout.mode=free"]);
}

#[test]
fn every_authored_property_has_a_place() {
    let sheet = read("panel");
    assert_eq!(sheet.name, "panel", "an unnamed node shows its ID");
    assert_eq!(
        section(&sheet, "Layout"),
        [
            "Width=Fill",
            "Height=Hug",
            "Position=24, space/2 px",
            "Opacity=50%",
            "Visible=Off",
            "Direction=Row",
            "Gap=space/2",
            "Padding=8, 16 px",
            "Justify=Space between",
            "Stroke 1=#000000 100%",
            "Width=2 px",
            "Align=Outside",
            "Dash=4, 2, 1, 2 px",
            "Dash offset=3 px",
            "Cap=Round",
            "Stroke 2=#FFFFFF 100%",
            "Shadow=#1D2433 13%",
            "Offset=0, 4 px",
            "Blur=16 px"
        ]
    );
    let more: Vec<_> = lines(&sheet.more)
        .iter()
        .map(|line| line.split('=').next().unwrap().to_owned())
        .collect();
    assert_eq!(more, ["layout.breakpoints", "links", "states"]);
}

/// The outline of a text and a painted border read like any stroke, with the name of the paint.
#[test]
fn a_stroke_and_shadows_of_a_text_have_rows_of_their_own() {
    let sweep = json!({"type":"linear","angle":90,"stops":[[0,"#ffffff"],[1,"#111111"]]});
    let props = json!({"text":"Hi","fontId":"font","fontSize":20,"lineHeight":24,"fill":sweep,
        "stroke":{"color":sweep,"width":2,"align":"outside"},
        "shadow":[{"y":2,"blur":4,"color":"#000000"}]});
    let document = fixture::document(json!({"projectId":"p","name":"Fixture","revision":1,
        "nodes":[{"id":"home","parentId":null,"sortKey":0,"kind":"page","props":{}},
            {"id":"t","parentId":"home","sortKey":0,"kind":"text","props":props}],
        "tokens":[],"styles":[],"assets":[],"fonts":[]}));
    let sheet = sheet(&document, "t", &default).unwrap();
    assert_eq!(
        section(&sheet, "Layout"),
        [
            "Fill=Linear gradient -",
            "Stroke=Linear gradient -",
            "Width=2 px",
            "Align=Outside",
            "Shadow=#000000 100%",
            "Offset=0, 2 px",
            "Blur=4 px"
        ]
    );
}

#[test]
fn glass_and_a_blur_that_grows_have_rows_for_what_is_written() {
    let read = |effects: Value| {
        let props = json!({"width":10,"effects":effects});
        let document = fixture::document(json!({"projectId":"p","name":"Fixture","revision":1,
            "nodes":[{"id":"home","parentId":null,"sortKey":0,"kind":"page","props":{}},
                {"id":"b","parentId":"home","sortKey":0,"kind":"rectangle","props":props}],
            "tokens":[{"id":"soft","name":"Soft","type":"dimension","value":12}],
            "styles":[],"assets":[],"fonts":[]}));
        let sheet = sheet(&document, "b", &default).unwrap();
        (section(&sheet, "Layout")[1..].to_vec(), lines(&sheet.more))
    };
    let growing = json!({"type":"blur","radius":[0, {"tokenId":"soft"}],"angle":90});
    let (rows, _) = read(json!([growing, {"type":"backdrop-blur","radius":[8, 0]}]));
    assert_eq!(
        rows,
        [
            "Layer blur=0, Soft px",
            "Angle=90°",
            "Background blur=8, 0 px",
            "Angle=180°"
        ]
    );
    assert_eq!(read(json!([{"type":"glass"}])).0, ["Glass=On"]);
    let all = json!({"type":"glass","radius":4,"depth":12,"refraction":0.5,"dispersion":0.1,"splay":1,
        "lightIntensity":0.8,"lightAngle":-45});
    assert_eq!(
        read(json!([all])).0,
        [
            "Glass=4 px",
            "Depth=12 px",
            "Refraction=50%",
            "Dispersion=10%",
            "Splay=100%",
            "Light=80%",
            "Light from=-45°"
        ]
    );
    let (rows, more) = read(json!([{"type":"glass","tint":"#fff"}]));
    assert!(rows.is_empty() && more.len() == 1, "{rows:?}, {more:?}");
}

#[test]
fn how_a_text_is_set_reads_in_words_and_copies_as_css() {
    let props = json!({"text":"1,204","fontId":"f","fontSize":14,"lineHeight":20,
        "fontFeatures":{"aalt":2,"liga":0,"tnum":1},"fontVariations":{"wdth":{"tokenId":"narrow"}},
        "textDecoration":{"line":"line-through","style":"wavy","color":"#ff000080","thickness":1.5,
            "skipInk":false}});
    let document = |props: Value| {
        fixture::document(json!({"projectId":"p","name":"Fixture","revision":1,
            "nodes":[{"id":"home","parentId":null,"sortKey":0,"kind":"page","props":{}},
                {"id":"t","parentId":"home","sortKey":0,"kind":"text","props":props}],
            "tokens":[{"id":"narrow","name":"Narrow","type":"number","value":85}],
            "styles":[],"assets":[],"fonts":[{"id":"f","family":"Lato","weight":400,"style":"normal"}]}))
    };
    let read = |props: Value| sheet(&document(props), "t", &default).unwrap();
    let shown = read(props.clone());
    assert_eq!(
        section(&shown, "Text")[5..],
        [
            "Features=aalt 2, liga off, tnum",
            "Axes=wdth Narrow",
            "Decoration=Line through",
            "Line style=Wavy",
            "Line color=#FF0000 50%",
            "Thickness=1.5 px",
            "Skip ink=Off"
        ]
    );
    let rows = &shown
        .sections
        .iter()
        .find(|s| s.title == "Text")
        .unwrap()
        .rows;
    let copied = |label: &str| {
        let value = rows.iter().find_map(|row| match row {
            Row::Value { label: own, value } if own == label => Some(value.copied()),
            _ => None,
        });
        value.unwrap().to_owned()
    };
    assert_eq!(copied("Features"), r#""aalt" 2, "liga" 0, "tnum" 1"#);
    assert_eq!(copied("Axes"), r#""wdth" 85"#);
    assert!(shown.more.is_empty());

    let mut other = props;
    other["textDecoration"] = json!("underline");
    let rows = section(&read(other.clone()), "Text");
    assert_eq!(rows.last().unwrap(), "Decoration=Underline");
    // What this version does not know is shown as it was written.
    other["textDecoration"] = json!({"line":"underline","glow":1});
    assert_eq!(read(other.clone()).more.len(), 1);

    // Along a path, with the rows that this has in a vector.
    other.as_object_mut().unwrap().remove("textDecoration");
    other["textPath"] = json!({"path":"M0 5q10-10 20 0","start":0.25,"viewBox":[20, 10]});
    let rows = section(&read(other), "Text");
    let along = ["Path=M0 5q10-10 20 0", "Path start=25%", "View box=20 × 10"];
    assert_eq!(rows[rows.len() - 3..], along);
}

#[test]
fn a_value_no_section_understands_stays_reachable() {
    let snapshot = json!({"projectId":"p","name":"x","revision":1,"nodes":[
        {"id":"odd","parentId":null,"sortKey":0,"kind":"rectangle",
         "props":{"width":{"min":1},"fill":"red","shadow":[{"blur":4}],"future":true}}]});
    let document = fixture::document(snapshot);
    let sheet = sheet(&document, "odd", &default).unwrap();
    assert!(sheet.sections.is_empty());
    let more = lines(&sheet.more);
    assert_eq!(more.len(), 4);
    assert!(more.contains(&"fill=red".to_owned()) && more.contains(&"future=true".to_owned()));
}

#[test]
fn text_shows_its_style_under_its_own_values() {
    let sheet = read("title");
    assert_eq!(
        section(&sheet, "Text"),
        [
            "=Hello",
            "Style=Heading",
            "Font=Lato",
            "Weight=700 italic",
            "Size=32 px",
            "Line height=40 px",
            "Alignment=Center",
            "Max lines=2"
        ]
    );
    assert!(sheet.more.is_empty());
    assert_eq!(section(&read("tint"), "Layout"), ["Fill=Sky 100%"]);
    assert_eq!(
        section(&read("photo"), "Image"),
        [
            "Format=PNG",
            "Asset=logo",
            "Fit=Cover",
            "Crop=0%, 25%, 100%, 50%"
        ]
    );
}

#[test]
fn a_virtual_child_shows_what_its_instances_change() {
    let sheet = read("one/ok/label");
    assert_eq!(
        (sheet.name.as_str(), sheet.kind.as_str()),
        ("Label", "Text")
    );
    // The outer instance wins for the text; the inner one still colors it.
    assert_eq!(section(&sheet, "Text")[0], "=Pay");
    assert_eq!(section(&sheet, "Layout"), ["Fill=#222222 100%"]);
    assert_eq!(
        section(&sheet, CHANGED),
        ["Content=Pay", "Fill=#222222 100%"]
    );
    assert_eq!(read("card").kind, "Component");
    assert!(sheet_is_missing("gone"));
}

const CHANGED: &str = "Changed from the component";

#[test]
fn an_instance_names_its_component_and_says_what_it_changes_in_words() {
    let sheet = read("one");
    let master = |id: &str, name: &str| {
        Some(Master {
            id: id.into(),
            name: name.into(),
        })
    };
    assert_eq!(
        (&*sheet.kind, sheet.master),
        ("Instance", master("card", "Card"))
    );
    // One changed text is one row, under the name of the text.
    assert_eq!(section(&read("one"), CHANGED), ["Label=Pay"]);
    let ok = read("ok");
    // The frame has no name, but the component has.
    assert_eq!(ok.master, master("button", "Button"));
    assert_eq!(
        section(&ok, CHANGED),
        ["[text] Label", "Content=OK", "Fill=#222222 100%"]
    );
    assert!(ok.more.is_empty(), "no IDs and no JSON: {:?}", ok.more);
    // Placed by another instance, which changes the same text: that is what the board draws.
    assert_eq!(
        section(&read("one/ok"), CHANGED),
        ["[text] Label", "Content=Pay", "Fill=#222222 100%"]
    );
    assert!(read("card").master.is_none());
}

#[test]
fn changes_without_words_and_nodes_without_names_stay_readable() {
    let node = |id: &str, parent: Option<&str>, kind: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props});
    let long = "A text that is much longer than its row";
    let snapshot = json!({"projectId":"p","name":"x","revision":1,"nodes":[
        node("home", None, "page", json!({})),
        node("item", Some("home"), "frame", json!({"component":{}})),
        node("item-lb", Some("item"), "text", json!({"text":"Daily"})),
        node("item-note", Some("item"), "text", json!({"name":"Note"})),
        node("use", Some("home"), "instance", json!({"componentId":"item","overrides":{
            "gone":{"visible":false,"states":{"hover":{"opacity":1}},"future":2},
            "item-lb":{"text":"Weekly"},"item-note":{"text":long}}})),
        node("lost", Some("home"), "instance", json!({"componentId":"nowhere"}))
    ]});
    let document = fixture::document(snapshot);
    let read = |id: &str| sheet(&document, id, &default).unwrap();
    let sheet = read("use");
    assert_eq!(
        sheet.master.as_ref().unwrap().name,
        "item",
        "its ID is all there is"
    );
    assert_eq!(
        section(&sheet, CHANGED),
        [
            "Text=Weekly",
            &format!("Note={long}"),
            // The component has no such node any more.
            "[] gone",
            "Visible=Off",
            "Future=2",
            "States=Changed"
        ]
    );
    let rows = &sheet.sections.last().unwrap().rows;
    let Row::Value { value, .. } = &rows[0] else {
        panic!("a value")
    };
    assert_eq!(value.note.as_deref(), Some("In the component: Daily"));
    let Row::Value { value, .. } = rows.last().unwrap() else {
        panic!("a value")
    };
    assert!(value.copied().contains("hover"), "the JSON can be copied");
    // A component that is gone is no link; its ID stays among the other properties.
    let lost = read("lost");
    assert!(lost.master.is_none());
    assert_eq!(lines(&lost.more), ["componentId=nowhere"]);
}

#[test]
fn a_text_that_was_emptied_is_said_in_a_word_and_copied_as_it_is() {
    let node = |id: &str, parent: Option<&str>, kind: &str, props: Value| json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props});
    let snapshot = json!({"projectId":"p","name":"x","revision":1,"nodes":[
        node("home", None, "page", json!({})),
        node("item", Some("home"), "frame", json!({"component":{}})),
        node("label", Some("item"), "text", json!({"name":"Label","text":"Daily"})),
        node("outer", Some("home"), "frame", json!({"component":{}})),
        node("use", Some("outer"), "instance", json!({"componentId":"item"})),
        node("top", Some("home"), "instance", json!({"componentId":"outer",
            "overrides":{"use/label":{"text":""},"used/label":{"text":"No"}}}))
    ]});
    let document = fixture::document(snapshot);
    // Only the instance around it changes anything here.
    let sheet = sheet(&document, "top/use", &default).unwrap();
    assert_eq!(section(&sheet, CHANGED), ["Label=Empty"]);
    let Row::Value { value, .. } = &sheet.sections.last().unwrap().rows[0] else {
        panic!("a value")
    };
    assert_eq!((value.copied(), &*value.spelled()), ("", "Empty"));
}

fn sheet_is_missing(id: &str) -> bool {
    sheet(&document(), id, &default).is_none()
}

#[test]
fn a_long_text_is_cut_but_can_be_copied_whole() {
    let long = "é".repeat(MAX_BLOCK + 5);
    let Row::Block { text, whole, .. } = Row::block(None, long.clone()) else {
        panic!("a block")
    };
    assert_eq!(text.chars().count(), MAX_BLOCK + 1);
    assert_eq!(whole.unwrap(), long);
}

fn node(id: &str, parent: Option<&str>, kind: &str, props: Value) -> Value {
    json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props})
}

#[test]
fn a_text_has_one_font_and_one_weight_and_they_are_the_drawn_ones() {
    let text = |id: &str, props: Value| node(id, Some("home"), "text", props);
    let document = fixture::document(json!({
        "nodes":[
            node("home", None, "page", json!({})),
            text("other", json!({"styleId":"h","fontFamily":"Inter","fontWeight":400})),
            text("family", json!({"styleId":"h","fontFamily":"Inter"})),
            text("weight", json!({"styleId":"h","fontWeight":400})),
            text("upright", json!({"styleId":"h","fontWeight":400,"fontStyle":"normal"})),
            text("heavy", json!({"fontId":"regular","fontWeight":700})),
            text("plain", json!({"styleId":"by-name","fontId":"regular"})),
        ],
        "styles":[
            {"id":"h","name":"Heading","kind":"text","value":{"fontId":"italic","fontSize":32}},
            {"id":"by-name","name":"By name","kind":"text","value":{"fontFamily":"Inter"}},
        ],
        "fonts":[
            {"id":"italic","family":"Lato","weight":700,"style":"italic"},
            {"id":"regular","family":"Lato","weight":400,"style":"normal"},
        ]
    }));
    let face = |id: &str| {
        let mut rows = section(&sheet(&document, id, &default).unwrap(), "Text");
        rows.retain(|row| row.starts_with("Font") || row.starts_with("Weight"));
        rows
    };
    assert_eq!(face("other"), ["Font=Inter", "Weight=400"]);
    assert_eq!(face("family"), ["Font=Inter"]);
    assert_eq!(face("weight"), ["Font=Lato", "Weight=400 italic"]);
    let upright = ["Font=Lato", "Weight=400", "Font style=Normal"];
    assert_eq!(face("upright"), upright);
    assert_eq!(face("heavy"), ["Font=Lato", "Weight=700"]);
    assert_eq!(face("plain"), ["Font=Lato", "Weight=400"]);
}

/// A component `m`, an instance `i` of it in the component `o`, and an instance `u` of that.
fn nested() -> Document {
    fixture::document(json!({
        "nodes":[
            node("home", None, "page", json!({})),
            node("m", Some("home"), "frame", json!({"component":{"name":"M"}})),
            node("box", Some("m"), "frame", json!({"layout":{"mode":"row"},
                "states":{"hover":{"opacity":0.8}}})),
            node("lb", Some("m"), "text", json!({"name":"Label","text":"Go"})),
            node("dot", Some("m"), "rectangle", json!({"name":"Dot"})),
            node("bar", Some("m"), "rectangle", json!({"name":"Bar","fill":"#111"})),
            node("o", Some("home"), "frame", json!({"component":{"name":"O"}})),
            node("i", Some("o"), "instance", json!({"componentId":"m","overrides":{
                "box":{"layout":{"gap":8}},"lb":{"text":"OK"}}})),
            node("u", Some("home"), "instance", json!({"componentId":"o","overrides":{
                "i/box":{"layout":{"padding":4},"states":{"focus":{"fill":"#fff"}}},
                "i/lb":{"text":"Pay"}}})),
            node("v", Some("home"), "instance", json!({"componentId":"m","overrides":{
                "dot":{"styleId":"sky"},"bar":{"styleId":"sky"}}})),
        ],
        "styles":[{"id":"sky","name":"Sky","kind":"fill","value":"#88bbff"}]
    }))
}

#[test]
fn nested_instances_change_a_node_together_as_expansion_does() {
    let document = nested();
    let sheet = sheet(&document, "u/i/box", &default).unwrap();
    assert_eq!(
        section(&sheet, "Layout"),
        ["Direction=Row", "Gap=8 px", "Padding=4 px"]
    );
    assert_eq!(
        section(&sheet, CHANGED),
        ["Gap=8 px", "Padding=4 px", "States=Changed"]
    );
    // The component's own state is still there beside the new one.
    let states = lines(&sheet.more).concat();
    assert!(
        states.contains("hover") && states.contains("focus"),
        "{states}"
    );
}

/// One with a line of its own has nothing of the component's look.
#[test]
fn nested_instances_change_the_look_of_a_line_as_expansion_does() {
    let over = |look: Value| json!({"textDecoration":look});
    let wavy = json!({"line":"underline","style":"wavy","thickness":4});
    let shown = |inner: Value, outer: Value| {
        let document = fixture::document(json!({"nodes":[
            node("home", None, "page", json!({})),
            node("m", Some("home"), "frame", json!({"component":{"name":"M"}})),
            node("t", Some("m"), "text", json!({"text":"Go","textDecoration":wavy})),
            node("o", Some("home"), "frame", json!({"component":{"name":"O"}})),
            node("i", Some("o"), "instance",
                json!({"componentId":"m","overrides":{"t":over(inner)}})),
            node("u", Some("home"), "instance",
                json!({"componentId":"o","overrides":{"i/t":over(outer)}})),
        ]}));
        let sheet = sheet(&document, "u/i/t", &default).unwrap();
        let rows = section(&sheet, "Text").into_iter();
        let of_line = ["Decoration", "Line ", "Thickness"];
        rows.filter(|row| of_line.iter().any(|key| row.starts_with(key)))
            .collect::<Vec<_>>()
    };
    let red = json!({"color":"#ff0000"});
    let plain = ["Decoration=Underline", "Line color=#FF0000 100%"];
    assert_eq!(shown(json!("underline"), red.clone()), plain);
    let own = json!({"line":"line-through","color":"#ff0000"});
    let through = ["Decoration=Line through", "Line color=#FF0000 100%"];
    assert_eq!(shown(json!({"thickness":1}), own), through);
    let thin = [
        "Decoration=Underline",
        "Line style=Wavy",
        "Line color=#FF0000 100%",
        "Thickness=1 px",
    ];
    assert_eq!(shown(json!({"thickness":1}), red), thin);
}

#[test]
fn a_changed_text_names_the_one_its_component_shows() {
    let document = nested();
    let before = |id: &str| {
        let sheet = sheet(&document, id, &default).unwrap();
        let rows = sheet.sections.into_iter().flat_map(|section| section.rows);
        let mut notes = rows.filter_map(|row| match row {
            Row::Value { value, .. } if value.text == "Pay" => value.note,
            _ => None,
        });
        notes.next_back()
    };
    // `o` holds an instance that already says something else than its own component.
    assert_eq!(before("u").as_deref(), Some("In the component: OK"));
    assert_eq!(before("u/i").as_deref(), Some("In the component: Go"));
}

#[test]
fn a_fill_style_from_an_instance_reads_as_the_fill_where_it_is_drawn() {
    let sheet = sheet(&nested(), "v", &default).unwrap();
    assert_eq!(
        section(&sheet, CHANGED),
        [
            // Its own fill stays in front of any style.
            "[rectangle] Bar",
            "StyleId=sky",
            "[rectangle] Dot",
            "Fill=Sky 100%",
        ]
    );
}

/// Each fill of a list has its number, and what blends says how.
#[test]
fn a_list_of_fills_and_blend_modes_have_rows() {
    let stops = json!([[0, "#fff"], [1, "#000"]]);
    let of = |props: Value| {
        let document = fixture::document(json!({"nodes":[node("n", None, "rectangle", props)]}));
        section(&sheet(&document, "n", &default).unwrap(), "Layout")
    };
    let fills = json!(["#336699", {"type":"solid","color":"#ff0000","opacity":0.25,"blendMode":"color-burn"},
        {"type":"linear","stops":stops,"opacity":0.5}]);
    let shadow = json!([{"color":"#000","blendMode":"multiply","showBehind":true}]);
    assert_eq!(
        of(json!({"blendMode":"soft-light","fill":fills,"shadow":shadow})),
        [
            "Blend mode=Soft light",
            "Fill 1=#336699 100%",
            "Fill 2=#FF0000 25%",
            "Blend mode=Color burn",
            "Fill 3=Linear gradient 50%",
            "Shadow=#000000 100%",
            "Show behind=On",
            "Blend mode=Multiply"
        ]
    );
    assert_eq!(of(json!({"fill":[]})), ["Fill=None -"]);
    assert_eq!(
        of(json!({"fill":{"type":"solid","color":"#ff0000","opacity":0.5}})),
        ["Fill=#FF0000 50%"]
    );
}

#[test]
fn the_sliders_of_an_image_that_are_moved_have_rows() {
    let props = json!({"assetId":"photo","adjust":{"shadows":0.4,"tint":0,"exposure":-1}});
    let document = fixture::document(json!({"nodes":[node("n", None, "image", props)]}));
    let rows = section(&sheet(&document, "n", &default).unwrap(), "Image");
    assert_eq!(rows, ["Asset=photo", "Exposure=-100%", "Shadows=40%"]);
}

/// What a layer is seen through, and what of it others are.
#[test]
fn masks_have_rows() {
    let of = |props: Value| {
        let document = fixture::document(json!({"nodes":[node("n", None, "text", props)]}));
        section(&sheet(&document, "n", &default).unwrap(), "Layout")
    };
    let fade = json!({"type":"linear","stops":[[0, "#000"], [1, "#0000"]]});
    assert_eq!(
        of(json!({"mask":fade,"isMask":true})),
        ["Mask=Linear gradient -", "Masks siblings=By alpha"]
    );
    assert_eq!(
        of(json!({"mask":"none","isMask":"luminance"})),
        ["Mask=None -", "Masks siblings=By luminance"]
    );
    assert_eq!(of(json!({"isMask":false})), ["Masks siblings=Off"]);
}

/// How a layer is turned, and the way from one of its copies to the next.
#[test]
fn turns_and_repeats_have_rows() {
    let of = |props: Value| {
        let document = fixture::document(json!({"nodes":[node("n", None, "group", props)]}));
        section(&sheet(&document, "n", &default).unwrap(), "Layout")
    };
    let linear = json!({"type":"linear","count":5,"offset":[24, -4.5]});
    assert_eq!(
        of(json!({"rotate":-12.5,"flip":"x","repeat":linear})),
        [
            "Rotation=-12.5°",
            "Flip=Horizontal",
            "Repeat=5 times, linear",
            "Step=24, -4.5 px"
        ]
    );
    // Some write every number with a point.
    let radial = json!({"type":"radial","count":3.0,"center":[0.5, 2],"angle":15});
    assert_eq!(
        of(json!({"flip":"xy","repeat":radial})),
        [
            "Flip=Both ways",
            "Repeat=3 times, radial",
            "Around=50%, 200%",
            "Step=15°"
        ]
    );
    assert_eq!(
        of(json!({"flip":"none","repeat":"none"})),
        ["Flip=None", "Repeat=None"]
    );
}

#[test]
fn a_part_the_app_does_not_know_keeps_its_property_in_sight() {
    let stops = json!([[0, "#fff"], [1, "#000"]]);
    let known = json!({"color":"#000","width":2});
    let with = |mut value: Value, key: &str, part: Value| {
        value[key] = part;
        value
    };
    for (key, value) in [
        ("stroke", with(known.clone(), "taper", json!([0, 1]))),
        ("stroke", with(known.clone(), "width", json!("thin"))),
        ("stroke", with(known.clone(), "align", json!(1))),
        ("stroke", with(known.clone(), "dash", json!("dotted"))),
        ("stroke", json!([known, {"color":"#111","join":"miter"}])),
        ("shadow", json!([{"color":"#000","y":4,"mode":"glow"}])),
        ("shadow", json!([{"color":"#000","showBehind":"yes"}])),
        (
            "fill",
            json!(["#fff", {"type":"solid","color":"#000","tint":1}]),
        ),
        (
            "fill",
            json!(["#fff", {"type":"solid","color":"#000","blendMode":1}]),
        ),
        (
            "animations",
            json!([{"name":"a","duration":9,"rate":2,"keyframes":[{"opacity":0}]}]),
        ),
        (
            "animations",
            json!([{"name":"a","duration":9,"keyframes":[{"skew":1}]}]),
        ),
        ("fill", json!({"type":"conic","from":45,"stops":stops})),
        (
            "fill",
            json!({"type":"linear","angle":"left","stops":stops}),
        ),
        (
            "fill",
            json!({"type":"radial","center":[0.5],"stops":stops}),
        ),
        (
            "fill",
            json!({"type":"linear","stops":[[0,"#fff","hint"],[1,"#000"]]}),
        ),
    ] {
        let props = json!({ key: value });
        let document = fixture::document(json!({"nodes":[node("n", None, "rectangle", props)]}));
        let sheet = sheet(&document, "n", &default).unwrap();
        assert!(sheet.sections.is_empty(), "{value}: {:?}", sheet.sections);
        let Some(Row::Block { label, text, .. }) = sheet.more.first() else {
            panic!("{value}: {:?}", sheet.more)
        };
        assert_eq!(label.as_deref(), Some(key));
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), value);
    }
}

#[test]
fn a_gradient_that_refers_to_its_own_style_is_named_and_not_followed() {
    let gradient =
        |style: &str| json!({"type":"linear","stops":[[0,{"styleId":style}],[1,"#000"]]});
    let document = fixture::document(json!({
        "nodes":[
            node("one", None, "frame", json!({"fill":{"styleId":"a"}})),
            node("two", None, "frame", json!({"styleId":"b"})),
            node("bare", None, "frame", json!({"fill":gradient("a")})),
        ],
        "styles":[
            {"id":"a","name":"Itself","kind":"fill","value":gradient("a")},
            {"id":"b","name":"Each other","kind":"fill","value":gradient("c")},
            {"id":"c","name":"The other","kind":"fill","value":gradient("b")},
        ]
    }));
    let read = |id: &str| sheet(&document, id, &default).unwrap();
    assert_eq!(section(&read("one"), "Layout"), ["Fill=Itself -"]);
    assert_eq!(section(&read("two"), "Layout"), ["Fill=Each other -"]);
    assert!(lines(&read("bare").more)[0].starts_with("fill="));
}

#[test]
fn a_rounded_number_copies_the_authored_one() {
    let props = json!({"x":33.3333,"y":16,"opacity":0.33333,"radius":[8,0.125],
        "cornerSmoothing":0.6,"crop":{"x":0.12345,"y":0,"width":0.5,"height":1},"assetId":"logo"});
    let document = fixture::document(json!({
        "nodes":[node("n", None, "image", props)],
        "tokens":[{"id":"t","name":"Third","type":"number","value":0.3333}]
    }));
    let sheet = sheet(&document, "n", &default).unwrap();
    let rows = sheet.sections.iter().flat_map(|section| &section.rows);
    let shown: Vec<_> = rows
        .filter_map(|row| match row {
            Row::Value { label, value } => Some((&**label, &*value.text, value.copied())),
            _ => None,
        })
        .collect();
    for row in [
        ("Position", "33.33, 16 px", "33.3333, 16 px"),
        ("Opacity", "33.33%", "33.333%"),
        ("Corner radius", "8, 0.13 px", "8, 0.125 px"),
        ("Corner smoothing", "60%", "60%"),
        ("Crop", "12.35%, 0%, 50%, 100%", "12.345%, 0%, 50%, 100%"),
    ] {
        assert!(shown.contains(&row), "{row:?} in {shown:?}");
    }
    let values = Values {
        registry: document.registry(),
        theme: "default",
    };
    let token = values.number(&json!({"tokenId":"t"}), " px").unwrap();
    assert_eq!((&*token.text, token.copied()), ("Third", "0.3333 px"));
    let gradient = json!({"type":"radial","radius":10.125,"stops":[[0.33333,"#fff"],[1,"#000"]]});
    assert_eq!(
        values.paint(&gradient).unwrap().shown.copied(),
        "Radial gradient 10.125 px: 33.333% #FFFFFF, 100% #000000"
    );
}

/// A page of icons and one that uses them: `search` is a component, and so is a button with an
/// instance of it. `own` is on the vector `icon`.
fn with_icon(own: Value) -> Document {
    let snapshot = json!({"projectId":"p","name":"x","revision":1,
    "tokens":[{"id":"accent","name":"Accent","type":"color","value":"#2563eb"}],
    "styles":[{"id":"sky","name":"Sky","kind":"fill","value":"#88bbff"}],
    "nodes":[
        node("library", None, "page", json!({})),
        node("icons", Some("library"), "frame", json!({})),
        node("search", Some("icons"), "vector", json!({"component":{"name":"Search"},
            "path":"M0 0h24","stroke":{"color":"#111","width":2}})),
        node("button", Some("library"), "frame", json!({"component":{"name":"Button"}})),
        node("ic", Some("button"), "instance", json!({"name":"Icon","componentId":"search",
            "width":20,"stroke":{"color":"#fff","cap":"butt"},
            "states":{"hover":{"opacity":0.5,"stroke":{"color":"#eee"}}}})),
        node("home", None, "page", json!({})),
        node("screen", Some("home"), "frame", json!({})),
        node("icon", Some("screen"), "vector", own),
        node("use", Some("screen"), "instance", json!({"componentId":"search","width":16,
            "height":16,"fill":"none","stroke":{"color":{"tokenId":"accent"},"width":1.5},
            "states":{"hover":{"stroke":{"width":3}}}})),
        node("form", Some("home"), "frame", json!({"component":{"name":"Form"}})),
        node("send", Some("form"), "instance", json!({"componentId":"button",
            "overrides":{"ic":{"stroke":{"width":3}}}})),
        node("top", Some("screen"), "instance", json!({"componentId":"form","overrides":{
            "send/ic":{"stroke":{"color":{"tokenId":"accent"}},
                "states":{"hover":{"opacity":1}}}}})),
    ]});
    fixture::document(snapshot)
}

/// What an author may write under a key of a vector.
fn authored(key: &str) -> Value {
    match key {
        "component" => json!({"name":"Star"}),
        "slotId" => json!("body"),
        "visible" => json!(false),
        "name" => json!("Star icon"),
        "styleId" => json!("sky"),
        "x" | "y" => json!(4),
        "width" | "height" => json!(20),
        "minWidth" | "minHeight" => json!(10),
        "maxWidth" | "maxHeight" => json!(40),
        "responsive" => json!([{"maxWidth":400,"props":{"width":16}}]),
        "fill" => json!("none"),
        "opacity" => json!(0.5),
        "effects" => json!([{"type":"blur","radius":6}]),
        "blendMode" => json!("multiply"),
        "mask" => json!("#00000080"),
        "isMask" => json!("luminance"),
        "rotate" => json!(-30),
        "flip" => json!("xy"),
        "stroke" => json!({"color":{"tokenId":"accent"},"width":1.5,"cap":"butt","join":"bevel",
            "dash":[2, 1]}),
        "shadow" => json!([{"y":2,"blur":4,"color":"#000"}]),
        "path" => json!([{"d":"M0 0h5"}, {"d":"M0 5h5","fill":"#f00","opacity":0.4}]),
        "viewBox" => json!([0, -960, 960, 960]),
        "fillRule" => json!("evenodd"),
        "exportSettings" => json!([{"format":"svg"}]),
        "links" => json!([{"to":"screen"}]),
        "animations" => json!([{"name":"fade-in","duration":300,
            "keyframes":[{"opacity":0},{"opacity":1}]}]),
        "states" => json!({"hover":{"stroke":{"color":"#000"}}}),
        other => panic!("say where the inspector shows {other}"),
    }
}

/// Every line of a sheet, with the part it stands in.
fn places(sheet: &Sheet) -> Vec<(&'static str, String)> {
    let mut places = vec![("name", sheet.name.clone())];
    for section in &sheet.sections {
        let lines = lines(&section.rows).into_iter();
        places.extend(lines.map(|line| (section.title, line)));
    }
    let motions = sheet.motions.iter();
    places.extend(motions.map(|motion| ("motions", motion.name.text.clone())));
    places.extend(lines(&sheet.more).into_iter().map(|line| ("more", line)));
    places
}

#[test]
fn every_key_of_a_vector_stands_in_one_place() {
    let allowed = fagent_storage::allowed_props(&fagent_storage::NodeKind::Vector);
    let of = |keys: &[&str]| {
        let props = keys.iter().map(|key| (key.to_string(), authored(key)));
        let document = with_icon(props.collect());
        places(&sheet(&document, "icon", &default).unwrap())
    };
    let but = |keys: &[&'static str], left_out: &str| -> Vec<_> {
        let keys = keys.iter().copied();
        keys.filter(|key| *key != left_out).collect()
    };
    // A fill style is the fill where there is no other, so one of the two is left out.
    for left_out in ["styleId", "fill"] {
        let keys = but(&allowed, left_out);
        let all = of(&keys);
        for key in &keys {
            // Each on its own as well: `x` and `y` share a row.
            for (with, without) in [(&all, of(&but(&keys, key))), (&of(&[key]), of(&[]))] {
                let mut parts: Vec<_> = with.iter().filter(|at| !without.contains(at)).collect();
                assert!(!parts.is_empty(), "{key} is missing");
                parts.dedup_by_key(|at| at.0);
                assert_eq!(parts.len(), 1, "{key} is listed twice: {parts:?}");
            }
        }
        let mut lines = all.clone();
        lines.sort();
        lines.dedup();
        assert_eq!(lines.len(), all.len(), "{all:?}");
    }
    let all = of(&allowed);
    let part = |part: &str| -> Vec<_> {
        let lines = all.iter().filter(|line| line.0 == part);
        lines.map(|(_, line)| &**line).collect()
    };
    let layout = part("Layout");
    let shadow = ["Shadow=#000000 100%", "Offset=0, 2 px", "Blur=4 px"];
    assert!(layout.contains(&"Fill=None -") && layout.contains(&"Layer blur=6 px"));
    assert!(
        shadow.iter().all(|line| layout.contains(line)),
        "{layout:?}"
    );
    assert_eq!(
        part("Vector"),
        [
            "View box=960 × 960 at 0, -960",
            "Fill rule=Even-odd",
            "Stroke=Accent 100%",
            "Width=1.5",
            "Cap=Butt",
            "Join=Bevel",
            "Dash=2, 1",
            // One row for each entry.
            "Path 1=M0 0h5 -",
            "Path 2=#FF0000 40%"
        ]
    );
    let more = part("more").into_iter();
    let more: Vec<_> = more.map(|line| line.split('=').next().unwrap()).collect();
    // As on every other node.
    assert_eq!(
        more,
        [
            "component",
            "exportSettings",
            "links",
            "responsive",
            "slotId",
            "states",
            "styleId"
        ]
    );
}

#[test]
fn a_long_path_shows_its_start_and_its_length() {
    let data = long_path();
    for list in [false, true] {
        let path = match list {
            false => json!(data),
            true => json!([{"d":data}, {"d":"M0 0h5"}]),
        };
        let sheet = sheet(&with_icon(json!({"path":path})), "icon", &default).unwrap();
        let (shown, whole) = match &sheet.sections[0].rows[0] {
            Row::Block {
                aside: Some(aside),
                text,
                whole: Some(whole),
                ..
            } => (format!("{text} {aside}"), whole),
            Row::Entry { paint, data, .. } => (paint.shown.note.clone().unwrap(), data),
            other => panic!("{other:?}"),
        };
        assert!(shown.contains("16384 characters") && shown.len() < 250);
        assert_eq!(*whole, data);
        assert!(sheet.more.is_empty());
    }
}

#[test]
fn an_icon_is_a_component_and_an_instance_of_it_has_its_words() {
    let document = with_icon(json!({"path":"M0 0h5"}));
    let read = |id: &str| sheet(&document, id, &default).unwrap();
    assert_eq!(read("search").kind, "Component");
    assert_eq!(read("icon").kind, "Vector");
    let search = Some(Master {
        id: "search".into(),
        name: "Search".into(),
    });
    let placed = read("use");
    assert_eq!((&*placed.kind, &placed.master), ("Instance", &search));
    assert_eq!(
        section(&placed, "Layout"),
        ["Width=16 px", "Height=16 px", "Fill=None -"]
    );
    // In view box units, as on the icon.
    assert_eq!(
        section(&placed, "Vector"),
        ["Stroke=Accent 100%", "Width=1.5"]
    );
    assert_eq!(placed.sections.len(), 2);
    let more: Vec<_> = lines(&placed.more);
    assert!(matches!(&more[..], [states] if states.starts_with("states=")));

    // Changed from outside the button, and from outside the form around that.
    assert_eq!(
        section(&read("send"), CHANGED),
        ["[instance] Icon", "Stroke width=3"]
    );
    let top = section(&read("top"), CHANGED);
    assert_eq!(top[1..], ["Stroke=Accent 100%", "States=Changed"]);
    let nested = read("top/send/ic");
    assert_eq!(nested.master, search);
    assert_eq!(
        section(&nested, "Vector"),
        ["Stroke=Accent 100%", "Width=3", "Cap=Butt"]
    );
    assert_eq!(
        section(&nested, CHANGED),
        ["Stroke=Accent 100%", "Width=3", "States=Changed"]
    );
    // Its own states under those from outside, as the board draws them.
    let states = lines(&nested.more).concat();
    assert!(
        states.contains("\"opacity\": 1") && states.contains("#eee"),
        "{states}"
    );
}

/// A list of strokes takes no part of a stroke in: with one of them in the middle it matters what
/// is merged first.
#[test]
fn changes_of_several_instances_are_merged_in_the_order_of_expansion() {
    let instance = |id: &str, parent: &str, of: &str, target: &str, stroke: Value| {
        let props = json!({"componentId":of,"overrides":{target:{"stroke":stroke}}});
        node(id, Some(parent), "instance", props)
    };
    let list = json!([{"color":"#f00","width":1}, {"color":"#0f0","width":3}]);
    let snapshot = json!({"schemaVersion":1,"projectId":"p","slug":"p","name":"x","revision":1,
    "tokens":[],"styles":[],"assets":[],"fonts":[],
    "retention":{"oldestCommitRevision":1,"idempotencyPolicy":"retained"},
    "nodes":[
        node("home", None, "page", json!({})),
        node("row", Some("home"), "frame", json!({"component":{"name":"Row"},"width":80,"height":8})),
        node("bar", Some("row"), "rectangle", json!({"width":40,"height":4,
            "stroke":{"color":"#111","width":2}})),
        node("mid", Some("home"), "frame", json!({"component":{"name":"Mid"},"width":80,"height":8})),
        instance("r", "mid", "row", "bar", json!({"color":"#222"})),
        node("wide", Some("home"), "frame", json!({"component":{"name":"Wide"},"width":80,"height":8})),
        instance("m", "wide", "mid", "r/bar", list.clone()),
        node("screen", Some("home"), "frame", json!({"width":80,"height":40})),
        instance("top", "screen", "wide", "m/r/bar", json!({"width":5})),
        node("other", Some("home"), "frame", json!({"component":{"name":"Other"},"width":80,"height":8})),
        instance("o", "other", "row", "bar", list),
        instance("two", "screen", "other", "o/bar", json!({"width":5})),
    ]});
    let drawn: fagent_storage::Snapshot = serde_json::from_value(snapshot.clone()).unwrap();
    let drawn = fagent_storage::resolved_expanded_nodes(&drawn, "default").unwrap();
    let document = fixture::document(snapshot);
    let read = |id: &str| sheet(&document, id, &default).unwrap();
    for (id, color, hex) in [
        ("top/m/r/bar", "#222", "#222222"),
        ("two/o/bar", "#111", "#111111"),
    ] {
        let bar = drawn.iter().find(|node| node.id == id).unwrap();
        assert_eq!(
            bar.props["stroke"],
            json!({"color":color,"width":5}),
            "{id}"
        );
        let shown = section(&read(id), "Layout");
        assert_eq!(
            shown[2..],
            [format!("Stroke={hex} 100%"), "Width=5 px".into()],
            "{id}"
        );
        assert!(read(id).more.is_empty(), "{id}");
    }
    // The same for what is changed inside of an instance.
    assert_eq!(
        section(&read("top/m/r"), CHANGED),
        ["[rectangle] Rectangle", "Stroke=#222222 100%", "Width=5 px"]
    );
}
