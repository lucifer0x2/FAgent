//! The parser's inverse: stored nodes, tokens and styles as OCD v1 lines
//! (`get_design_context` `nodeFormat:"ocd"`). Every line is read back by the compiler of this
//! module and compared with what it prints. A shorthand line that would compile to anything
//! else becomes the plain `props={json}` form, and what even that cannot say is `None`, so the
//! caller reports it in another form instead of printing something slightly different.
//!
//! Comments (`// key=value`) are the caller's: the compiler ignores them.
mod attrs;
mod check;
mod node;
mod resource;
mod value;

pub use node::node;
pub use resource::{style, token};
pub use value::scalar;

#[cfg(test)]
thread_local! {
    /// The IDs of nodes that get no line, whatever they hold: no node a write leaves is without
    /// one, but its callers have an answer for it.
    pub static UNSAYABLE: std::cell::RefCell<std::collections::HashSet<String>> =
        Default::default();
}

#[cfg(test)]
mod tests;
