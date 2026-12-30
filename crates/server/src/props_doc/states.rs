//! `skill://fagent/states.md`: the visual variants of a node.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/states.md";
pub(super) const NAME: &str = "FAgent interaction states";
pub(super) const KEYS: &[&str] = &["states"];

pub(super) fn render() -> String {
    let mut out = String::from("# Interaction states\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(RULES);
    out
}

const RULES: &str = "\n\
- Example: `{\"hover\":{\"fill\":\"#1D4ED8\"},\"disabled\":{\"opacity\":0.5}}`, with the same token and \
style references as resting props. No state inherits another or changes children or font weight.\n\
- `update_node` replaces the entire `states` object (`merge:true` patches it); `{}` clears it.\n\
- State strokes paint after layout, even inside ones: only resting borders reserve space. A \
state's `fill`, `shadow`, `stroke` or `effects` replaces the whole resting list; `[]` clears them. On a `vector` a \
`stroke` patches the resting one.\n\
- Hover motion is `animations` with `on:\"hover\"` and one keyframe, not a state: there is no `to` \
property or implicit `states.hover` target.\n\
- Check with `render_frame` `state`: it shows one state on every node that declares it. \
`get_design_context` `statesMode:\"resolved\"` returns `resolvedStates`. In the HTML preview what is \
pressed is hovered too: a `pressed` that only repeats a resting value, or clears what `hover` alone \
has, keeps the look of `hover` there.\n";
