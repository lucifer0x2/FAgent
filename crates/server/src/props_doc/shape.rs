//! `skill://fagent/shape.md`: how a node is turned, mirrored and repeated.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/shape.md";
pub(super) const NAME: &str = "FAgent turns and copies";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["rotate", "flip", "repeat"];

pub(super) fn render() -> String {
    let mut out = String::from("# Turns and copies\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(TURNS);
    out
}

/// The limits are those of `layout/src/model/turn.rs`.
const TURNS: &str = "\n\
For every layer but a frame on a page. Layout, `bounds` and `hug` are those of the upright node, so leave \
room for its corners. Children, shadows and effects turn along. In CSS `rotate: 30deg; scale: -1 1` (`x`); an \
exported node is upright and once.\n\n\
`repeat` is `{\"type\":\"linear\",\"count\":5,\"offset\":[24,0]}`, px from one to the next, or \
`{\"type\":\"radial\",\"count\":12,\"center\":[0.5,0.5]}` in parts of the box, once around unless `angle` gives the \
degrees to the next. `count` 2..100 has the node itself. Copies are no nodes: they take no space, have no IDs and are \
under the `rotate`, `opacity`, `mask` and `effects` of the node. In code: a loop.\n\n\
All repeats of a root frame paint at most 2000 nodes more than it has: each node in one counts, and repeats in \
repeats multiply. Nothing in them has a backdrop effect. What blends in a turned or repeated node ends there.\n";

#[cfg(test)]
mod tests {
    #[test]
    fn the_document_has_the_limits_of_a_repeat() {
        let text = super::render();
        let (most, copied) = (fagent_layout::MAX_REPEATS, fagent_layout::MAX_COPIED_NODES);
        assert!(text.contains(&format!("`count` 2..{most}")));
        assert!(text.contains(&format!("at most {copied} nodes more")));
    }
}
