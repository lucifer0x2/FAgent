//! What both Vello backends draw alike: exports use `vello_cpu`, the boards `vello_gpu`.
//!
//! [`means`] holds what the effects of Task 65 are built from, as calls to a backend. An effect
//! itself belongs in a module of its own, as a scene ([`support::Drawn`]) that both draw.
//! `FAGENT_PICTURES=<directory>` writes every picture there.
mod after;
mod along;
mod blend;
mod blur;
mod corners;
mod css_blending;
mod fills;
mod glass;
mod masks;
mod means;
mod paints;
mod soft;
mod support;
mod text;
mod textures;
mod turns;
mod typeset;
mod vectors;
