//! What both Vello backends draw alike: exports use `vello_cpu`, the boards `vello_gpu`.
//!
//! What is drawn is a scene ([`support::Drawn`]) that both draw.
//! `FAGENT_PICTURES=<directory>` writes every picture there.
mod along;
mod support;
mod typeset;
