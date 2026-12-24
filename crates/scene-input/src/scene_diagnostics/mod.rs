//! Bounded text advisories shared by native jobs and browser scene JSON.
//! These checks never reject or rewrite authored content and never include text.
mod intent;
mod overflow;

pub use intent::{overflow_ids, Intent};
pub use overflow::{
    append, of_picture, TEXT_CLIPPED_BY_ANCESTOR, TEXT_CONTENT_OUTSIDE_BOX, TEXT_OVERFLOW_SUMMARY,
};
