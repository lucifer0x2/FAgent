//! The threads that generate the board's strips together with the UI thread.

/// How many there are.
pub fn count() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    5.min(cores - 1)
}
