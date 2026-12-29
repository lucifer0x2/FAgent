//! Bounded advisories shared by native jobs and browser scene JSON: text, and what Canvas2D
//! leaves out.
//! These checks never reject or rewrite authored content and never include text.
mod effects;
mod intent;
mod overflow;
mod undrawn;

pub use effects::report_effects;
pub use intent::{overflow_ids, Intent};
pub use overflow::{
    append, of_picture, TEXT_CLIPPED_BY_ANCESTOR, TEXT_CONTENT_OUTSIDE_BOX, TEXT_OVERFLOW_SUMMARY,
};
pub use undrawn::{left_out_by_canvas, report_canvas, CANVAS_NOT_DRAWN};
