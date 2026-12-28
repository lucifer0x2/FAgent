//! `props.animations` (docs/SERVER-OPERATIONS.md, "Declared animations") as rows.
use super::{
    sheet::Row,
    value::{decimal, only, rounded, words, Shown, Values},
};
use crate::board::Document;
use serde_json::{json, Map, Value};

/// One authored animation.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    pub name: Shown,
    /// What starts it.
    pub trigger: String,
    pub rows: Vec<Row>,
}

/// The properties a keyframe may set: key, label and resting value.
const TRACKS: [(&str, &str, f64); 5] = [
    ("opacity", "Opacity", 1.0),
    ("translateX", "Move X", 0.0),
    ("translateY", "Move Y", 0.0),
    ("scale", "Scale", 1.0),
    ("rotate", "Rotate", 0.0),
];

/// What an animation and a keyframe may say.
const KEYS: [&str; 10] = [
    "name",
    "on",
    "triggerNodeId",
    "duration",
    "delay",
    "easing",
    "iterations",
    "direction",
    "fillMode",
    "keyframes",
];
const FRAME_KEYS: [&str; 8] = [
    "offset",
    "easing",
    "fill",
    "opacity",
    "translateX",
    "translateY",
    "scale",
    "rotate",
];

/// `None` when the value is not a list of animations, or says something that is not known here.
pub fn motions(
    value: &Value,
    props: &Map<String, Value>,
    document: &Document,
    values: Values<'_>,
) -> Option<Vec<Motion>> {
    let read = |animation| motion(animation, props, document, values);
    value.as_array()?.iter().map(read).collect()
}

fn motion(
    animation: &Value,
    props: &Map<String, Value>,
    document: &Document,
    values: Values<'_>,
) -> Option<Motion> {
    let text = |key: &str| animation.get(key).and_then(Value::as_str);
    let name = text("name")?;
    let frames = animation.get("keyframes")?.as_array()?;
    only(animation.as_object()?, &KEYS)?;
    for frame in frames {
        only(frame.as_object()?, &FRAME_KEYS)?;
    }
    let mut rows = Vec::new();
    let mut row = |label: &str, value: Option<Shown>| {
        rows.extend(value.map(|value| Row::value(label, value)));
    };
    if let Some(source) = text("triggerNodeId") {
        let name = document.node(source).map_or(source, |node| node.name());
        row("Trigger", Some(name.into()));
    }
    let time = |key: &str| values.number(animation.get(key)?, " ms");
    row("Duration", time("duration"));
    row("Delay", time("delay"));
    row("Easing", text("easing").map(easing));
    row("Repeat", animation.get("iterations").and_then(repeat));
    row("Direction", text("direction").map(|v| words(v).into()));
    row("Fill mode", text("fillMode").map(|v| words(v).into()));
    let offsets = offsets(frames);
    for (key, label, rest) in TRACKS {
        let rest = match key {
            "opacity" => props.get(key).cloned(),
            _ => None,
        }
        .unwrap_or(json!(rest));
        let show = |value: &Value| match key {
            "opacity" => values.percent(value),
            "translateX" | "translateY" => values.number(value, " px"),
            "rotate" => values.number(value, "°"),
            _ => values.number(value, ""),
        };
        rows.extend(track(label, key, frames, &offsets, show(&rest), show));
    }
    // The alpha has no column here, so a color without a name shows it itself.
    let show = |value: &Value| match values.paint(value)?.shown {
        Shown {
            value: Some(color),
            note: None,
            ..
        } => Some(color.into()),
        shown => Some(shown),
    };
    let rest = props.get("fill").and_then(show);
    rows.extend(track("Fill", "fill", frames, &offsets, rest, show));
    let title = words(name);
    Some(Motion {
        name: Shown {
            value: (title != name).then(|| name.to_owned()),
            ..title.into()
        },
        trigger: format!("On {}", text("on").unwrap_or("load")),
        rows,
    })
}

/// What one property goes through. Where a keyframe at 0 or 1 is missing, the resting value
/// takes its place, as it does when the animation plays.
fn track(
    label: &str,
    key: &str,
    frames: &[Value],
    offsets: &[f64],
    rest: Option<Shown>,
    show: impl Fn(&Value) -> Option<Shown>,
) -> Option<Row> {
    let mut steps: Vec<(f64, Shown, Option<&str>)> = frames
        .iter()
        .zip(offsets)
        .filter_map(|(frame, at)| {
            let easing = frame.get("easing").and_then(Value::as_str);
            Some((*at, show(frame.get(key)?)?, easing))
        })
        .collect();
    let (first, last) = (steps.first()?.0, steps.last()?.0);
    if let Some(rest) = rest {
        if first > 0.0 {
            steps.insert(0, (0.0, rest.clone(), None));
        }
        if last < 1.0 {
            steps.push((1.0, rest, None));
        }
    }
    let lines: Vec<_> = steps
        .iter()
        .map(|(at, value, easing)| {
            let easing = easing.map_or(String::new(), |easing| format!(", {easing}"));
            format!("{}%: {}{easing}", decimal(at * 100.0), value.spelled())
        })
        .collect();
    Some(Row::Change {
        label: label.into(),
        steps: steps.into_iter().map(|(_, value, _)| value).collect(),
        note: lines.join("\n"),
    })
}

/// Keyframe offsets with the omitted ones spread evenly, as the Web Animations API does.
fn offsets(frames: &[Value]) -> Vec<f64> {
    let count = frames.len();
    let mut known: Vec<Option<f64>> = frames
        .iter()
        .map(|frame| frame.get("offset").and_then(Value::as_f64))
        .collect();
    if let Some(last) = known.last_mut() {
        last.get_or_insert(1.0);
    }
    if count > 1 {
        known[0].get_or_insert(0.0);
    }
    let mut from = 0;
    (0..count)
        .map(|index| {
            if let Some(offset) = known[index] {
                from = index;
                return offset;
            }
            let to = (index..count)
                .find(|at| known[*at].is_some())
                .unwrap_or(index);
            let (start, end) = (known[from].unwrap_or(0.0), known[to].unwrap_or(1.0));
            start + (end - start) * (index - from) as f64 / (to - from).max(1) as f64
        })
        .collect()
}

fn easing(name: &str) -> Shown {
    if name.contains('(') {
        name.into()
    } else {
        words(name).into()
    }
}

fn repeat(value: &Value) -> Option<Shown> {
    if value == "infinite" {
        return Some("Forever".into());
    }
    let count = value.as_f64()?;
    let times = if count == 1.0 { "time" } else { "times" };
    Some(rounded(count, &format!(" {times}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(animations: Value, props: Value) -> Vec<Motion> {
        let document = crate::tab::fixture::document(serde_json::json!({}));
        let values = Values {
            registry: document.registry(),
            theme: "default",
        };
        motions(&animations, props.as_object().unwrap(), &document, values).unwrap()
    }

    fn steps(motion: &Motion, wanted: &str) -> Vec<String> {
        let found = motion.rows.iter().find_map(|row| match row {
            Row::Change { label, steps, .. } if label == wanted => {
                Some(steps.iter().map(|step| step.text.clone()).collect())
            }
            _ => None,
        });
        found.unwrap()
    }

    #[test]
    fn a_fade_reads_as_the_design_shows_it() {
        let read = read(
            json!([{"name":"fade-in","duration":300,"easing":"ease-out",
                "keyframes":[{"opacity":0},{"opacity":1}]}]),
            json!({}),
        );
        let [motion] = read.as_slice() else {
            panic!("one animation")
        };
        assert_eq!(
            (&*motion.name.text, motion.name.copied()),
            ("Fade in", "fade-in")
        );
        assert_eq!(motion.trigger, "On load");
        assert_eq!(motion.rows[0], Row::value("Duration", "300 ms"));
        assert_eq!(motion.rows[1], Row::value("Easing", "Ease out"));
        assert_eq!(steps(motion, "Opacity"), ["0%", "100%"]);
        assert_eq!(motion.rows.len(), 3, "nothing that was not authored");
    }

    #[test]
    fn missing_keyframes_take_the_resting_value() {
        let read = read(
            json!([
                {"name":"lift","on":"hover","duration":160,
                 "keyframes":[{"translateY":-4,"opacity":1,"fill":"#ffffff80"}]},
                {"name":"pulse","on":"click","duration":900,"iterations":"infinite",
                 "keyframes":[{"scale":1},{"scale":1.2,"easing":"linear"},{"scale":1}]},
                {"name":"late","duration":100,"keyframes":[{"offset":0.5,"rotate":90}]}
            ]),
            json!({"opacity":0.4,"fill":"#000000"}),
        );
        assert_eq!(read[0].trigger, "On hover");
        assert_eq!(steps(&read[0], "Opacity"), ["40%", "100%"]);
        assert_eq!(steps(&read[0], "Move Y"), ["0 px", "-4 px"]);
        assert_eq!(steps(&read[0], "Fill"), ["#000000", "#FFFFFF80"]);
        assert_eq!(steps(&read[1], "Scale"), ["1", "1.2", "1"]);
        let Some(Row::Change { note, .. }) = read[1].rows.last() else {
            panic!("the scale comes last")
        };
        assert_eq!(note, "0%: 1\n50%: 1.2, linear\n100%: 1");
        assert_eq!(steps(&read[2], "Rotate"), ["0°", "90°", "0°"]);
    }

    #[test]
    fn omitted_offsets_spread_between_the_authored_ones() {
        let frames = [
            json!({}),
            json!({}),
            json!({"offset":0.8}),
            json!({}),
            json!({}),
        ];
        let spread = offsets(&frames);
        for (got, expected) in spread.iter().zip([0.0, 0.4, 0.8, 0.9, 1.0]) {
            assert!((got - expected).abs() < 1e-9, "{spread:?}");
        }
        assert_eq!(offsets(&[json!({})]), [1.0], "a lone keyframe is the end");
    }
}
