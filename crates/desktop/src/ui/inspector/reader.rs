//! Reads a node's authored properties into the rows of its sections, in plain words.
use super::{
    setting,
    sheet::{Row, Section},
    value::{only, words, Paint, Shown, Values},
    vector,
};
use crate::board::Document;
use serde_json::{Map, Value};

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

    /// The sections of a node of this kind; some may have no rows.
    pub fn sections(&mut self, document: &Document, kind: &str) -> Vec<Section> {
        let mut sections = vec![self.layout(kind)];
        match kind {
            "image" => sections.push(self.image(document)),
            "text" => sections.push(self.text()),
            "vector" => sections.push(self.vector()),
            _ => {}
        }
        sections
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

    fn layout(&mut self, kind: &str) -> Section {
        let values = self.values;
        self.row("width", "Width", |v| values.size(v));
        self.row("height", "Height", |v| values.size(v));
        self.row("radius", "Corner radius", |v| values.pixels(v));
        self.row("cornerSmoothing", "Corner smoothing", |v| values.percent(v));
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
        self.row("blendMode", "Blend mode", named);
        let mask = self.take("mask", |v| values.paint(v));
        self.rows.extend(mask.map(|paint| Row::Paint {
            label: "Mask".into(),
            paint,
        }));
        self.row("isMask", "Masks siblings", masks);
        self.row("rotate", "Rotation", |v| values.number(v, "°"));
        self.row("flip", "Flip", flips);
        let repeat = self.take("repeat", |v| repeats(values, v));
        self.rows.extend(repeat.into_iter().flatten());
        self.row("visible", "Visible", on_off);
        self.arrangement();
        let rows = self.take("fill", |v| fills(values, v));
        self.rows.extend(rows.into_iter().flatten());
        // A vector's runs along its path, in other units.
        if kind != "vector" {
            let rows = self.take("stroke", |v| each(v, "Stroke", |v, l| stroke(values, v, l)));
            self.rows.extend(rows.into_iter().flatten());
        }
        if let Some(rows) = self.take("shadow", |v| each(v, "Shadow", |v, l| shadow(values, v, l)))
        {
            self.rows.extend(rows);
        }
        if let Some(rows) = self.take("effects", |v| each(v, "", |v, _| effect(values, v))) {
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
        let values = self.values;
        let media = self.props.get("assetId").and_then(Value::as_str);
        if let Some(media) = media.and_then(|id| document.media_type(id)) {
            let format = media.trim_start_matches("image/").to_uppercase();
            self.rows.push(Row::value("Format", format));
        }
        self.row("assetId", "Asset", |v| Some(v.as_str()?.into()));
        self.row("fit", "Fit", |v| Some(words(v.as_str()?).into()));
        self.row("crop", "Crop", |v| {
            let sides = ["x", "y", "width", "height"];
            only(v.as_object()?, &sides)?;
            let sides = sides.iter().map(|key| values.percent(v.get(key)?));
            let sides: Option<Vec<_>> = sides.collect();
            let sides = Shown::list(&sides?, "");
            Some(Shown {
                note: Some(format!("x, y, width, height: {}", sides.copied())),
                ..sides
            })
        });
        let adjust = self.take("adjust", |v| adjustments(values, v));
        self.rows.extend(adjust.into_iter().flatten());
        self.section("Image")
    }

    fn vector(&mut self) -> Section {
        let values = self.values;
        self.row("viewBox", "View box", vector::view_box);
        self.row("fillRule", "Fill rule", vector::fill_rule);
        let stroke = self.take("stroke", |v| vector::stroke(values, v));
        self.rows.extend(stroke.into_iter().flatten());
        let path = self.take("path", |v| vector::path(values, v));
        self.rows.extend(path.into_iter().flatten());
        self.section("Vector")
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
        let font = self.take("fontId", |v| registry.font(v.as_str()?));
        match font {
            Some(font) => self.rows.push(Row::value("Font", font.family.as_str())),
            None => self.row("fontFamily", "Font", |v| Some(v.as_str()?.into())),
        }
        // A weight or style beside the font wins over the font's own.
        let weight = self.take("fontWeight", |v| values.number(v, ""));
        let weight = weight.or_else(|| Some(font?.weight.to_string().into()));
        let is_slanted = font.is_some_and(|font| font.style != "normal");
        let slant = match is_slanted && !self.props.contains_key("fontStyle") {
            true => " italic",
            false => "",
        };
        let weight = weight.map(|weight| Shown::list(&[weight], slant));
        self.rows
            .extend(weight.map(|weight| Row::value("Weight", weight)));
        self.row("fontStyle", "Font style", named);
        self.row("fontSize", "Size", |v| values.number(v, " px"));
        self.row("lineHeight", "Line height", |v| values.number(v, " px"));
        self.row("letterSpacing", "Letter spacing", |v| {
            values.number(v, " px")
        });
        self.row("fontFeatures", "Features", |v| setting::features(values, v));
        self.row("fontVariations", "Axes", |v| setting::axes(values, v));
        self.row("textAlign", "Alignment", named);
        let decoration = self.take("textDecoration", |v| setting::decoration(values, v));
        self.rows.extend(decoration.into_iter().flatten());
        let along = self.take("textPath", |v| super::vector::text_path(values, v));
        self.rows.extend(along.into_iter().flatten());
        self.row("textTransform", "Case", named);
        self.row("textWrap", "Wrap", named);
        self.row("maxLines", "Max lines", |v| values.number(v, ""));
        self.row("textOverflow", "Overflow", named);
        self.section("Text")
    }
}

/// A row for each slider that is moved.
fn adjustments(values: Values<'_>, adjust: &Value) -> Option<Vec<Row>> {
    let moved = values.adjustments(adjust)?.into_iter();
    Some(
        moved
            .map(|(label, value)| Row::value(&label, value))
            .collect(),
    )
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
        let label = numbered(label, index, list.len());
        out.extend(rows(entry.as_object()?, label)?);
    }
    (!out.is_empty()).then_some(out)
}

/// The label of an entry of a list: one alone needs no number.
pub fn numbered(label: &str, index: usize, count: usize) -> String {
    match count {
        1 => label.to_owned(),
        _ => format!("{label} {}", index + 1),
    }
}

/// A fill, or each of a list, bottom first, with its number and its blend mode.
fn fills(values: Values<'_>, value: &Value) -> Option<Vec<Row>> {
    let list = value
        .as_array()
        .map_or(std::slice::from_ref(value), |list| list);
    if list.is_empty() {
        let (label, paint) = ("Fill".into(), Paint::none());
        return Some(vec![Row::Paint { label, paint }]);
    }
    let mut rows = Vec::new();
    for (index, value) in list.iter().enumerate() {
        let label = numbered("Fill", index, list.len());
        let paint = values.paint(value)?;
        rows.push(Row::Paint { label, paint });
        if let Some(entry) = value.as_object() {
            rows.extend(mode(entry)?);
        }
    }
    Some(rows)
}

/// The row for the blend mode of a paint or a shadow that has one.
fn mode(of: &Map<String, Value>) -> Option<Option<Row>> {
    let mode = of.get("blendMode").map(named);
    match mode {
        None => Some(None),
        Some(mode) => Some(Some(Row::value("Blend mode", mode?))),
    }
}

fn named(value: &Value) -> Option<Shown> {
    Some(words(value.as_str()?).into())
}

fn stroke(values: Values<'_>, stroke: &Map<String, Value>, label: String) -> Option<Vec<Row>> {
    only(
        stroke,
        &["color", "width", "align", "dash", "dashOffset", "cap"],
    )?;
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
    if let Some(width) = stroke.get("width") {
        rows.push(Row::value("Width", values.pixels(width)?));
    }
    if let Some(align) = stroke.get("align") {
        rows.push(Row::value("Align", words(align.as_str()?)));
    }
    let dash = stroke
        .get("dash")
        .filter(|dash| *dash != &Value::Array(Vec::new()));
    if let Some(dash) = dash {
        rows.push(Row::value("Dash", values.pixels(dash)?));
    }
    if let Some(offset) = stroke.get("dashOffset") {
        rows.push(Row::value("Dash offset", values.number(offset, " px")?));
    }
    if let Some(cap) = stroke.get("cap") {
        rows.push(Row::value("Cap", words(cap.as_str()?)));
    }
    Some(rows)
}

fn shadow(values: Values<'_>, layer: &Map<String, Value>, label: String) -> Option<Vec<Row>> {
    let known = ["color", "x", "y", "blur", "spread", "inset"];
    only(layer, &[&known[..], &["blendMode", "showBehind"]].concat())?;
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
    for (key, label) in [("inset", "Inset"), ("showBehind", "Show behind")] {
        if let Some(value) = layer.get(key) {
            rows.push(Row::value(label, on_off(value)?));
        }
    }
    rows.extend(mode(layer)?);
    Some(rows)
}

fn effect(values: Values<'_>, effect: &Map<String, Value>) -> Option<Vec<Row>> {
    let label = match effect.get("type")?.as_str()? {
        "blur" => "Layer blur",
        "backdrop-blur" => "Background blur",
        "glass" => return glass(values, effect),
        kind => return super::made::effect(values, kind, effect),
    };
    only(effect, &["type", "radius", "angle"])?;
    let radius = effect.get("radius")?;
    let Some(ends) = radius.as_array() else {
        return Some(vec![Row::value(label, values.number(radius, " px")?)]);
    };
    let ends: Option<Vec<Shown>> = ends.iter().map(|end| values.number(end, "")).collect();
    let angle = effect.get("angle").unwrap_or(&Value::Null);
    let angle = match angle {
        Value::Null => "180°".into(),
        angle => values.number(angle, "°")?,
    };
    let radius = Row::value(label, Shown::list(&ends?, " px"));
    Some(vec![radius, Row::value("Angle", angle)])
}

/// What is written of a glass, its frost first.
fn glass(values: Values<'_>, own: &Map<String, Value>) -> Option<Vec<Row>> {
    let shares = [
        ("refraction", "Refraction"),
        ("dispersion", "Dispersion"),
        ("splay", "Splay"),
        ("lightIntensity", "Light"),
    ];
    let known = ["type", "radius", "depth", "lightAngle"];
    only(own, &[&known[..], &shares.map(|(key, _)| key)].concat())?;
    let frost = match own.get("radius") {
        Some(radius) => values.number(radius, " px")?,
        None => "On".into(),
    };
    let mut rows = vec![Row::value("Glass", frost)];
    if let Some(depth) = own.get("depth") {
        rows.push(Row::value("Depth", values.number(depth, " px")?));
    }
    for (key, label) in shares {
        if let Some(value) = own.get(key) {
            rows.push(Row::value(label, values.percent(value)?));
        }
    }
    if let Some(angle) = own.get("lightAngle") {
        rows.push(Row::value("Light from", values.number(angle, "°")?));
    }
    Some(rows)
}

/// What of a layer masks the siblings after it.
fn masks(value: &Value) -> Option<Shown> {
    Some(match value.as_str() {
        None => match value.as_bool()? {
            true => "By alpha".into(),
            false => "Off".into(),
        },
        Some("alpha") => "By alpha".into(),
        Some("luminance") => "By luminance".into(),
        Some(_) => return None,
    })
}

/// Which sides of a layer change places.
fn flips(value: &Value) -> Option<Shown> {
    Some(match value.as_str()? {
        "x" => "Horizontal".into(),
        "y" => "Vertical".into(),
        "xy" => "Both ways".into(),
        "none" => "None".into(),
        _ => return None,
    })
}

/// How often a layer is painted, and the way from one to the next.
fn repeats(values: Values<'_>, value: &Value) -> Option<Vec<Row>> {
    let count = |shown: Shown| Row::value("Repeat", shown);
    if value == "none" {
        return Some(vec![count("None".into())]);
    }
    let repeat = value.as_object()?;
    let kind = repeat.get("type")?.as_str()?;
    only(repeat, &["type", "count", "offset", "center", "angle"])?;
    // `3.0` is 3 here, as in a scene.
    let times = repeat.get("count")?.as_f64()?;
    let mut rows = vec![count(format!("{times} times, {kind}").into())];
    if let Some(offset) = repeat.get("offset") {
        let [x, y] = offset.as_array()?.as_slice() else {
            return None;
        };
        let offset = [values.number(x, "")?, values.number(y, "")?];
        rows.push(Row::value("Step", Shown::list(&offset, " px")));
    }
    if let Some(center) = repeat.get("center") {
        let center: Option<Vec<_>> = center
            .as_array()?
            .iter()
            .map(|v| values.percent(v))
            .collect();
        rows.push(Row::value("Around", Shown::list(&center?, "")));
    }
    if let Some(angle) = repeat.get("angle") {
        rows.push(Row::value("Step", values.number(angle, "°")?));
    }
    Some(rows)
}

pub fn on_off(value: &Value) -> Option<Shown> {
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
