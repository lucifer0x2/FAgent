//! Authored values as one short line. A token or style shows its name; what it stands for is
//! in the note.
use crate::board::Registry;
use serde_json::Value;

/// A value, and more about it for whoever points at it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    pub note: Option<String>,
}

impl From<String> for Shown {
    fn from(text: String) -> Self {
        Self { text, note: None }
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
    pub text: String,
    /// The alpha of one color.
    pub opacity: Option<String>,
    pub note: Option<String>,
}

pub type Rgba = [u8; 4];

#[derive(Debug, Clone, PartialEq)]
pub enum Swatch {
    Solid(Rgba),
    /// Positions 0–1, first to last.
    Gradient(Vec<(f32, Rgba)>),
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
        let notes: Vec<_> = shown.iter().filter_map(|part| part.note.clone()).collect();
        let parts: Vec<_> = shown.iter().map(|part| part.text.as_str()).collect();
        Some(Shown {
            text: parts.join(", ") + " px",
            note: (!notes.is_empty()).then(|| notes.join("\n")),
        })
    }

    fn token(&self, value: &Value, show: impl Fn(&Value) -> Option<String>) -> Option<Shown> {
        let Some(id) = reference(value, "tokenId") else {
            return show(value).map(Shown::from);
        };
        let name = self.registry.token(id).map_or(id, |token| &token.name);
        let literal = self.registry.literal(id, self.theme).and_then(show);
        Some(Shown {
            text: name.to_owned(),
            note: literal.map(|literal| format!("{name} = {literal}")),
        })
    }

    pub fn paint(&self, value: &Value) -> Option<Paint> {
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
            return Some(Paint {
                swatch: Some(Swatch::Solid(color)),
                text: hex(color),
                opacity: Some(alpha(color)),
                note: None,
            });
        };
        // A style may be a gradient, which it shows under its own name.
        let style = reference(value, "styleId").and_then(|id| self.registry.style(id));
        let gradient = style.and_then(|style| self.gradient(&style.value));
        let (swatch, meaning) = match (color, gradient) {
            (Some(color), _) => (Some(Swatch::Solid(color)), Some(hex(color))),
            (None, Some(gradient)) => (gradient.swatch, gradient.note),
            (None, None) => (None, None),
        };
        Some(Paint {
            swatch,
            text: name.to_owned(),
            opacity: color.map(alpha),
            note: meaning.map(|meaning| format!("{name} = {meaning}")),
        })
    }

    fn gradient(&self, value: &Value) -> Option<Paint> {
        let kind = value.get("type")?.as_str()?;
        let stops = value.get("stops")?.as_array()?;
        let mut colors = Vec::with_capacity(stops.len());
        let mut lines = Vec::with_capacity(stops.len());
        for stop in stops {
            let (at, color) = (stop.get(0)?.as_f64()?, stop.get(1)?);
            let shown = self.paint(color)?;
            lines.push(format!("{}% {}", decimal(at * 100.0), shown.text));
            colors.push((at as f32, self.color(color)?));
        }
        let angle = value.get("angle").and_then(Value::as_f64);
        let turn = angle.map_or(String::new(), |angle| format!(" {}°", decimal(angle)));
        let kind = words(kind);
        Some(Paint {
            swatch: Some(Swatch::Gradient(colors)),
            text: format!("{kind} gradient"),
            opacity: None,
            note: Some(format!("{kind} gradient{turn}: {}", lines.join(", "))),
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

fn hex([r, g, b, _]: Rgba) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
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
        assert_eq!(token.note.unwrap(), "space/4 = 16 px");
        let gone = values.size(&json!({"tokenId":"gone"})).unwrap();
        assert_eq!((gone.text.as_str(), gone.note), ("gone", None));
        let sides = values.pixels(&json!([8, {"tokenId":"t1"}])).unwrap();
        assert_eq!(sides.text, "8, space/4 px");
        assert_eq!(values.percent(&json!(0.125)).unwrap().text, "12.5%");
        assert_eq!(decimal(-0.001), "0");
    }

    #[test]
    fn colors_tokens_and_gradients() {
        let registry = registry();
        let values = |theme| Values {
            registry: &registry,
            theme,
        };
        let paint = values("default").paint(&json!("#fafbf680")).unwrap();
        assert_eq!(paint.text, "#FAFBF6");
        assert_eq!(paint.opacity.unwrap(), "50%");
        assert_eq!(paint.swatch, Some(Swatch::Solid([0xfa, 0xfb, 0xf6, 0x80])));
        for (theme, note, opacity) in [
            ("default", "Ink = #111111", "100%"),
            ("dark", "Ink = #EEEEEE", "50%"),
        ] {
            let paint = values(theme).paint(&json!({"tokenId":"t2"})).unwrap();
            assert_eq!(paint.text, "Ink");
            assert_eq!(paint.note.unwrap(), note);
            assert_eq!(paint.opacity.unwrap(), opacity);
        }
        let paint = values("default").paint(&json!({"styleId":"s1"})).unwrap();
        assert_eq!(paint.text, "Sky");
        assert_eq!(
            paint.note.unwrap(),
            "Sky = Linear gradient: 0% #FFFFFF, 100% Ink"
        );
        let stops = vec![(0.0, [255; 4]), (1.0, [0x11, 0x11, 0x11, 255])];
        assert_eq!(paint.swatch, Some(Swatch::Gradient(stops)));
        for bad in [json!("red"), json!("#12"), json!("#ééé"), json!(5)] {
            assert_eq!(values("default").paint(&bad), None, "{bad}");
        }
    }
}
