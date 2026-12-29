//! A panic that stays where it happened. What was worked on may be half changed then: whoever
//! catches a panic lets go of all of it and makes it anew.
use std::{
    any::Any,
    panic::{catch_unwind, AssertUnwindSafe},
};

#[cfg(not(panic = "unwind"))]
compile_error!("One broken project must not close the app: build it with panics that unwind");

/// What was thrown, for whoever cannot go on after it.
pub type Panic = Box<dyn Any + Send>;

/// Runs `work`. A panic in it is logged with the `place`, after the lines of the panic hook,
/// which name the line of code.
pub fn guarded<T>(place: &str, work: impl FnOnce() -> T) -> Result<T, Panic> {
    catch_unwind(AssertUnwindSafe(work)).inspect_err(|_| eprintln!("caught a panic in {place}"))
}

/// Places that panic when a test asks them to, to see what a panic leaves behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The work of a tab: its document, its frames.
    Tab,
    /// Its board on the GPU.
    Drawing,
    /// The cards beside its board.
    Panels,
}

#[cfg(any(test, feature = "fault-injection"))]
mod planned {
    use super::Fault;
    use std::sync::Mutex;

    static PLANNED: Mutex<Vec<(Fault, String)>> = Mutex::new(Vec::new());

    /// From now on `fault` happens whenever `project` gets there, or no more.
    pub fn plan(fault: Fault, project: &str, on: bool) {
        let mut planned = PLANNED.lock().unwrap();
        planned.retain(|(at, of)| (*at, of.as_str()) != (fault, project));
        if on {
            planned.push((fault, project.to_owned()));
        }
    }

    pub(super) fn is_planned(fault: Fault, project: &str) -> bool {
        let planned = PLANNED.lock().unwrap();
        planned
            .iter()
            .any(|(at, of)| (*at, of.as_str()) == (fault, project))
    }
}

#[cfg(any(test, feature = "fault-injection"))]
pub use planned::plan;

/// The place of a [`Fault`]; nothing in an app that is no test.
#[inline(always)]
pub(crate) fn reach(fault: Fault, project: &str) {
    #[cfg(any(test, feature = "fault-injection"))]
    if planned::is_planned(fault, project) {
        panic!("planned: {fault:?} of {project}");
    }
    let _ = (fault, project);
}
