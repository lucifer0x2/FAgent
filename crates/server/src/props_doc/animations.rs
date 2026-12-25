//! `skill://fagent/animations.md`, rendered from storage's animation key tables.
use super::key_table;
use fagent_storage::{AnimationKey, ANIMATION_KEYS, KEYFRAME_KEYS};
use std::fmt::Write;

pub(super) const URI: &str = "skill://fagent/animations.md";
pub(super) const NAME: &str = "FAgent animations";
pub(super) const KEYS: &[&str] = &["animations"];

pub(super) fn render() -> String {
    let mut out = String::from("# Animations\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(
        "\n## Animations\n\n\
         Author props as the resting state. A key missing from the 0 or 1 keyframe takes the \
         authored value: never repeat it. A lone keyframe without `offset` is the end; write \
         `offset:0` to animate from it.\n",
    );
    table(&mut out, "Animation keys", ANIMATION_KEYS);
    table(&mut out, "Keyframe keys", KEYFRAME_KEYS);
    out.push_str(RULES);
    out
}

const RULES: &str = "\n## Rules\n\n\
- Each property is animated by one animation per node (translateX/Y count as one): to combine a \
load fade with a hover change of the same property, animate a wrapping group. An animation that \
sets both translate axes sets both or neither in every keyframe.\n\
- `on:\"hover\"` has exactly one keyframe (offset omitted or 1) and no iterations, direction or \
fillMode. Give every child that reacts to the same hover region the same `triggerNodeId`.\n\
- On a gradient box animate opacity or transform, not `fill`.\n\n\
```json\n\
{\"name\":\"enter\",\"duration\":400,\"easing\":\"ease-out\",\"keyframes\":[{\"offset\":0,\"opacity\":0,\"translateY\":12}]}\n\
{\"name\":\"lift\",\"on\":\"hover\",\"triggerNodeId\":\"card\",\"duration\":200,\"keyframes\":[{\"scale\":1.02}]}\n\
{\"name\":\"pulse\",\"duration\":800,\"iterations\":\"infinite\",\"direction\":\"alternate\",\"keyframes\":[{\"fill\":{\"tokenId\":\"brand-soft\"}}]}\n\
```\n";

fn table(out: &mut String, title: &str, keys: &[AnimationKey]) {
    write!(out, "\n### {title}\n\n| Key | Value |\n| --- | --- |\n").unwrap();
    for spec in keys {
        writeln!(
            out,
            "| `{}` | {} |",
            spec.key,
            spec.value.replace('|', "\\|")
        )
        .unwrap();
    }
}
