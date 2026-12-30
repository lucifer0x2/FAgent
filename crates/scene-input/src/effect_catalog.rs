//! The effects of the property `effects`: objects whose `type` names the kind. One table feeds the
//! validator and the published `skill://fagent/effects.md`.

#[derive(Debug, Clone, Copy)]
pub struct EffectSpec {
    /// The `type`.
    pub kind: &'static str,
    /// Every key it takes, `type` included.
    pub keys: &'static [&'static str],
    /// It shows what is behind the node in its box, so it needs one: not on text and vectors.
    pub boxes: bool,
    /// What it does and what its keys take.
    pub value: &'static str,
}

pub const EFFECTS: &[EffectSpec] = &[
    EffectSpec {
        kind: "blur",
        keys: &["type", "radius", "angle"],
        boxes: false,
        value: "the layer with all in it, shadows too; `radius` 0..250, or `[start, end]`: it grows along `angle?` (180, down)",
    },
    EffectSpec {
        kind: "backdrop-blur",
        keys: &["type", "radius", "angle"],
        boxes: true,
        value: "what is behind a box, seen through its translucent `fill` (`#ffffff99`); keys as `blur`",
    },
    EffectSpec {
        kind: "glass",
        keys: &[
            "type",
            "radius",
            "refraction",
            "depth",
            "dispersion",
            "splay",
            "lightIntensity",
            "lightAngle",
        ],
        boxes: true,
        value: "what is behind a box, through a pane with a round edge; all optional: `radius` 0..250 (frost, 3), `depth` 0..200 px the edge reaches in (20); 0..1: `refraction` how much that bends (0.8), `dispersion` into colors (0.3), `lightIntensity` (0.8), `splay` how far light spreads (0.2); `lightAngle` it comes from (-45, top left)",
    },
    EffectSpec {
        kind: "texture",
        keys: &["type", "size", "radius"],
        boxes: false,
        value: "the layer moved by noise: bumps of `size` 0.5..100, by `radius` 0..50 px",
    },
    EffectSpec {
        kind: "halftone",
        keys: &["type", "size", "colors"],
        boxes: false,
        value: "the layer in dots every `size` px, larger where darker; `colors?` [dot, between]",
    },
    EffectSpec {
        kind: "dither",
        keys: &["type", "size", "colors"],
        boxes: false,
        value: "the layer in squares of `size` px; `colors?` 2..8, dark to light",
    },
];

/// The effect whose `type` is `kind`.
pub fn effect_spec(kind: &str) -> Option<&'static EffectSpec> {
    EFFECTS.iter().find(|spec| spec.kind == kind)
}
