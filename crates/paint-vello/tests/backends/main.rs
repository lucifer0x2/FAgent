//! What both Vello backends draw alike: exports use `vello_cpu`, the boards `vello_gpu`.
//!
//! A look has a module of its own, as a scene ([`support::Drawn`]) that both draw.
//! `FAGENT_PICTURES=<directory>` writes every picture there.
mod after;
mod corners;
mod support;
mod vectors;
