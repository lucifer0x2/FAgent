//! The properties that change how a node is painted and nothing else. One row each says how its
//! references resolve and what a resolved value may be, for the node itself and for its
//! interaction states alike.
use super::{scope::Resolver, values::*, vector};
use crate::{error::*, model::NodeKind, props_catalog::prop_spec};
use serde_json::Value;

pub(super) struct Look {
    pub key: &'static str,
    /// Puts literals in the place of tokens and styles. A malformed value is left for `check`.
    pub resolve: fn(&Resolver<'_>, &mut Value, &NodeKind) -> Result<()>,
    pub check: fn(&Value, &NodeKind) -> Result<()>,
    /// Whether an interaction state may set it, on the kinds that take it at rest.
    pub states: bool,
}

const LOOKS: &[Look] = &[
    Look {
        key: "fill",
        resolve: |r, v, kind| {
            if !(*kind == NodeKind::Vector && vector::is_none(v)) {
                *v = r.resolve_fill(v, "fill")?;
            }
            Ok(())
        },
        check: |v, kind| match kind {
            NodeKind::Vector if vector::is_none(v) => Ok(()),
            kind => super::paint::check_fill(v, "fill", kind),
        },
        states: true,
    },
    Look {
        key: "opacity",
        resolve: |r, v, _| {
            if v.is_object() {
                *v = r.resolve_value(v, "number")?;
            }
            Ok(())
        },
        check: |v, _| number(v, 0., 1., "opacity"),
        states: true,
    },
    Look {
        key: "radius",
        resolve: |r, v, _| r.resolve_quad(v, "dimension", "radius"),
        check: |v, _| super::quad::radius(v),
        states: true,
    },
    Look {
        key: "cornerSmoothing",
        resolve: |r, v, _| {
            if v.is_object() {
                *v = r.resolve_value(v, "number")?;
            }
            Ok(())
        },
        check: |v, _| number(v, 0., 1., "cornerSmoothing"),
        states: true,
    },
    Look {
        key: "stroke",
        resolve: |r, v, kind| match kind {
            NodeKind::Vector => r.resolve_vector_stroke(v, "stroke", false),
            _ => r.resolve_stroke(v),
        },
        check: |v, kind| match kind {
            NodeKind::Vector => vector::stroke(v, "stroke", false),
            kind => super::stroke::validate_stroke(v, *kind == NodeKind::Text),
        },
        states: true,
    },
    Look {
        key: "shadow",
        resolve: |r, v, _| r.resolve_shadow(v),
        check: super::shadow::shadow,
        states: true,
    },
    Look {
        key: "effects",
        resolve: |r, v, _| r.resolve_effects(v),
        check: super::effects::effects,
        states: true,
    },
    Look {
        key: "blendMode",
        resolve: |_, _, _| Ok(()),
        check: |v, _| super::blend::blend_mode(v, "blendMode"),
        states: true,
    },
    Look {
        key: "mask",
        resolve: |r, v, _| r.resolve_mask(v),
        check: |v, _| super::mask::mask(v),
        states: false,
    },
    Look {
        key: "isMask",
        resolve: |_, _, _| Ok(()),
        check: |v, _| super::mask::is_mask(v),
        states: false,
    },
    Look {
        key: "rotate",
        resolve: |r, v, _| {
            if v.is_object() {
                *v = r.resolve_value(v, "number")?;
            }
            Ok(())
        },
        check: |v, _| super::turn::rotate(v),
        states: false,
    },
    Look {
        key: "flip",
        resolve: |_, _, _| Ok(()),
        check: |v, _| super::turn::flip(v),
        states: false,
    },
    Look {
        key: "repeat",
        resolve: |r, v, _| r.resolve_repeat(v),
        check: |v, _| super::turn::repeat(v),
        states: false,
    },
    Look {
        key: "adjust",
        resolve: |r, v, _| r.resolve_adjust(v, "adjust"),
        check: |v, _| super::adjust::check(v, "adjust"),
        states: false,
    },
];

/// The row of `key`, when it is about paint alone.
pub(super) fn look(key: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|look| look.key == key)
}

/// The keys an interaction state of a `kind` node may set.
pub(super) fn state_keys(kind: &NodeKind) -> Vec<&'static str> {
    let takes = |key: &str| prop_spec(key).is_some_and(|spec| spec.scope.allows(kind));
    let looks = LOOKS.iter().filter(|look| look.states && takes(look.key));
    looks.map(|look| look.key).collect()
}
