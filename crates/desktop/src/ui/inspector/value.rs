//! Authored values as one short line. A token or style shows its name; what it stands for is
//! in the note, and is what a click copies.
use crate::board::Registry;
use serde_json::{Map, Value};

/// A value as its row says it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    /// The value itself where `text` is a name for it or leaves a part out, such as the alpha.
    pub value: Option<String>,
    /// More about it for whoever points at it.
    pub note: Option<String>,
}

impl Shown {
    /// What a click on its row copies. A token's or style's name means nothing outside the
    /// project, so it is the value where that is known.
    pub fn copied(&self) -> &str {
        self.value.as_deref().unwrap_or(&self.text)
    }

    /// All of it in one line: a name with its value.
    pub fn spelled(&self) -> String {
        match &self.value {
            Some(value) if value.is_empty() => self.text.clone(),
            Some(value) if !value.starts_with(&self.text) => format!("{} ({value})", self.text),
            _ => self.copied().to_owned(),
        }
    }

    /// Several values as one, followed by their unit.
    pub fn list(parts: &[Self], unit: &str) -> Self {
        let line = |parts: Vec<&str>| parts.join(", ") + unit;
        let text = line(parts.iter().map(|part| &*part.text).collect());
        let value = line(parts.iter().map(Self::copied).collect());
        let mut notes: Vec<_> = parts.iter().filter_map(|part| part.note.clone()).collect();
        notes.dedup();
        Self {
            value: (value != text).then_some(value),
            text,
            note: (!notes.is_empty()).then(|| notes.join("\n")),
        }
    }
}

impl From<String> for Shown {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<&str> for Shown {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

/// A color, a gradient, an image or a reference to one. A paint of another kind is none of them,
/// and its row shows what was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    pub swatch: Option<Swatch>,
    pub shown: Shown,
    /// The alpha of one color, or the opacity of an entry of a path.
    pub opacity: Option<String>,
}

impl Paint {
    pub fn none() -> Self {
        Self {
            swatch: None,
            shown: "None".into(),
            opacity: None,
        }
    }
}

pub type Rgba = [u8; 4];

#[derive(Debug, Clone, PartialEq)]
pub enum Swatch {
    Solid(Rgba),
    /// Positions 0–1, first to last.
    Gradient(Vec<(f32, Rgba)>),
    /// The two paints of a part of a vector, or one of them.
    Shape {
        fill: Option<Rgba>,
        stroke: Option<Rgba>,
    },
}

/// Reads values that may refer to the project's tokens and styles, under one theme.
#[derive(Clone, Copy)]
pub struct Values<'a> {
    pub registry: &'a Registry,
    pub theme: &'a str,
}

impl Values<'_> {
    /// A number in `unit` (`" px"`), or the token it comes from.
    pub fn number(&self, value: &Value, unit: &str) -> Option<Shown> {
        self.token(value, |value| Some(rounded(value.as_f64()?, unit)))
    }

    /// A number as it was written, whatever its size: not in pixels.
    pub fn exact(&self, value: &Value) -> Option<Shown> {
        self.token(value, |value| {
            Some((value.as_f64()? + 0.0).to_string().into())
        })
    }

    /// 0–1 as a percentage.
    pub fn percent(&self, value: &Value) -> Option<Shown> {
        self.token(value, |value| Some(rounded(percents(value.as_f64()?), "%")))
    }

    /// A width or height: pixels, a percentage, `fill` or `hug`.
    pub fn size(&self, value: &Value) -> Option<Shown> {
        match value.as_str() {
            Some(text) => Some(words(text).into()),
            None => self.number(value, " px"),
        }
    }

    /// One pixel value, or 1–4 in CSS order.
    pub fn pixels(&self, value: &Value) -> Option<Shown> {
        let Some(list) = value.as_array() else {
            return self.number(value, " px");
        };
        let shown: Option<Vec<_>> = list.iter().map(|value| self.number(value, "")).collect();
        let shown = shown.filter(|shown| !shown.is_empty())?;
        Some(Shown::list(&shown, " px"))
    }

    fn token(&self, value: &Value, show: impl Fn(&Value) -> Option<Shown>) -> Option<Shown> {
        let Some(id) = reference(value, "tokenId") else {
            return show(value);
        };
        let name = self.registry.token(id).map_or(id, |token| &token.name);
        let literal = self.registry.literal(id, self.theme).and_then(show);
        let literal = literal.map(|shown| shown.copied().to_owned());
        Some(Shown {
            text: name.to_owned(),
            note: literal.as_ref().map(|value| format!("{name} = {value}")),
            value: literal,
        })
    }

    pub fn paint(&self, value: &Value) -> Option<Paint> {
        // Only a vector can say so.
        if value == "none" {
            return Some(Paint::none());
        }
        if let Some(paint) = self.typed(value) {
            return Some(paint);
        }
        let name = match (reference(value, "tokenId"), reference(value, "styleId")) {
            (Some(id), _) => Some(self.registry.token(id).map_or(id, |token| &token.name)),
            (_, Some(id)) => Some(self.registry.style(id).map_or(id, |style| &style.name)),
            _ => None,
        };
        let color = self.color(value);
        let Some(name) = name else {
            let color = color?;
            let [r, g, b, a] = color;
            return Some(Paint {
                swatch: Some(Swatch::Solid(color)),
                shown: Shown {
                    text: hex([r, g, b, 255]),
                    value: (a < 255).then(|| hex(color)),
                    note: None,
                },
                opacity: Some(alpha(color)),
            });
        };
        // A style may be more than a color, which it shows under its own name.
        let style = reference(value, "styleId").and_then(|id| self.registry.style(id));
        let typed = style.and_then(|style| self.typed(&style.value));
        let (swatch, value, meaning, opacity) = match (color, typed) {
            (Some(color), _) => {
                let value = hex(color);
                let swatch = Some(Swatch::Solid(color));
                (swatch, Some(value.clone()), Some(value), Some(alpha(color)))
            }
            (None, Some(paint)) => {
                let value = paint.shown.copied().to_owned();
                let note = paint.shown.note.unwrap_or_else(|| value.clone());
                (paint.swatch, Some(value), Some(note), paint.opacity)
            }
            (None, None) => (None, None, None, None),
        };
        Some(Paint {
            swatch,
            shown: Shown {
                text: name.to_owned(),
                value,
                note: meaning.map(|meaning| format!("{name} = {meaning}")),
            },
            opacity,
        })
    }

    /// What says its `type`. Its blend mode is for the list that it is in.
    fn typed(&self, value: &Value) -> Option<Paint> {
        let kind = value.get("type")?.as_str()?;
        let mut own = value.as_object()?.clone();
        own.remove("blendMode");
        let opacity = own.remove("opacity").map(|opacity| self.percent(&opacity));
        let own = Value::Object(own);
        let paint = match kind {
            "solid" => self.solid(&own),
            "image" => self.image(&own),
            "noise" | "pattern" | "mesh" => self.made(kind, &own),
            kind => self.gradient(kind, &own),
        }?;
        Some(match opacity {
            None => paint,
            Some(opacity) => Paint {
                opacity: Some(opacity?.copied().to_owned()),
                ..paint
            },
        })
    }

    /// A color with an opacity beside it.
    fn solid(&self, value: &Value) -> Option<Paint> {
        only(value.as_object()?, &["type", "color"])?;
        let color = value.get("color")?;
        // No other paint, which could lead back to this one.
        self.color(color)?;
        self.paint(color)
    }

    /// What stands where only one color may: none of the other paints, which could lead back to the one that
    /// it is in.
    pub(super) fn one_color(&self, value: &Value) -> Option<Paint> {
        let style = reference(value, "styleId").and_then(|id| self.registry.style(id));
        let solid = style.filter(|style| style.value["type"] == "solid");
        let own = solid.map_or(value, |style| &style.value["color"]);
        if solid.is_some() && reference(own, "styleId").is_some() {
            return None;
        }
        self.color(own)?;
        self.paint(value)
    }

    /// The sliders of an image that are not in the middle, by name and in percent.
    pub fn adjustments(&self, adjust: &Value) -> Option<Vec<(String, Shown)>> {
        let known = [
            "exposure",
            "contrast",
            "saturation",
            "temperature",
            "tint",
            "highlights",
            "shadows",
        ];
        let sliders = adjust.as_object()?;
        only(sliders, &known)?;
        let moved = known
            .iter()
            .filter_map(|key| Some((words(key), sliders.get(*key)?)));
        let moved = moved.filter(|(_, value)| value.as_f64() != Some(0.0));
        moved
            .map(|(label, value)| Some((label, self.percent(value)?)))
            .collect()
    }

    fn image(&self, value: &Value) -> Option<Paint> {
        only(
            value.as_object()?,
            &["type", "assetId", "fit", "crop", "scale", "adjust"],
        )?;
        let asset = value.get("assetId")?.as_str()?;
        let fit = value.get("fit").map_or(Some("cover"), Value::as_str)?;
        let scale = value.get("scale").map(|scale| self.percent(scale));
        let crop = value.get("crop").map(crop_sides);
        let adjust = value.get("adjust").map(|adjust| self.adjustments(adjust));
        let adjust = adjust.unwrap_or(Some(Vec::new()))?;
        let whole = |spelled: fn(&Shown) -> String| {
            let mut placed = fit.to_owned();
            if let Some(scale) = &scale {
                placed += &format!(" at {}", spelled(scale.as_ref()?));
            }
            if let Some(crop) = &crop {
                placed += &format!(", part {}", crop.as_ref()?);
            }
            for (label, value) in &adjust {
                placed += &format!(", {} {}", label.to_lowercase(), spelled(value));
            }
            Some(format!("Image, {placed}: {asset}"))
        };
        Some(Paint {
            swatch: None,
            shown: Shown {
                text: "Image".into(),
                value: Some(whole(|shown| shown.copied().to_owned())?),
                note: Some(whole(Shown::spelled)?),
            },
            opacity: None,
        })
    }

    fn gradient(&self, kind: &str, value: &Value) -> Option<Paint> {
        let stops = value.get("stops")?.as_array()?;
        let known = ["type", "stops", "angle", "from", "to", "center", "radius"];
        only(value.as_object()?, &known)?;
        let mut colors = Vec::with_capacity(stops.len());
        let (mut values, mut notes) = (Vec::new(), Vec::new());
        for stop in stops {
            let [at, color] = stop.as_array()?.as_slice() else {
                return None;
            };
            // Only a color or a color token stands here. A style would lead on to another
            // gradient, and in a broken project back to this one without an end.
            if reference(color, "styleId").is_some() {
                return None;
            }
            let (at, rgba) = (at.as_f64()?, self.color(color)?);
            let shown = self.paint(color)?.shown;
            let place = percents(at);
            values.push(format!("{place}% {}", shown.copied()));
            notes.push(format!("{place}% {}", shown.spelled()));
            colors.push((at as f32, rgba));
        }
        let text = format!("{} gradient", words(kind));
        let shape = gradient_shape(value)?;
        let whole = |stops: Vec<String>| Some(format!("{text}{shape}: {}", stops.join(", ")));
        Some(Paint {
            swatch: Some(Swatch::Gradient(colors)),
            shown: Shown {
                value: whole(values),
                note: whole(notes),
                text,
            },
            opacity: None,
        })
    }

    fn color(&self, value: &Value) -> Option<Rgba> {
        if let Some(id) = reference(value, "tokenId") {
            return parse_hex(self.registry.literal(id, self.theme)?.as_str()?);
        }
        if let Some(id) = reference(value, "styleId") {
            let value = &self.registry.style(id)?.value;
            // Styles cannot refer to styles.
            return match reference(value, "styleId") {
                Some(_) => None,
                None => self.color(value),
            };
        }
        parse_hex(value.as_str()?)
    }
}

/// `x, y, width, height` of a part of an image, in percent of it.
fn crop_sides(crop: &Value) -> Option<String> {
    let side = |key: &str| Some(format!("{}%", percents(crop.get(key)?.as_f64()?)));
    let sides = [side("x")?, side("y")?, side("width")?, side("height")?];
    Some(sides.join(", "))
}

/// Where a gradient runs, as far as it says so: ` 90°`, ` 120 × 80 px at 30% 20%`,
/// ` from 0% 0% to 100% 50%`. `None` when it says so in a way that is not known here.
fn gradient_shape(value: &Value) -> Option<String> {
    let pair = |value: &Value| match value.as_array()?.as_slice() {
        [x, y] => Some((x.as_f64()?, y.as_f64()?)),
        _ => None,
    };
    let mut shape = String::new();
    if let Some(angle) = value.get("angle") {
        shape += &format!(" {}°", angle.as_f64()? + 0.0);
    }
    if let Some(radius) = value.get("radius") {
        shape += &match radius.as_f64() {
            Some(radius) => format!(" {radius} px"),
            None => pair(radius).map(|(x, y)| format!(" {x} × {y} px"))?,
        };
    }
    // Parts of the node's bounds.
    for (key, word) in [("from", "from"), ("to", "to"), ("center", "at")] {
        if let Some(place) = value.get(key) {
            let (x, y) = pair(place)?;
            shape += &format!(" {word} {}% {}%", percents(x), percents(y));
        }
    }
    Some(shape)
}

fn reference<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// At most two decimals, without trailing zeros; the web inspector rounds bounds alike.
pub fn decimal(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    // `-0` would show its sign.
    (rounded + 0.0).to_string()
}

/// An authored number: with a click it is copied as it is where the row only has its [`decimal`].
pub fn rounded(value: f64, unit: &str) -> Shown {
    let (text, exact) = (decimal(value), (value + 0.0).to_string());
    Shown {
        value: (exact != text).then(|| exact + unit),
        text: text + unit,
        note: None,
    }
}

/// A part of one as percents, without the digits that only the multiplication brings in.
pub fn percents(share: f64) -> f64 {
    let percents = share * 100.0;
    format!("{percents:.9}").parse().unwrap_or(percents) + 0.0
}

/// `None` when `part` has a key that nobody would see: the property then stays whole, among those
/// without a section.
pub fn only(part: &Map<String, Value>, known: &[&str]) -> Option<()> {
    let known = |key: &String| known.contains(&key.as_str());
    part.keys().all(known).then_some(())
}

/// `space-between` as `Space between`.
pub fn words(name: &str) -> String {
    let spaced = name.replace(['-', '_'], " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => spaced,
    }
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
fn parse_hex(text: &str) -> Option<Rgba> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let wide: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        6 | 8 => digits.to_owned(),
        _ => return None,
    };
    let byte = |at: usize| match wide.get(at..at + 2) {
        Some(pair) => u8::from_str_radix(pair, 16).ok(),
        None => Some(255),
    };
    Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?])
}

/// With the alpha only where there is one.
fn hex([r, g, b, a]: Rgba) -> String {
    let color = format!("#{r:02X}{g:02X}{b:02X}");
    match a {
        255 => color,
        _ => format!("{color}{a:02X}"),
    }
}

fn alpha([.., a]: Rgba) -> String {
    format!("{}%", (f64::from(a) / 2.55).round())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::fixture;
    use serde_json::json;

    fn registry() -> Registry {
        let document = fixture::document(json!({
            "tokens":[
                {"id":"t1","name":"space/4","type":"dimension","value":16},
                {"id":"t2","name":"Ink","type":"color",
                    "value":{"default":"#111","themes":{"dark":"#eeeeee80"}}}
            ],
            "styles":[{"id":"s1","name":"Sky","kind":"fill",
                "value":{"type":"linear","stops":[[0,"#fff"],[1,{"tokenId":"t2"}]]}}]
        }));
        Registry::new(document.view().metadata().clone())
    }

    #[test]
    fn numbers_sizes_and_lists() {
        let registry = registry();
        let values = Values {
            registry: &registry,
            theme: "default",
        };
        let size = |value: Value| values.size(&value).map(|shown| shown.text);
        assert_eq!(size(json!(390)).unwrap(), "390 px");
        assert_eq!(size(json!(12.345)).unwrap(), "12.35 px");
        assert_eq!(size(json!("hug")).unwrap(), "Hug");
        assert_eq!(size(json!("50%")).unwrap(), "50%");
        assert_eq!(size(json!({"other":1})), None, "nothing is guessed");
        let token = values.size(&json!({"tokenId":"t1"})).unwrap();
        assert_eq!(token.text, "space/4");
        assert_eq!(token.note.as_deref(), Some("space/4 = 16 px"));
        assert_eq!(token.copied(), "16 px");
        let gone = values.size(&json!({"tokenId":"gone"})).unwrap();
        assert_eq!((gone.copied(), &gone.note), ("gone", &None));
        let sides = values.pixels(&json!([8, {"tokenId":"t1"}])).unwrap();
        assert_eq!(
            (&*sides.text, sides.copied()),
            ("8, space/4 px", "8, 16 px")
        );
        assert_eq!(sides.spelled(), "8, space/4 px (8, 16 px)");
        assert_eq!(values.percent(&json!(0.125)).unwrap().text, "12.5%");
        assert_eq!(decimal(-0.001), "0");
    }

    #[test]
    fn a_gradient_says_where_it_runs() {
        let registry = registry();
        let values = Values {
            registry: &registry,
            theme: "default",
        };
        let copied = |mut value: Value| {
            value["stops"] = json!([[0, "#fff"], [1, "#000"]]);
            values.paint(&value).unwrap().shown.copied().to_owned()
        };
        let stops = "0% #FFFFFF, 100% #000000";
        for (value, expected) in [
            (json!({"type":"linear","angle":90}), "Linear gradient 90°"),
            (json!({"type":"radial"}), "Radial gradient"),
            (
                json!({"type":"radial","radius":120,"center":[0.3,0.255]}),
                "Radial gradient 120 px at 30% 25.5%",
            ),
            (
                json!({"type":"radial","radius":[120,80.5]}),
                "Radial gradient 120 × 80.5 px",
            ),
            (
                json!({"type":"linear","from":[0,0.25],"to":[1,1]}),
                "Linear gradient from 0% 25% to 100% 100%",
            ),
            (
                json!({"type":"conic","angle":45,"center":[0.5,0]}),
                "Conic gradient 45° at 50% 0%",
            ),
        ] {
            assert_eq!(copied(value), format!("{expected}: {stops}"));
        }
    }

    #[test]
    fn an_image_says_which_and_how_and_is_no_color() {
        let document = fixture::document(json!({
            "tokens":[{"id":"t1","name":"Grain","type":"number","value":0.5}],
            "styles":[{"id":"s1","name":"Photo","kind":"fill",
                "value":{"type":"image","assetId":"a1","fit":"tile","scale":{"tokenId":"t1"}}}]
        }));
        let registry = Registry::new(document.view().metadata().clone());
        let values = Values {
            registry: &registry,
            theme: "default",
        };
        let crop = json!({"x":0,"y":0.25,"width":0.5,"height":0.75});
        let paint = values
            .paint(&json!({"type":"image","assetId":"a1","crop":crop}))
            .unwrap();
        assert_eq!((&*paint.shown.text, &paint.swatch), ("Image", &None));
        assert_eq!(
            paint.shown.copied(),
            "Image, cover, part 0%, 25%, 50%, 75%: a1"
        );
        let paint = values.paint(&json!({"styleId":"s1"})).unwrap();
        assert_eq!((&*paint.shown.text, &paint.opacity), ("Photo", &None));
        assert_eq!(paint.shown.copied(), "Image, tile at 50%: a1");
        assert_eq!(
            paint.shown.note.unwrap(),
            "Photo = Image, tile at Grain (50%): a1"
        );
        let adjust = json!({"tint":{"tokenId":"t1"},"exposure":-0.25,"contrast":0});
        let paint = values.paint(&json!({"type":"image","assetId":"a1","adjust":adjust}));
        assert_eq!(
            paint.unwrap().shown.note.unwrap(),
            "Image, cover, exposure -25%, tint Grain (50%): a1"
        );
        // What this version does not know is shown as it was written, not as a color.
        for value in [
            json!({"type":"plaid","color":"#fff"}),
            json!({"type":"image"}),
            json!({"type":"image","assetId":"a1","adjust":{"glow":1}}),
        ] {
            assert_eq!(values.paint(&value), None, "{value}");
        }
    }

    /// What a style is painted with has the opacity that it has on a node.
    #[test]
    fn a_style_shows_the_opacity_of_its_paint() {
        let stops = json!([[0, "#fff"], [1, "#000"]]);
        let paints = [
            json!({"type":"solid","color":"#f00","opacity":0.5}),
            json!({"type":"linear","stops":stops,"opacity":{"tokenId":"t1"}}),
            json!({"type":"image","assetId":"a1","opacity":0.25}),
            json!({"type":"solid","color":"#f00"}),
            json!({"type":"linear","stops":stops}),
        ];
        let styles = paints.iter().enumerate().map(
            |(i, value)| json!({"id":format!("s{i}"),"name":"Own","kind":"fill","value":value}),
        );
        let document = fixture::document(json!({
            "tokens":[{"id":"t1","name":"Half","type":"number","value":0.5}],
            "styles":styles.collect::<Vec<_>>()
        }));
        let registry = Registry::new(document.view().metadata().clone());
        let values = Values {
            registry: &registry,
            theme: "default",
        };
        let known = [Some("50%"), Some("50%"), Some("25%"), Some("100%"), None];
        for (i, (paint, opacity)) in paints.iter().zip(known).enumerate() {
            let own = values.paint(paint).unwrap();
            let style = values.paint(&json!({"styleId":format!("s{i}")})).unwrap();
            assert_eq!(style.opacity.as_deref(), opacity, "{paint}");
            assert_eq!((style.opacity, style.swatch), (own.opacity, own.swatch));
        }
    }

    #[test]
    fn colors_tokens_and_gradients() {
        let registry = registry();
        let values = |theme| Values {
            registry: &registry,
            theme,
        };
        let paint = values("default").paint(&json!("#fafbf680")).unwrap();
        assert_eq!(paint.shown.text, "#FAFBF6");
        assert_eq!(paint.shown.copied(), "#FAFBF680");
        assert_eq!(paint.opacity.unwrap(), "50%");
        assert_eq!(paint.swatch, Some(Swatch::Solid([0xfa, 0xfb, 0xf6, 0x80])));
        for (theme, value, opacity) in
            [("default", "#111111", "100%"), ("dark", "#EEEEEE80", "50%")]
        {
            let paint = values(theme).paint(&json!({"tokenId":"t2"})).unwrap();
            assert_eq!((&*paint.shown.text, paint.shown.copied()), ("Ink", value));
            assert_eq!(paint.shown.note.unwrap(), format!("Ink = {value}"));
            assert_eq!(paint.opacity.unwrap(), opacity);
        }
        let paint = values("default").paint(&json!({"styleId":"s1"})).unwrap();
        assert_eq!(paint.shown.text, "Sky");
        assert_eq!(
            paint.shown.copied(),
            "Linear gradient: 0% #FFFFFF, 100% #111111"
        );
        assert_eq!(
            paint.shown.note.unwrap(),
            "Sky = Linear gradient: 0% #FFFFFF, 100% Ink (#111111)"
        );
        let stops = vec![(0.0, [255; 4]), (1.0, [0x11, 0x11, 0x11, 255])];
        assert_eq!(paint.swatch, Some(Swatch::Gradient(stops)));
        for bad in [json!("red"), json!("#12"), json!("#ééé"), json!(5)] {
            assert_eq!(values("default").paint(&bad), None, "{bad}");
        }
    }
}
