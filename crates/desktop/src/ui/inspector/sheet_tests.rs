use super::*;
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
                "stroke":[{"color":"#000","width":2,"align":"outside","dash":[4,2]},{"color":"#fff"}],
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
        Row::Paint { label, paint } => {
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
            "Dash=4, 2 px",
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

#[test]
fn a_part_the_app_does_not_know_keeps_its_property_in_sight() {
    let stops = json!([[0, "#fff"], [1, "#000"]]);
    let known = json!({"color":"#000","width":2});
    let with = |mut value: Value, key: &str, part: Value| {
        value[key] = part;
        value
    };
    for (key, value) in [
        ("stroke", with(known.clone(), "cap", json!("round"))),
        ("stroke", with(known.clone(), "width", json!("thin"))),
        ("stroke", with(known.clone(), "align", json!(1))),
        ("stroke", with(known.clone(), "dash", json!("dotted"))),
        ("stroke", json!([known, {"color":"#111","join":"miter"}])),
        ("shadow", json!([{"color":"#000","y":4,"mode":"glow"}])),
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
        "crop":{"x":0.12345,"y":0,"width":0.5,"height":1},"assetId":"logo"});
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
