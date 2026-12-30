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

/// A key that every one of them takes besides its own.
pub const OF_ANY: &str = "opacity";
/// One that they take in a list of fills.
pub const IN_A_LIST: &str = "blendMode";

pub const PAINTS: &[PaintSpec] = &[
    PaintSpec {
        kind: "solid",
        keys: &["type", "color"],
        value: "`color`, for a list",
    },
    PaintSpec {
        kind: "linear",
        keys: &["type", "angle", "from", "to", "stops"],
        value: "angle?:180, clockwise from up, like CSS; or from and to [x,y], where the first and last stop are, in parts of the box, -10..10",
    },
    PaintSpec {
        kind: "radial",
        keys: &["type", "center", "radius", "angle", "stops"],
        value: "center?:[0.5,0.5], parts of the box, -10..10; radius? >0..100000 px or [rx,ry] (omitted: farthest-corner ellipse); angle?:0 turns it",
    },
    PaintSpec {
        kind: "conic",
        keys: &["type", "angle", "center", "stops"],
        value: "angle?:0 (up), where it starts, like CSS; center? as radial. Figma's angular",
    },
    PaintSpec {
        kind: "diamond",
        keys: &["type", "center", "radius", "angle", "stops"],
        value: "keys as radial",
    },
    PaintSpec {
        kind: "image",
        keys: &["type", "assetId", "fit", "crop", "scale", "adjust"],
        value: "assetId of an image; fit?:\"cover\", \"contain\", \"fit\" (stretched) or \"tile\" (repeated from the top left); crop? as on image nodes, not for tiles; scale?:1, 0.01..100 or number token, px per image pixel of a tile; adjust? as on image nodes",
    },
    PaintSpec {
        kind: "noise",
        keys: &["type", "size", "density", "colors", "seed"],
        value: "size?:1, 0.5..100 px of a grain; density?:0.5, 0..1; colors?:[\"#000\"], up to 3; seed?",
    },
    PaintSpec {
        kind: "pattern",
        keys: &["type", "nodeId", "scale", "gap", "offset"],
        value: "nodeId of the same root frame or component; scale?; gap? px; offset? \"row\"|\"column\"; opacity 0 hides that node alone",
    },
    PaintSpec {
        kind: "mesh",
        keys: &["type", "points"],
        value: "points 3..16 [x,y,color], parts of the box",
    },
];

/// The paint whose `type` is `kind`.
pub fn paint_spec(kind: &str) -> Option<&'static PaintSpec> {
    PAINTS.iter().find(|spec| spec.kind == kind)
}

impl PaintSpec {
    /// `a linear gradient`, `an image`, `a pattern paint`.
    pub(crate) fn noun(&self) -> String {
        match self.kind {
            "image" => "an image".into(),
            "solid" => "a solid paint".into(),
            "noise" | "pattern" | "mesh" => format!("a {} paint", self.kind),
            kind => format!("a {kind} gradient"),
        }
    }
}
