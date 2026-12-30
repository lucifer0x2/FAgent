//! What one vector, and one frame of them, may hold.

/// Path data of a node, all entries together.
pub const MAX_PATH_BYTES: usize = 16 * 1024;
/// Commands of a node; a letter with several sets of arguments counts once for each.
pub const MAX_COMMANDS: usize = 4096;
/// Entries of a `path` list.
pub const MAX_PARTS: usize = 64;
/// Path data of a frame, instances included.
pub const MAX_FRAME_PATH_BYTES: usize = 1024 * 1024;
/// Numbers in path data and view boxes, and the points that commands add up to: at most this far
/// from 0. Node positions have the same limit.
pub const MAX_COORDINATE: f64 = 100_000.0;
/// Dashes along one path. A finer pattern is solid ([`crate::Outline::alpha`]).
pub const MAX_DASHES: usize = 4096;
/// Dashes along all paths of a scene together: each is an outline of its own, so many paths
/// at [`MAX_DASHES`] would fill the memory.
pub const MAX_SCENE_DASHES: usize = 65_536;
/// Work for the stroke of one path, about the pieces of its outline ([`crate::Budget`]). Beyond that
/// the stroke gets coarser. The strokes of icons take up to 250.
pub const MAX_WORK: usize = 1 << 14;
/// Work for all strokes of a scene together.
pub const MAX_SCENE_WORK: usize = 1 << 19;
/// Work for the areas of all shapes that are joined in a scene ([`crate::join::covered`]). A disc with a
/// hole takes 900. Beyond that a shape counts as full.
pub const MAX_SCENE_AREA: usize = 1 << 19;
