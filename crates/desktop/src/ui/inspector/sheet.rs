//! Everything the inspector says about one node, as plain data: only what the project holds,
//! with a place for every authored property.
use super::{
    changes::changes,
    motion::{motions, Motion},
    value::{decimal, words, Paint, Shown, Values},
};
use crate::board::{Document, Node};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Longest text one block shows; the rest is reached by copying it.
const MAX_BLOCK: usize = 2_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Value {
        label: String,
        value: Shown,
    },
    /// Its label is a small heading: rows about the same paint may follow.
    Paint {
        label: String,
        paint: Paint,
    },
    /// Values one after the other.
    Change {
        label: String,
        steps: Vec<Shown>,
        note: String,
    },
    /// The node inside a component that the rows below are about.
    Node {
        name: String,
        kind: String,
    },
    /// Text over several lines, under its label when it has one.
    Block {
        label: Option<String>,
        text: String,
        /// The whole text when `text` is only its start.
        whole: Option<String>,
    },
}

impl Row {
    pub fn value(label: &str, value: impl Into<Shown>) -> Self {
        Self::Value {
            label: label.into(),
            value: value.into(),
        }
    }

    pub fn block(label: Option<&str>, text: String) -> Self {
        let cut = text.char_indices().nth(MAX_BLOCK).map(|(at, _)| at);
        let (text, whole) = match cut {
            Some(at) => (format!("{}…", &text[..at]), Some(text)),
            None => (text, None),
        };
        Self::Block {
            label: label.map(str::to_owned),
            text,
            whole,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// `Frame`, `Instance`.
    pub kind: String,
    /// What an instance is made from, where the project still has it on a page.
    pub master: Option<Master>,
    /// Layout, image, text and what instances change; none is empty.
    pub sections: Vec<Section>,
    pub motions: Vec<Motion>,
    /// Authored properties no other part shows.
    pub more: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Master {
    pub id: String,
    pub name: String,
}

/// `theme` is the one in effect at the node. `None` when the document has no such node.
pub fn sheet(document: &Document, id: &str, theme: &str) -> Option<Sheet> {
    let node = document.node(id)?;
    let values = Values {
        registry: document.registry(),
        theme,
    };
    let patches = patches(document, id);
    let mut reader = Reader::new(effective(document, node, &patches), values);
    let name = reader.take("name", |value| value.as_str().map(str::to_owned));
    let motions = reader.props.get("animations").and_then(|value| {
        let motions = motions(value, &reader.props, document, values)?;
        (!motions.is_empty()).then_some(motions)
    });
    if motions.is_some() {
        reader.props.remove("animations");
    }
    let master = (node.kind == "instance").then(|| master(document, &mut reader.props));
    let mut sections = vec![reader.layout()];
    match node.kind.as_str() {
        "image" => sections.push(reader.image(document)),
        "text" => sections.push(reader.text()),
        _ => {}
    }
    // Of two instances that change the same property, the outer one wins.
    let overridden: BTreeMap<_, _> = patches.iter().flat_map(|patch| patch.iter()).collect();
    let overridden = overridden.into_iter();
    let overridden = overridden.map(|(key, value)| (key.clone(), value.clone()));
    let own = reader.take("overrides", |value| value.as_object().cloned());
    let inside = inside(document, id, own.unwrap_or_default());
    sections.push(Section {
        title: "Changed from the component",
        rows: changes(document, values, node, overridden.collect(), &inside),
    });
    sections.retain(|section| !section.rows.is_empty());
    Some(Sheet {
        name: name.unwrap_or_else(|| node.id.clone()),
        kind: kind(node),
        master: master.flatten(),
        sections,
        motions: motions.unwrap_or_default(),
        more: reader
            .props
            .iter()
            .map(|(key, value)| raw(key, value))
            .collect(),
    })
}

pub fn kind(node: &Node) -> String {
    match node.kind.as_str() {
        "frame" if node.props.contains_key("component") => "Component".into(),
        kind => words(kind),
    }
}

/// Takes `componentId` when it leads somewhere.
fn master(document: &Document, props: &mut Map<String, Value>) -> Option<Master> {
    let master = document.node(props.get("componentId")?.as_str()?)?;
    document.locate(&master.id)?;
    props.remove("componentId");
    // A component has a name of its own, which its frame may lack.
    let own = master.props.get("name");
    let name = own.or_else(|| master.props.get("component")?.get("name"));
    Some(Master {
        id: master.id.clone(),
        name: name.and_then(Value::as_str).unwrap_or(&master.id).into(),
    })
}

/// The instances around a virtual child that change something, the innermost first: their
/// overrides, and the path from there to the child. An override key is such a path
/// (`button/label`).
fn around<'a>(
    document: &'a Document,
    id: &'a str,
) -> impl Iterator<Item = (&'a Map<String, Value>, &'a str)> {
    id.rmatch_indices('/').filter_map(move |(at, _)| {
        let overrides = document.node(&id[..at])?.props.get("overrides")?;
        Some((overrides.as_object()?, &id[at + 1..]))
    })
}

/// What the instances around a virtual child change on it, the innermost first.
fn patches<'a>(document: &'a Document, id: &'a str) -> Vec<&'a Map<String, Value>> {
    around(document, id)
        .filter_map(|(overrides, path)| overrides.get(path)?.as_object())
        .collect()
}

/// What an instance changes on the nodes of its component: its `own` overrides under those that
/// the instances around it have for the same nodes.
fn inside(document: &Document, id: &str, own: Map<String, Value>) -> Map<String, Value> {
    let mut inside = own;
    for (overrides, path) in around(document, id) {
        for (key, patch) in overrides {
            let below = key.strip_prefix(path).and_then(|key| key.strip_prefix('/'));
            let Some(below) = below else {
                continue;
            };
            match (inside.get_mut(below).and_then(Value::as_object_mut), patch) {
                (Some(props), Value::Object(patch)) => merge(props, patch),
                _ => {
                    inside.insert(below.to_owned(), patch.clone());
                }
            }
        }
    }
    inside
}

/// Patches `props` as expansion does: these two key by key, and the rest is replaced.
fn merge(props: &mut Map<String, Value>, patch: &Map<String, Value>) {
    for (key, value) in patch {
        let merged = matches!(key.as_str(), "stroke" | "layout");
        match (props.get_mut(key).and_then(Value::as_object_mut), value) {
            (Some(base), Value::Object(patch)) if merged => base.extend(patch.clone()),
            _ => {
                props.insert(key.clone(), value.clone());
            }
        }
    }
}

/// The node's own properties over its style's, under the overrides of its instances.
fn effective(
    document: &Document,
    node: &Node,
    patches: &[&Map<String, Value>],
) -> Map<String, Value> {
    let mut props = node.props.clone();
    for patch in patches {
        merge(&mut props, patch);
    }
    let id = props.get("styleId").and_then(Value::as_str);
    let Some(style) = id.and_then(|id| document.registry().style(id)) else {
        return props;
    };
    match (style.kind.as_str(), &style.value) {
        ("text", Value::Object(styled)) => {
            for (key, value) in styled {
                props.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
        ("fill", _) if !props.contains_key("fill") => {
            let id = props.remove("styleId").unwrap_or_default();
            props.insert("fill".into(), serde_json::json!({"styleId":id}));
        }
        _ => {}
    }
    props
}

/// Takes the properties it can show out of `props`; what stays there has no section.
pub struct Reader<'a> {
    pub props: Map<String, Value>,
    values: Values<'a>,
    rows: Vec<Row>,
}

impl<'a> Reader<'a> {
    pub fn new(props: Map<String, Value>, values: Values<'a>) -> Self {
        Self {
            props,
            values,
            rows: Vec::new(),
        }
    }

    /// The rows of a node's own sections, one after the other.
    pub fn all(&mut self, document: &Document, kind: &str) -> Vec<Row> {
        let mut rows = self.layout().rows;
        match kind {
            "image" => rows.extend(self.image(document).rows),
            "text" => rows.extend(self.text().rows),
            _ => {}
        }
        rows
    }

    pub fn take<T>(&mut self, key: &str, show: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        let shown = show(self.props.get(key)?)?;
        self.props.remove(key);
        Some(shown)
    }

    fn row(&mut self, key: &str, label: &str, show: impl FnOnce(&Value) -> Option<Shown>) {
        let value = self.take(key, show);
        self.rows
            .extend(value.map(|value| Row::value(label, value)));
    }

    fn section(&mut self, title: &'static str) -> Section {
        Section {
            title,
            rows: std::mem::take(&mut self.rows),
        }
    }

    fn layout(&mut self) -> Section {
        let values = self.values;
        self.row("width", "Width", |v| values.size(v));
        self.row("height", "Height", |v| values.size(v));
        self.row("radius", "Corner radius", |v| values.pixels(v));
        self.row("clip", "Clip content", on_off);
        self.position();
        for (key, label) in [
            ("minWidth", "Min width"),
            ("maxWidth", "Max width"),
            ("minHeight", "Min height"),
            ("maxHeight", "Max height"),
        ] {
            self.row(key, label, |v| values.size(v));
        }
        self.row("opacity", "Opacity", |v| values.percent(v));
        self.row("visible", "Visible", on_off);
        self.arrangement();
        if let Some(paint) = self.take("fill", |v| values.paint(v)) {
            let label = "Fill".into();
            self.rows.push(Row::Paint { label, paint });
        }
        if let Some(rows) = self.take("stroke", |v| each(v, "Stroke", |v, l| stroke(values, v, l)))
        {
            self.rows.extend(rows);
        }
        if let Some(rows) = self.take("shadow", |v| each(v, "Shadow", |v, l| shadow(values, v, l)))
        {
            self.rows.extend(rows);
        }
        self.section("Layout")
    }

    /// `x` and `y` in one row when both are authored.
    fn position(&mut self) {
        let values = self.values;
        let at = |key: &str| values.number(self.props.get(key)?, "");
        if let (Some(x), Some(y)) = (at("x"), at("y")) {
            self.props.remove("x");
            self.props.remove("y");
            let position = Shown::list(&[x, y], " px");
            return self.rows.push(Row::value("Position", position));
        }
        self.row("x", "X", |v| values.number(v, " px"));
        self.row("y", "Y", |v| values.number(v, " px"));
    }

    /// `props.layout`: how a container places its children. Keys without a row
    /// (`breakpoints`) stay as `layout.<key>`.
    fn arrangement(&mut self) {
        let Some(Value::Object(layout)) = self.props.get("layout") else {
            return;
        };
        let values = self.values;
        for (key, value) in layout.clone() {
            self.props.insert(format!("layout.{key}"), value);
        }
        self.props.remove("layout");
        let named = |v: &Value| Some(words(v.as_str()?).into());
        // `free` places children by their own position, as no layout does: not a direction.
        self.row("layout.mode", "Direction", |v| {
            named(v).filter(|_| v != "free")
        });
        self.row("layout.gap", "Gap", |v| values.number(v, " px"));
        self.row("layout.padding", "Padding", |v| values.pixels(v));
        self.row("layout.align", "Align", named);
        self.row("layout.justify", "Justify", named);
        self.row("layout.wrap", "Wrap", on_off);
    }

    fn image(&mut self, document: &Document) -> Section {
        let media = self.props.get("assetId").and_then(Value::as_str);
        if let Some(media) = media.and_then(|id| document.media_type(id)) {
            let format = media.trim_start_matches("image/").to_uppercase();
            self.rows.push(Row::value("Format", format));
        }
        self.row("assetId", "Asset", |v| Some(v.as_str()?.into()));
        self.row("fit", "Fit", |v| Some(words(v.as_str()?).into()));
        self.row("crop", "Crop", |v| {
            let side = |key: &str| Some(decimal(v.get(key)?.as_f64()? * 100.0) + "%");
            let sides = [side("x")?, side("y")?, side("width")?, side("height")?];
            Some(Shown {
                note: Some(format!("x, y, width, height: {}", sides.join(", "))),
                ..sides.join(", ").into()
            })
        });
        self.section("Image")
    }

    fn text(&mut self) -> Section {
        let values = self.values;
        let content = self.take("text", |v| v.as_str().map(str::to_owned));
        let content = content.filter(|text| !text.is_empty());
        self.rows.extend(content.map(|text| Row::block(None, text)));
        let registry = values.registry;
        self.row("styleId", "Style", |v| {
            Some(registry.style(v.as_str()?)?.name.as_str().into())
        });
        if let Some(font) = self.take("fontId", |v| registry.font(v.as_str()?)) {
            self.rows.push(Row::value("Font", font.family.as_str()));
            let slant = if font.style == "normal" {
                ""
            } else {
                " italic"
            };
            let weight = format!("{}{slant}", font.weight);
            self.rows.push(Row::value("Weight", weight));
        }
        let named = |v: &Value| Some(words(v.as_str()?).into());
        self.row("fontFamily", "Font", |v| Some(v.as_str()?.into()));
        self.row("fontWeight", "Weight", |v| values.number(v, ""));
        self.row("fontStyle", "Font style", named);
        self.row("fontSize", "Size", |v| values.number(v, " px"));
        self.row("lineHeight", "Line height", |v| values.number(v, " px"));
        self.row("letterSpacing", "Letter spacing", |v| {
            values.number(v, " px")
        });
        self.row("textAlign", "Alignment", named);
        self.row("textDecoration", "Decoration", named);
        self.row("textTransform", "Case", named);
        self.row("textWrap", "Wrap", named);
        self.row("maxLines", "Max lines", |v| values.number(v, ""));
        self.row("textOverflow", "Overflow", named);
        self.section("Text")
    }
}

/// The rows of one entry, or of each entry of a list with its number. `None` when an entry
/// cannot be shown: the property then stays among the others.
fn each(
    value: &Value,
    label: &str,
    rows: impl Fn(&Map<String, Value>, String) -> Option<Vec<Row>>,
) -> Option<Vec<Row>> {
    let Some(list) = value.as_array() else {
        return rows(value.as_object()?, label.into());
    };
    let mut out = Vec::new();
    for (index, entry) in list.iter().enumerate() {
        let label = match list.len() {
            1 => label.to_owned(),
            _ => format!("{label} {}", index + 1),
        };
        out.extend(rows(entry.as_object()?, label)?);
    }
    (!out.is_empty()).then_some(out)
}

fn stroke(values: Values<'_>, stroke: &Map<String, Value>, label: String) -> Option<Vec<Row>> {
    let color = stroke.get("color")?;
    let paint = match color.as_array() {
        // One color per side.
        Some(sides) => {
            let sides: Option<Vec<_>> = sides.iter().map(|side| values.paint(side)).collect();
            let sides = sides?;
            let swatch = sides.first()?.swatch.clone();
            let shown: Vec<_> = sides.into_iter().map(|side| side.shown).collect();
            Paint {
                swatch,
                shown: Shown::list(&shown, ""),
                opacity: None,
            }
        }
        None => values.paint(color)?,
    };
    let mut rows = vec![Row::Paint { label, paint }];
    let mut row = |label: &str, value: Option<Shown>| {
        rows.extend(value.map(|value| Row::value(label, value)));
    };
    row("Width", stroke.get("width").and_then(|v| values.pixels(v)));
    let align = stroke.get("align").and_then(Value::as_str);
    row("Align", align.map(|align| words(align).into()));
    let dash = stroke
        .get("dash")
        .filter(|dash| *dash != &Value::Array(Vec::new()));
    row("Dash", dash.and_then(|v| values.pixels(v)));
    Some(rows)
}

fn shadow(values: Values<'_>, layer: &Map<String, Value>, label: String) -> Option<Vec<Row>> {
    let paint = values.paint(layer.get("color")?)?;
    let mut rows = vec![Row::Paint { label, paint }];
    let side = |key: &str| match layer.get(key) {
        Some(value) => values.number(value, ""),
        None => Some("0".into()),
    };
    if layer.contains_key("x") || layer.contains_key("y") {
        let offset = Shown::list(&[side("x")?, side("y")?], " px");
        rows.push(Row::value("Offset", offset));
    }
    for (key, label) in [("blur", "Blur"), ("spread", "Spread")] {
        if let Some(value) = layer.get(key) {
            rows.push(Row::value(label, values.number(value, " px")?));
        }
    }
    if let Some(inset) = layer.get("inset") {
        rows.push(Row::value("Inset", on_off(inset)?));
    }
    Some(rows)
}

fn on_off(value: &Value) -> Option<Shown> {
    Some(if value.as_bool()? { "On" } else { "Off" }.into())
}

/// A property as authored, under its own name.
pub fn raw(key: &str, value: &Value) -> Row {
    match value {
        Value::String(text) if !text.contains('\n') => Row::value(key, text.as_str()),
        Value::String(text) => Row::block(Some(key), text.clone()),
        Value::Array(_) | Value::Object(_) => {
            let text = serde_json::to_string_pretty(value).unwrap_or_default();
            Row::block(Some(key), text)
        }
        other => Row::value(key, other.to_string()),
    }
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
