//! What only a vector has: its view box, how its path is filled and stroked, and the path.
//! Lengths are in view box units, so they are said without a unit and are not rounded.
use super::{
    reader::numbered,
    sheet::Row,
    value::{only, words, Paint, Rgba, Shown, Swatch, Values},
};
use serde_json::Value;

/// The characters of path data a block shows, as in the web viewer; a path may have 16 KiB.
const START: usize = 200;
/// Those that stand for an entry without a paint of its own.
const SHORT: usize = 14;
const UNITS: &str = "In view box units";

/// `24 × 24`, or `960 × 960 at 0, -960` where it does not start at zero.
pub fn view_box(value: &Value) -> Option<Shown> {
    let sides: Option<Vec<f64>> = value.as_array()?.iter().map(Value::as_f64).collect();
    let text = match sides?[..] {
        [width, height] | [0.0, 0.0, width, height] => format!("{width} × {height}"),
        [x, y, width, height] => format!("{width} × {height} at {x}, {y}"),
        _ => return None,
    };
    Some(text.into())
}

pub fn fill_rule(value: &Value) -> Option<Shown> {
    match value.as_str()? {
        "nonzero" => Some("Non-zero".into()),
        "evenodd" => Some("Even-odd".into()),
        _ => None,
    }
}

/// A stroke, or the part of one that an entry or an instance changes.
struct Stroke {
    color: Option<Paint>,
    /// The rest of it by its keys, in the words of the design: `butt`.
    details: Vec<(&'static str, Shown)>,
}

impl Stroke {
    /// `None` when it says something this has no words for, or nothing.
    fn read(values: Values<'_>, value: &Value) -> Option<Self> {
        let stroke = value.as_object().filter(|stroke| !stroke.is_empty())?;
        let mut read = Self {
            color: None,
            details: Vec::new(),
        };
        for (key, value) in stroke {
            let (key, shown) = match key.as_str() {
                "color" => {
                    read.color = Some(values.paint(value)?);
                    continue;
                }
                "width" => ("width", units(values.exact(value)?)),
                "cap" => ("cap", value.as_str()?.into()),
                "join" => ("join", value.as_str()?.into()),
                "miterLimit" => ("miter limit", values.exact(value)?),
                "dash" => ("dash", dash(values, value)?),
                "dashOffset" => ("dash offset", units(values.exact(value)?)),
                "taper" => ("taper", taper(values, value)?),
                _ => return None,
            };
            read.details.push((key, shown));
        }
        let order = [
            "width",
            "taper",
            "cap",
            "join",
            "miter limit",
            "dash",
            "dash offset",
        ];
        read.details
            .sort_by_key(|(key, _)| order.iter().position(|at| at == key));
        Some(read)
    }

    /// All of it in one line.
    fn spelled(&self) -> String {
        let color = self.color.iter().map(|paint| paint.shown.spelled());
        let details = self.details.iter();
        let details = details.map(|(key, value)| format!("{key} {}", value.spelled()));
        color.chain(details).collect::<Vec<_>>().join(", ")
    }
}

/// The rows of a stroke, or of the part of one that an instance changes.
pub fn stroke(values: Values<'_>, value: &Value) -> Option<Vec<Row>> {
    let Stroke { color, details } = Stroke::read(values, value)?;
    let has_color = color.is_some();
    let color = color.map(|paint| Row::Paint {
        label: "Stroke".into(),
        paint,
    });
    let details = details.into_iter().map(|(key, value)| {
        let label = match has_color {
            true => words(key),
            // Nothing above it says what it is about.
            false => format!("Stroke {key}"),
        };
        let value = match key {
            // They may be the name of a token, and less than 0.
            "width" | "dash offset" => value,
            _ => Shown {
                text: words(&value.text),
                ..value
            },
        };
        Row::value(&label, value)
    });
    Some(color.into_iter().chain(details).collect())
}

/// `100% to 25%`, of the width at both ends.
fn taper(values: Values<'_>, value: &Value) -> Option<Shown> {
    let [start, end] = &value.as_array()?[..] else {
        return None;
    };
    let [start, end] = [values.percent(start)?, values.percent(end)?];
    Some(format!("{} to {}", start.text, end.text).into())
}

/// An empty one makes a dashed stroke solid, so it is said.
fn dash(values: Values<'_>, value: &Value) -> Option<Shown> {
    if value.is_null() {
        return Some("solid".into());
    }
    let lengths: Option<Vec<_>> = value.as_array()?.iter().map(|v| values.exact(v)).collect();
    match &lengths?[..] {
        [] => Some("solid".into()),
        lengths => Some(units(Shown::list(lengths, ""))),
    }
}

/// A length without a name says in its note what it counts.
fn units(length: Shown) -> Shown {
    Shown {
        note: length.note.or(Some(UNITS.into())),
        ..length
    }
}

/// The path as a block, or a row for each entry of a list.
pub fn path(values: Values<'_>, value: &Value) -> Option<Vec<Row>> {
    if let Some(data) = value.as_str() {
        return Some(vec![Row::Block {
            label: Some("Path".into()),
            aside: Some(length(data)),
            text: start(data, START),
            whole: Some(data.to_owned()),
        }]);
    }
    let entries = value.as_array().filter(|entries| !entries.is_empty())?;
    let row = |(index, value)| entry(values, value, numbered("Path", index, entries.len()));
    entries.iter().enumerate().map(row).collect()
}

/// The path under a text, with the share of it that is left free, and its view box.
pub fn text_path(values: Values<'_>, value: &Value) -> Option<Vec<Row>> {
    let along = value.as_object()?;
    only(along, &["path", "viewBox", "start"])?;
    let mut rows = path(values, along.get("path").filter(|path| path.is_string())?)?;
    if let Some(value) = along.get("start") {
        rows.push(Row::value("Path start", values.percent(value)?));
    }
    if let Some(value) = along.get("viewBox") {
        rows.push(Row::value("View box", view_box(value)?));
    }
    Some(rows)
}

/// An entry with its own paint and opacity in its row, and all it says in the note. `None` when
/// it says something this has no words for.
fn entry(values: Values<'_>, value: &Value, label: String) -> Option<Row> {
    const KEYS: [&str; 6] = ["d", "fill", "stroke", "fillRule", "opacity", "op"];
    let entry = value.as_object()?;
    if entry.keys().any(|key| !KEYS.contains(&key.as_str())) {
        return None;
    }
    let data = entry.get("d")?.as_str()?;
    let (mut paints, mut absent, mut note) = (Vec::new(), Vec::new(), Vec::new());
    let (mut fill, mut stroke) = (None, None);
    match entry.get("fill") {
        Some(value) if value == "none" => absent.push("no fill"),
        Some(value) => {
            let paint = values.paint(value)?;
            note.push(format!("Fill: {}", paint.shown.spelled()));
            paints.push(name(&paint));
            fill = solid(&paint);
        }
        None => {}
    }
    match entry.get("stroke") {
        Some(value) if value == "none" => absent.push("no stroke"),
        Some(value) => {
            let own = Stroke::read(values, value)?;
            note.push(format!("Stroke: {}", own.spelled()));
            paints.push(match &own.color {
                Some(paint) => name(paint),
                None => format!("Stroke {}", own.spelled()),
            });
            stroke = own.color.as_ref().and_then(solid);
        }
        None => {}
    }
    let absent = words(&absent.join(", "));
    if !absent.is_empty() {
        note.push(absent.clone());
    }
    if let Some(rule) = entry.get("fillRule") {
        note.push(format!("Fill rule: {}", fill_rule(rule)?.text));
    }
    // Entries with one have no paint of their own.
    let op = match entry.get("op") {
        Some(op) => Some(words(op.as_str()?)),
        None => None,
    };
    note.extend(op.iter().map(|op| format!("Operation: {op}")));
    let mut opacity = None;
    if let Some(value) = entry.get("opacity") {
        let own = values.percent(value)?;
        note.push(format!("Opacity: {}", own.spelled()));
        // Of a token its value, and of a number no more digits than its row has room for.
        opacity = Some(match own.note {
            Some(_) => own.copied().to_owned(),
            None => own.text,
        });
    }
    note.push(format!("{} ({})", start(data, START), length(data)));
    let text = match (&paints[..], &*absent) {
        ([], "") => op.unwrap_or_else(|| start(data, SHORT)),
        ([], absent) => absent.to_owned(),
        (paints, _) => paints.join(", "),
    };
    let is_painted = fill.is_some() || stroke.is_some();
    Some(Row::Entry {
        label,
        paint: Paint {
            swatch: is_painted.then_some(Swatch::Shape { fill, stroke }),
            shown: Shown {
                note: Some(note.join("\n")),
                ..text.into()
            },
            opacity,
        },
        data: data.to_owned(),
    })
}

/// What a paint is called, with its alpha where it is a color: the row's percentage is that of
/// the entry.
fn name(paint: &Paint) -> String {
    match &paint.shown {
        Shown {
            value: Some(color),
            note: None,
            ..
        } => color.clone(),
        shown => shown.text.clone(),
    }
}

fn solid(paint: &Paint) -> Option<Rgba> {
    match paint.swatch {
        Some(Swatch::Solid(color)) => Some(color),
        _ => None,
    }
}

fn length(data: &str) -> String {
    match data.len() {
        1 => "1 character".into(),
        length => format!("{length} characters"),
    }
}

fn start(data: &str, most: usize) -> String {
    match data.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &data[..end]),
        None => data.to_owned(),
    }
}

/// As much path data as a vector takes: 16 KiB.
#[cfg(test)]
pub fn long_path() -> String {
    format!("M0.000 0{}", "h1.5v1.5".repeat(2_047))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{board::Registry, tab::fixture};
    use serde_json::json;

    /// Asks `read` in a project with a color token and a dimension.
    fn with_tokens<T>(read: impl FnOnce(Values<'_>) -> T) -> T {
        let document = fixture::document(json!({"tokens":[
            {"id":"ink","name":"Ink","type":"color","value":"#111827"},
            {"id":"thin","name":"line/thin","type":"dimension","value":1.125}
        ]}));
        let registry = Registry::new(document.view().metadata().clone());
        read(Values {
            registry: &registry,
            theme: "default",
        })
    }

    /// `label=text` of the rows of a stroke.
    fn stroked(value: Value) -> Option<Vec<String>> {
        let line = |row: &Row| match row {
            Row::Value { label, value } => format!("{label}={}", value.text),
            Row::Paint { label, paint } => format!("{label}={}", paint.shown.text),
            other => panic!("{other:?}"),
        };
        with_tokens(|values| Some(stroke(values, &value)?.iter().map(line).collect()))
    }

    #[test]
    fn a_view_box_says_where_it_starts_only_when_not_at_zero() {
        let shown = |value: Value| view_box(&value).map(|shown| shown.text);
        assert_eq!(shown(json!([24, 24])).unwrap(), "24 × 24");
        assert_eq!(shown(json!([0, 0, 1, 0.125])).unwrap(), "1 × 0.125");
        assert_eq!(
            shown(json!([0, -960, 960, 960])).unwrap(),
            "960 × 960 at 0, -960"
        );
        for odd in [json!([24]), json!("24 24"), json!([1, 2, 3, "4"])] {
            assert_eq!(shown(odd), None);
        }
    }

    #[test]
    fn a_stroke_is_told_whole_and_a_part_of_one_says_what_it_is_about() {
        let whole = json!({"color":{"tokenId":"ink"},"dash":[4, 0.005, 1, 2],"join":"miter",
            "cap":"butt","width":{"tokenId":"thin"},"dashOffset":-1.5,"miterLimit":8});
        assert_eq!(
            stroked(whole).unwrap(),
            [
                "Stroke=Ink",
                "Width=line/thin",
                "Cap=Butt",
                "Join=Miter",
                "Miter limit=8",
                "Dash=4, 0.005, 1, 2",
                "Dash offset=-1.5"
            ]
        );
        assert_eq!(
            stroked(json!({"width":1.5,"dash":[]})).unwrap(),
            ["Stroke width=1.5", "Stroke dash=Solid"]
        );
        assert_eq!(
            stroked(json!({"dashOffset":3,"miterLimit":2})).unwrap(),
            ["Stroke miter limit=2", "Stroke dash offset=3"]
        );
        let sweep = json!({"type":"linear","stops":[[0,"#000"],[1,"#fff"]]});
        let painted = stroked(json!({"color":sweep,"width":2})).unwrap();
        assert_eq!(painted[1], "Width=2");
        assert!(painted[0].starts_with("Stroke=Linear"), "{painted:?}");
        assert_eq!(
            stroked(json!({"width":3,"taper":[1, 0.25]})).unwrap(),
            ["Stroke width=3", "Stroke taper=100% to 25%"]
        );
        // Whatever else is in it stays with the properties that no section shows.
        for odd in [
            json!({"color":"#000","taper":1}),
            json!({"color":"red"}),
            json!({}),
            json!([{"color":"#000"}]),
        ] {
            assert_eq!(stroked(odd.clone()), None, "{odd}");
        }
    }

    #[test]
    fn a_text_path_is_told_whole_or_not_at_all() {
        let told = |value: Value| with_tokens(|values| text_path(values, &value));
        let along = json!({"path":"M0 0h5","start":0.25,"viewBox":[20, 10]});
        let [Row::Block { whole, .. }, Row::Value { value, .. }, _] = &told(along).unwrap()[..]
        else {
            panic!("three rows")
        };
        assert_eq!((whole.as_deref(), &*value.text), (Some("M0 0h5"), "25%"));
        assert!(told(json!({"path":"M0 0h5","side":"left"})).is_none());
        assert!(told(json!({"start":0.25})).is_none());
    }

    /// Text, percentage and note of the only entry of a path.
    fn told(value: Value) -> Option<(String, Option<String>, String)> {
        let rows = with_tokens(|values| path(values, &json!([value])))?;
        let [Row::Entry { label, paint, data }] = &rows[..] else {
            panic!("{rows:?}")
        };
        assert_eq!((&**label, &**data), ("Path", "M0 0h5"));
        let shown = paint.shown.clone();
        Some((shown.text, paint.opacity.clone(), shown.note.unwrap()))
    }

    #[test]
    fn an_entry_says_its_own_paint_and_its_note_all_of_it() {
        let end = "M0 0h5 (6 characters)";
        for (entry, text, opacity, note) in [
            (json!({}), "M0 0h5", None, ""),
            (
                json!({"fillRule":"evenodd"}),
                "M0 0h5",
                None,
                "Fill rule: Even-odd\n",
            ),
            (
                json!({"op":"subtract"}),
                "Subtract",
                None,
                "Operation: Subtract\n",
            ),
            (json!({"fill":"#f00"}), "#FF0000", None, "Fill: #FF0000\n"),
            // The percentage is that of the entry, so the color keeps its alpha.
            (
                json!({"fill":"#ff000080","opacity":0.4}),
                "#FF000080",
                Some("40%"),
                "Fill: #FF000080\nOpacity: 40%\n",
            ),
            (
                json!({"fill":"none","stroke":{"color":{"tokenId":"ink"},"width":2,"cap":"butt"}}),
                "Ink",
                None,
                "Stroke: Ink (#111827), width 2, cap butt\nNo fill\n",
            ),
            (
                json!({"fill":"#fff","stroke":{"color":{"tokenId":"ink"}}}),
                "#FFFFFF, Ink",
                None,
                "Fill: #FFFFFF\nStroke: Ink (#111827)\n",
            ),
            (
                json!({"stroke":{"dash":[],"width":{"tokenId":"thin"}}}),
                "Stroke width line/thin (1.125), dash solid",
                None,
                "Stroke: width line/thin (1.125), dash solid\n",
            ),
            (
                json!({"fill":"none","stroke":"none"}),
                "No fill, no stroke",
                None,
                "No fill, no stroke\n",
            ),
        ] {
            let mut entry = entry;
            entry["d"] = json!("M0 0h5");
            let expected = (
                text.into(),
                opacity.map(str::to_owned),
                format!("{note}{end}"),
            );
            assert_eq!(told(entry.clone()), Some(expected), "{entry}");
        }
    }

    #[test]
    fn a_list_with_an_entry_without_words_is_left_whole() {
        for odd in [
            json!({"d":"M0 0h5","blend":"multiply"}),
            json!({"d":"M0 0h5","fill":7}),
            json!({"fill":"#000"}),
            json!("M0 0h5"),
        ] {
            let list = json!([{"d":"M0 0h5"}, odd]);
            with_tokens(|values| assert_eq!(path(values, &list), None, "{list}"));
        }
    }
}
