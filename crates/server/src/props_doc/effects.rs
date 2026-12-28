//! `skill://fagent/effects.md`: the paints beyond a solid color, the limits of shadow layers, and
//! the place for every effect a node can have. The kinds come from the validator's table, so they
//! are the ones a commit accepts.
use fagent_storage::PAINTS;
use std::fmt::Write;

pub(super) const URI: &str = "skill://fagent/effects.md";
pub(super) const NAME: &str = "FAgent paints and effects";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &[];

pub(super) fn render() -> String {
    let mut out = String::from(
        "# Paints and effects\n\n\
         ## Paints\n\n\
         A box's `fill` that is no solid color is an object with a `type`:\n\n\
         | Type | Keys |\n| --- | --- |\n",
    );
    for spec in PAINTS {
        writeln!(out, "| `{}` | {} |", spec.kind, spec.value).unwrap();
    }
    out.push_str(REST);
    out
}

const REST: &str = "\n\
`stops`: 2..16 `[position, color]`, positions 0..1 in order, colors hex or `{\"tokenId\"}`.\n\n\
## Shadow layers\n\n\
`x`, `y` -10000..10000 and `spread` -1000..1000 take number tokens, `blur` 0..1000 dimension \
tokens, `color` a solid hex, color token or solid fill style.\n";
