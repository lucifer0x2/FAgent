//! Authored values as one short line. A token or style shows its name; what it stands for is
//! in the note, and is what a click copies.
use crate::board::Registry;
use serde_json::Value;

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

/// A color, a gradient or a reference to one.
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    pub swatch: Option<Swatch>,
    pub shown: Shown,
    /// The alpha of one color, or the opacity of an entry of a path.
    pub opacity: Option<String>,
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
        self.token(value, |value| Some(decimal(value.as_f64()?) + unit))
    }

    /// A number as it was written, whatever its size: not in pixels.
    pub fn exact(&self, value: &Value) -> Option<Shown> {
        self.token(value, |value| Some((value.as_f64()? + 0.0).to_string()))
    }

    /// 0–1 as a percentage.
    pub fn percent(&self, value: &Value) -> Option<Shown> {
        self.token(value, |value| Some(decimal(value.as_f64()? * 100.0) + "%"))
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

    fn token(&self, value: &Value, show: impl Fn(&Value) -> Option<String>) -> Option<Shown> {
        let Some(id) = reference(value, "tokenId") else {
            return show(value).map(Shown::from);
        };
        let name = self.registry.token(id).map_or(id, |token| &token.name);
        let literal = self.registry.literal(id, self.theme).and_then(show);
        Some(Shown {
            text: name.to_owned(),
            note: literal.as_ref().map(|value| format!("{name} = {value}")),
            value: literal,
        })
    }

    pub fn paint(&self, value: &Value) -> Option<Paint> {
        // Only a vector can say so.
        if value == "none" {
            return Some(Paint {
                swatch: None,
                shown: "None".into(),
                opacity: None,
            });
        }
        if let Some(gradient) = self.gradient(value) {
            return Some(gradient);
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
        // A style may be a gradient, which it shows under its own name.
        let style = reference(value, "styleId").and_then(|id| self.registry.style(id));
        let gradient = style.and_then(|style| self.gradient(&style.value));
        let (swatch, value, meaning) = match (color, gradient) {
            (Some(color), _) => {
                let value = hex(color);
                (Some(Swatch::Solid(color)), Some(value.clone()), Some(value))
            }
            (None, Some(gradient)) => {
                let Shown { value, note, .. } = gradient.shown;
                (gradient.swatch, value, note)
            }
            (None, None) => (None, None, None),
        };
        Some(Paint {
            swatch,
            shown: Shown {
                text: name.to_owned(),
                value,
                note: meaning.map(|meaning| format!("{name} = {meaning}")),
            },
            opacity: color.map(alpha),
        })
    }

    fn gradient(&self, value: &Value) -> Option<Paint> {
        let kind = value.get("type")?.as_str()?;
        let stops = value.get("stops")?.as_array()?;
        let mut colors = Vec::with_capacity(stops.len());
        let (mut values, mut notes) = (Vec::new(), Vec::new());
        for stop in stops {
            let (at, color) = (stop.get(0)?.as_f64()?, stop.get(1)?);
            let shown = self.paint(color)?.shown;
            let place = decimal(at * 100.0);
            values.push(format!("{place}% {}", shown.copied()));
            notes.push(format!("{place}% {}", shown.spelled()));
            colors.push((at as f32, self.color(color)?));
        }
        let text = format!("{} gradient", words(kind));
        let shape = gradient_shape(value);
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

/// Where a gradient runs, as far as it says so: ` 90°`, ` 120 × 80 px at 30% 20%`.
fn gradient_shape(value: &Value) -> String {
    let pair = |value: &Value, scale: f64| {
        let at = |index: usize| Some(decimal(value.get(index)?.as_f64()? * scale));
        Some((at(0)?, at(1)?))
    };
    let angle = value.get("angle").and_then(Value::as_f64);
    let radius = value
        .get("radius")
        .and_then(|radius| match radius.as_f64() {
            Some(radius) => Some(format!(" {} px", decimal(radius))),
            None => pair(radius, 1.0).map(|(x, y)| format!(" {x} × {y} px")),
        });
    // Parts of the node's bounds.
    let center = value.get("center").and_then(|center| pair(center, 100.0));
    [
        angle.map(|angle| format!(" {}°", decimal(angle))),
        radius,
        center.map(|(x, y)| format!(" at {x}% {y}%")),
    ]
    .into_iter()
    .flatten()
    .collect()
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
    use serde_json::json;

    fn registry() -> Registry {
        let parse = |value: Value| serde_json::from_value(value).unwrap();
        Registry::new(
            vec![
                parse(json!({"id":"t1","name":"space/4","type":"dimension","value":16})),
                parse(json!({"id":"t2","name":"Ink","type":"color",
                    "value":{"default":"#111","themes":{"dark":"#eeeeee80"}}})),
            ],
            vec![
                serde_json::from_value(json!({"id":"s1","name":"Sky","kind":"fill",
                "value":{"type":"linear","stops":[[0,"#fff"],[1,{"tokenId":"t2"}]]}}))
                .unwrap(),
            ],
            Vec::new(),
        )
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
        ] {
            assert_eq!(copied(value), format!("{expected}: {stops}"));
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
