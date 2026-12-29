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
        keys: &["type", "radius"],
        boxes: false,
        value: "the layer with all in it, shadows too; `radius` 0..250",
    },
    EffectSpec {
        kind: "backdrop-blur",
        keys: &["type", "radius"],
        boxes: true,
        value: "what is behind a box, seen through its translucent `fill` (`#ffffff99`); `radius` 0..250",
    },
];

/// The effect whose `type` is `kind`.
pub fn effect_spec(kind: &str) -> Option<&'static EffectSpec> {
    EFFECTS.iter().find(|spec| spec.kind == kind)
}
