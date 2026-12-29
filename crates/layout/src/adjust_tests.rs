//! The numbers of `adjust`, which the preview's `adjust.ts` has to give as well.
use crate::{ADJUST_STEPS, Adjust, image_key, image_of};
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("../../../fixtures/adjust.json");

fn adjust(value: Value) -> Adjust {
    serde_json::from_value(value).unwrap()
}

/// Each slider at both ends, and all of them at once.
fn samples() -> Vec<Value> {
    let ends = Adjust::KEYS
        .iter()
        .flat_map(|key| [json!({*key:-1.0}), json!({*key:1.0})]);
    let all = json!({"exposure":0.25,"contrast":0.5,"saturation":-0.375,"temperature":0.75,
        "tint":-0.25,"highlights":-0.5,"shadows":0.625});
    ends.chain([json!({}), all]).collect()
}

/// `WRITE=1` writes the fixture anew, after the formulas have changed in both places.
#[test]
fn the_curves_are_those_of_the_fixture() {
    let entry = |sliders: Value| {
        let curves = adjust(sliders.clone()).curves();
        json!({"adjust":sliders,"channels":curves.channels.map(|c| c.to_vec()),"matrix":curves.matrix})
    };
    let entries: Vec<Value> = samples().into_iter().map(entry).collect();
    if std::env::var_os("WRITE").is_some() {
        let lines: Vec<String> = entries.iter().map(Value::to_string).collect();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/adjust.json");
        std::fs::write(path, format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
        return;
    }
    let known: Vec<Value> = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(known.len(), entries.len());
    let numbers = |v: &Value| -> Vec<f64> {
        let rows = v["channels"]
            .as_array()
            .unwrap()
            .iter()
            .chain(v["matrix"].as_array().unwrap());
        rows.flat_map(|row| row.as_array().unwrap())
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    for (known, entry) in known.iter().zip(&entries) {
        assert_eq!(known["adjust"], entry["adjust"]);
        let pairs = numbers(known).into_iter().zip(numbers(entry));
        assert!(pairs.clone().count() == 3 * (ADJUST_STEPS + 1) + 9);
        for (known, now) in pairs {
            assert!(
                (known - now).abs() < 1e-6,
                "{}: {known} {now}",
                entry["adjust"]
            );
        }
    }
}

#[test]
fn every_slider_does_what_its_name_says() {
    let at =
        |value: Value, channel: usize, step: usize| adjust(value).curves().channels[channel][step];
    let (quarter, middle, bright) = (ADJUST_STEPS / 4, ADJUST_STEPS / 2, ADJUST_STEPS * 7 / 8);
    let plain = |step: usize| step as f32 / ADJUST_STEPS as f32;
    for channel in 0..3 {
        // At 0 a curve is a straight line, to the bit.
        for step in 0..=ADJUST_STEPS {
            assert_eq!(at(json!({}), channel, step), plain(step));
        }
        assert_eq!(at(json!({"exposure":-1}), channel, middle), 0.25);
        assert_eq!(at(json!({"exposure":1}), channel, quarter), 0.5);
        assert_eq!(at(json!({"contrast":1}), channel, middle), 0.5);
        assert_eq!(at(json!({"contrast":1}), channel, quarter), 0.0);
        assert_eq!(at(json!({"contrast":-1}), channel, 0), 0.25);
        // Highlights leave the shadows, and shadows the highlights.
        assert_eq!(
            at(json!({"highlights":-1}), channel, quarter),
            plain(quarter)
        );
        assert!(at(json!({"highlights":-1}), channel, bright) < plain(bright) - 0.1);
        assert_eq!(at(json!({"highlights":-1}), channel, ADJUST_STEPS), 0.75);
        assert_eq!(at(json!({"shadows":1}), channel, 0), 0.25);
        assert_eq!(at(json!({"shadows":1}), channel, bright), plain(bright));
        for slider in Adjust::KEYS {
            for value in [-1.0, -0.5, 0.5, 1.0] {
                let curve = adjust(json!({slider:value})).curves().channels[channel];
                assert!(
                    curve.is_sorted(),
                    "{slider} {value}: a brighter pixel stays brighter"
                );
            }
        }
    }
    let half = |value: Value| [0, 1, 2].map(|channel| at(value.clone(), channel, middle));
    let [r, g, b] = half(json!({"temperature":1}));
    assert!(r > g && g > b, "amber");
    let [r, g, b] = half(json!({"tint":-1}));
    assert!(g > r && g > b, "green");
    // Black and white at the left end.
    let gray = adjust(json!({"saturation":-1})).curves().matrix;
    assert_eq!((gray[0], gray[1]), (gray[1], gray[2]));
    assert!((gray[0].iter().sum::<f32>() - 1.0).abs() < 1e-6);
    let same = adjust(json!({})).curves().matrix;
    assert_eq!(same, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
}

#[test]
fn an_image_is_kept_by_its_asset_and_what_is_done_to_it() {
    let faded = adjust(json!({"saturation":-0.5,"exposure":0.1}));
    let key = image_key("photo", Some(&faded));
    assert_eq!(key, "photo?0.1,0,-0.5,0,0,0,0");
    assert_eq!(image_of(&key), ("photo", Some(faded)));
    assert_eq!(
        (&*image_key("photo", None), image_of("photo")),
        ("photo", ("photo", None))
    );
}
