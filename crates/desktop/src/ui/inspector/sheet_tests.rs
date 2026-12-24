use super::*;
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
    Document::parse(&snapshot.to_string()).unwrap()
}

fn read(id: &str) -> Sheet {
    sheet(&document(), id, "default").unwrap()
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
    let document = Document::parse(&snapshot.to_string()).unwrap();
    let sheet = sheet(&document, "odd", "default").unwrap();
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
        section(&sheet, "Instance overrides"),
        ["fill=#222", "text=Pay"]
    );
    assert_eq!(read("one").kind, "Instance of Card");
    assert_eq!(read("card").kind, "Component");
    assert!(sheet_is_missing("gone"));
}

fn sheet_is_missing(id: &str) -> bool {
    sheet(&document(), id, "default").is_none()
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
