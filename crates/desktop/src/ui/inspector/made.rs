//! Paints and effects that are made textures: what their keys say in a line.
use super::sheet::Row;
use super::value::{only, percents, words, Paint, Shown, Swatch, Values};
use serde_json::{Map, Value};

/// What a paint says: spelled out, and as it is copied.
type Said = (String, String);

impl Values<'_> {
    /// `value`, a paint of the type `kind`; `None` for a type or a key that is not known here.
    pub(super) fn made(&self, kind: &str, value: &Value) -> Option<Paint> {
        let own = value.as_object()?;
        let mut swatch = None;
        let mut said: Vec<Said> = Vec::new();
        let mut add = |shown: Option<Shown>, before: &str| {
            let shown = shown?;
            let copied = format!("{before}{}", shown.copied());
            said.push((format!("{before}{}", shown.spelled()), copied));
            Some(())
        };
        match kind {
            "noise" => {
                only(own, &["type", "size", "density", "colors", "seed"])?;
                if let Some(size) = own.get("size") {
                    add(self.number(size, " px"), "")?;
                }
                if let Some(density) = own.get("density") {
                    add(self.percent(density), "")?;
                }
                for color in own
                    .get("colors")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    add(Some(self.one_color(color)?.shown), "")?;
                }
                if let Some(seed) = own.get("seed") {
                    add(self.exact(seed), "seed ")?;
                }
            }
            "pattern" => {
                only(own, &["type", "nodeId", "scale", "gap", "offset"])?;
                add(Some(own.get("nodeId")?.as_str()?.into()), "of ")?;
                if let Some(scale) = own.get("scale") {
                    add(self.percent(scale), "at ")?;
                }
                if let Some(gap) = own.get("gap") {
                    add(self.number(gap, " px"), "gap ")?;
                }
                if let Some(offset) = own.get("offset") {
                    add(Some(offset.as_str()?.into()), "offset by ")?;
                }
            }
            "mesh" => {
                only(own, &["type", "points"])?;
                let mut colors = Vec::new();
                for point in own.get("points")?.as_array()? {
                    let [x, y, color] = point.as_array()?.as_slice() else {
                        return None;
                    };
                    let place = [x, y].map(|v| v.as_f64().map(percents));
                    let place = format!("{}% {}% ", place[0]?, place[1]?);
                    let paint = self.one_color(color)?;
                    if let Some(Swatch::Solid(color)) = &paint.swatch {
                        colors.push(*color);
                    }
                    add(Some(paint.shown), &place)?;
                }
                let last = colors.len().max(2) - 1;
                let even = colors.into_iter().enumerate();
                let even = even.map(|(i, color)| (i as f32 / last as f32, color));
                swatch = Some(Swatch::Gradient(even.collect()));
            }
            _ => return None,
        }
        let text = words(kind);
        let whole = |parts: Vec<&str>| match parts.is_empty() {
            true => text.clone(),
            false => format!("{text}: {}", parts.join(", ")),
        };
        Some(Paint {
            swatch,
            shown: Shown {
                value: Some(whole(said.iter().map(|said| &*said.1).collect())),
                note: Some(whole(said.iter().map(|said| &*said.0).collect())),
                text,
            },
            opacity: None,
        })
    }
}

/// The rows of a texture, a halftone or a dither.
pub fn effect(values: Values<'_>, kind: &str, own: &Map<String, Value>) -> Option<Vec<Row>> {
    let (label, keys): (_, &[&str]) = match kind {
        "texture" => ("Texture", &["type", "size", "radius"]),
        "halftone" => ("Halftone", &["type", "size", "colors"]),
        "dither" => ("Dither", &["type", "size", "colors"]),
        _ => return None,
    };
    only(own, keys)?;
    let mut rows = vec![Row::value(label, values.number(own.get("size")?, " px")?)];
    if let Some(radius) = own.get("radius") {
        rows.push(Row::value("Radius", values.number(radius, " px")?));
    }
    for color in own
        .get("colors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        rows.push(Row::Paint {
            label: "Color".into(),
            paint: values.one_color(color)?,
        });
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Registry;
    use crate::tab::fixture;
    use serde_json::json;

    /// A commit refuses them, but a project may be damaged.
    #[test]
    fn a_style_that_needs_itself_is_shown_as_written() {
        let named = |id: &str| json!({ "styleId": id });
        let style = |id: &str, value: Value| json!({"id":id,"name":id,"kind":"fill","value":value});
        let solid = |color: Value| json!({"type":"solid","color":color,"opacity":0.5});
        let document = fixture::document(json!({"tokens":[],"styles":[
            style("grain", json!({"type":"noise","colors":[named("grain")]})),
            style("net", json!({"type":"mesh","points":[[0,0,named("net")],[1,0,"#000"],[0,1,"#f00"]]})),
            style("a", solid(named("b"))),
            style("b", solid(named("a"))),
            style("faint", solid(json!("#f00"))),
            style("plain", json!("#0f0")),
        ]}));
        let registry = Registry::new(document.view().metadata().clone());
        let values = Values {
            registry: &registry,
            theme: "default",
        };
        for id in ["grain", "net", "a", "b"] {
            let shown = values.paint(&named(id)).unwrap().shown;
            assert_eq!((&*shown.text, &shown.value), (id, &None));
            let noise = json!({"type":"noise","colors":[named(id)]});
            assert_eq!(values.paint(&noise), None, "{id}");
            let dots = json!({"type":"halftone","size":4,"colors":[named(id)]});
            assert!(effect(values, "halftone", dots.as_object().unwrap()).is_none());
        }
        let noise = json!({"type":"noise","colors":[named("faint"), named("plain")]});
        let shown = values.paint(&noise).unwrap().shown;
        assert_eq!(shown.copied(), "Noise: #FF0000, #00FF00");
    }

    #[test]
    fn a_made_paint_says_what_it_is_made_of() {
        let document = fixture::document(json!({
            "tokens":[{"id":"t1","name":"Grain","type":"dimension","value":2}],"styles":[]
        }));
        let registry = Registry::new(document.view().metadata().clone());
        let values = Values {
            registry: &registry,
            theme: "default",
        };
        for (paint, copied) in [
            (json!({"type":"noise"}), "Noise"),
            (
                json!({"type":"noise","size":{"tokenId":"t1"},"density":0.3,"colors":["#fff"],"seed":4}),
                "Noise: 2 px, 30%, #FFFFFF, seed 4",
            ),
            (
                json!({"type":"pattern","nodeId":"dots","scale":0.5,"gap":4,"offset":"row"}),
                "Pattern: of dots, at 50%, gap 4 px, offset by row",
            ),
            (
                json!({"type":"mesh","points":[[0,0,"#fff"],[1,0.5,"#000"],[0,1,"#f00"]]}),
                "Mesh: 0% 0% #FFFFFF, 100% 50% #000000, 0% 100% #FF0000",
            ),
        ] {
            let shown = values.paint(&paint).unwrap().shown;
            assert_eq!(shown.copied(), copied);
        }
        let faded = json!({"type":"noise","opacity":0.4,"blendMode":"multiply"});
        assert_eq!(values.paint(&faded).unwrap().opacity.unwrap(), "40%");
        for unknown in [
            json!({"type":"noise","angle":4}),
            json!({"type":"mesh"}),
            json!({"type":"pattern","nodeId":4}),
        ] {
            assert_eq!(values.paint(&unknown), None, "{unknown}");
        }
    }
}
