//! The rows of what sets a text beyond its font: OpenType features, axes, and a decoration with a
//! look of its own.
use super::{
    reader::on_off,
    sheet::Row,
    value::{only, words, Shown, Values},
};
use serde_json::Value;

/// `liga off, tnum`; what a click copies is CSS.
pub fn features(values: Values<'_>, tags: &Value) -> Option<Shown> {
    listed(values, tags, |tag, value| match value {
        "0" => format!("{tag} off"),
        "1" => tag.to_owned(),
        other => format!("{tag} {other}"),
    })
}

/// `wdth 85`.
pub fn axes(values: Values<'_>, tags: &Value) -> Option<Shown> {
    listed(values, tags, |tag, value| format!("{tag} {value}"))
}

fn listed(values: Values<'_>, tags: &Value, say: impl Fn(&str, &str) -> String) -> Option<Shown> {
    let tags = tags.as_object().filter(|tags| !tags.is_empty())?;
    let (mut said, mut css, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for (tag, value) in tags {
        let shown = values.exact(value)?;
        said.push(say(tag, &shown.text));
        css.push(format!("\"{tag}\" {}", shown.copied()));
        notes.extend(shown.note);
    }
    Some(Shown {
        text: said.join(", "),
        value: Some(css.join(", ")),
        note: (!notes.is_empty()).then(|| notes.join("\n")),
    })
}

/// A line alone, or one row for each key.
pub fn decoration(values: Values<'_>, value: &Value) -> Option<Vec<Row>> {
    let line = |line: &Value| Some(Row::value("Decoration", words(line.as_str()?)));
    let Some(look) = value.as_object() else {
        return Some(vec![line(value)?]);
    };
    only(
        look,
        &["line", "style", "thickness", "offset", "color", "skipInk"],
    )?;
    let mut rows = vec![line(look.get("line")?)?];
    if let Some(style) = look.get("style") {
        rows.push(Row::value("Line style", words(style.as_str()?)));
    }
    if let Some(color) = look.get("color") {
        let paint = values.paint(color)?;
        rows.push(Row::Paint {
            label: "Line color".into(),
            paint,
        });
    }
    for (key, label) in [("thickness", "Thickness"), ("offset", "Offset")] {
        if let Some(value) = look.get(key) {
            rows.push(Row::value(label, values.number(value, " px")?));
        }
    }
    if let Some(skip) = look.get("skipInk") {
        rows.push(Row::value("Skip ink", on_off(skip)?));
    }
    Some(rows)
}
