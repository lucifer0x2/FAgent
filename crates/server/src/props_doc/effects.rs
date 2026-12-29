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
         A `fill` of a box or a vector that is no solid color is an object with a `type`:\n\n\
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
In CSS: `conic` is `conic-gradient(from <angle>deg at <center>, …)`; `image` is \
`background-image` with `background-size` `cover`, `contain`, `100% 100%` (`fit`) or the \
image's size × `scale` (`tile`, repeated); a `radial` with `angle` and `diamond` need an SVG.\n\n\
`radial` with `angle`, `linear` with `from`, `conic`, `diamond` and `image` are left out by \
Chromium exports (`CANVAS_NOT_DRAWN`). SVG files draw a `conic` in 64 steps \
(`SVG_PAINT_APPROXIMATED`).\n\n\
## Shadow layers\n\n\
`x`, `y` -10000..10000 and `spread` -1000..1000 take number tokens, `blur` 0..1000 dimension \
tokens, `color` a solid hex, color token or solid fill style.\n";

#[cfg(test)]
mod tests {
    /// The capabilities only point here, so what a consumer leaves out of a paint is told here.
    #[test]
    fn the_document_names_every_kind_and_what_exports_do_not_draw() {
        let text = super::render();
        for spec in fagent_storage::PAINTS {
            assert!(text.contains(&format!("| `{}` |", spec.kind)));
        }
        for code in ["CANVAS_NOT_DRAWN", "SVG_PAINT_APPROXIMATED"] {
            assert!(text.contains(code), "{code}");
        }
    }
}
