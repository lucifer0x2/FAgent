//! The paints that are more than a solid color: objects whose `type` names the kind. One table
//! feeds the validator and the published `skill://fagent/effects.md`.

#[derive(Debug, Clone, Copy)]
pub struct PaintSpec {
    /// The `type`.
    pub kind: &'static str,
    /// Every key it takes, `type` included.
    pub keys: &'static [&'static str],
    /// What those of its own take; `stops` are explained once for all gradients.
    pub value: &'static str,
}

pub const PAINTS: &[PaintSpec] = &[
    PaintSpec {
        kind: "linear",
        keys: &["type", "angle", "stops"],
        value: "angle?:180, -360..360 degrees clockwise from up, like CSS",
    },
    PaintSpec {
        kind: "radial",
        keys: &["type", "center", "radius", "stops"],
        value: "center?:[0.5,0.5], parts of the box, -10..10; radius? >0..100000 px or [rx,ry] (omitted: farthest-corner ellipse)",
    },
];

/// The paint whose `type` is `kind`.
pub fn paint_spec(kind: &str) -> Option<&'static PaintSpec> {
    PAINTS.iter().find(|spec| spec.kind == kind)
}
