//! A fill keyframe animates a solid color under the resting paint (CSS `background-color`
//! beneath `background-image`), so a resting gradient or image would hide it. Checked on resolved
//! props, where an authored paint and one from a fill style (`styleId`) look the same.
//! Color tokens and themes are solid-only, so they never turn a resting fill into another paint.
use crate::{error::*, paint_catalog::paint_spec};
use serde_json::{Map, Value};

pub(super) fn check_animated_fill(props: &Map<String, Value>) -> Result<()> {
    let Some(paint) = props.get("fill").and_then(over_a_color) else {
        return Ok(());
    };
    let Some(animations) = props.get("animations").and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, animation) in animations.iter().enumerate() {
        let frames = animation.get("keyframes").and_then(Value::as_array);
        if let Some(j) = frames.and_then(|f| f.iter().position(|k| k.get("fill").is_some())) {
            return Err(StorageError::validation(
                &format!("props.animations[{i}].keyframes[{j}].fill"),
                &format!(
                    "Fill animation requires a solid resting fill; this node's fill is {}, which would hide the animated color. Make the resting fill solid, or animate opacity/transform instead",
                    paint
                ),
            ));
        }
    }
    Ok(())
}

/// What `fill` is, if not one color that an animation can change.
fn over_a_color(fill: &Value) -> Option<String> {
    if fill.is_array() {
        return Some("a list".into());
    }
    let spec = paint_spec(fill.get("type")?.as_str()?)?;
    (spec.kind != "solid").then(|| spec.noun())
}
