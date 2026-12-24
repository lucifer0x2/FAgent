//! Threads that generate the strips of batches, and sleep while there are none.

use super::batch::Batch;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{Builder, JoinHandle};
use vello_common::fearless_simd::Level;
use vello_common::strip_generator::StripGenerator;

#[derive(Debug, Default)]
struct State {
    /// Batches no thread has begun, in recording order.
    queue: VecDeque<Batch>,
    /// Finished batches, by index.
    done: Vec<Option<Batch>>,
    /// Batches that threads are at.
    busy: usize,
    /// Threads that wait for `work`, except those that were woken.
    idle: usize,
    stop: bool,
    #[cfg(test)]
    panic: bool,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    /// There is something in `queue`, or it is time to stop.
    work: Condvar,
    /// A thread finished a batch.
    finished: Condvar,
}

impl Shared {
    /// Wakes a thread if one is idle and there is something to do. It wakes the next one, so this
    /// costs whoever sends work no more than one of them.
    fn wake_one(&self, mut state: MutexGuard<'_, State>) {
        if state.idle > 0 && !state.queue.is_empty() {
            state.idle -= 1;
            drop(state);
            self.work.notify_one();
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing panics while it holds the lock.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the recording thread does next.
pub(super) enum Next {
    /// The batch it asked for is finished.
    Join(Batch),
    /// The batch it asked for is not finished, and this one has not been begun.
    Generate(Batch),
}

#[derive(Debug)]
pub(super) struct Pool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    /// Starts up to `count` threads. Each runs `started` first.
    pub(super) fn new(count: usize, level: Level, started: Arc<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new(Shared::default());
        let threads = (0..count)
            .filter_map(|_| {
                let (shared, started) = (shared.clone(), started.clone());
                Builder::new()
                    .name("vello strips".into())
                    .spawn(move || {
                        started();
                        run(&shared, level);
                    })
                    // The others, or the recording thread, do its part.
                    .ok()
            })
            .collect();
        Self { shared, threads }
    }

    pub(super) fn threads(&self) -> usize {
        self.threads.len()
    }

    /// Makes [`Batch::generate`] panic on the threads from now on.
    #[cfg(test)]
    pub(super) fn panic_on_threads(&self) {
        self.shared.lock().panic = true;
    }

    /// Queues `batches`, whose indices follow those sent before.
    pub(super) fn send(&self, batches: impl Iterator<Item = Batch>) {
        let mut state = self.shared.lock();
        state.queue.extend(batches);
        self.shared.wake_one(state);
    }

    /// Waits until there is something to do on the way to batch `index`.
    pub(super) fn next(&self, index: usize) -> Next {
        let mut state = self.shared.lock();
        loop {
            if let Some(batch) = state.done.get_mut(index).and_then(Option::take) {
                return Next::Join(batch);
            }
            if let Some(batch) = state.queue.pop_front() {
                return Next::Generate(batch);
            }
            state = self
                .shared
                .finished
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Keeps a batch the recording thread generated until it is its turn.
    pub(super) fn put(&self, batch: Batch) {
        self.shared.lock().put(batch);
    }

    /// Takes back every batch, once the threads are done with those they have begun.
    pub(super) fn recall(&self) -> Vec<Batch> {
        let mut state = self.shared.lock();
        let mut batches: Vec<_> = state.queue.drain(..).collect();
        while state.busy > 0 {
            state = self
                .shared
                .finished
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        batches.extend(state.done.drain(..).flatten());
        batches
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            state.queue.clear();
            state.stop = true;
        }
        self.shared.work.notify_all();
        for thread in self.threads.drain(..) {
            // Its panics are caught, so there is none to pass on.
            let _ = thread.join();
        }
    }
}

impl State {
    fn put(&mut self, batch: Batch) {
        let index = batch.index;
        if self.done.len() <= index {
            self.done.resize_with(index + 1, || None);
        }
        self.done[index] = Some(batch);
    }
}

fn run(shared: &Shared, level: Level) {
    let mut generator = StripGenerator::new(1, 1, level);
    let mut state = shared.lock();
    loop {
        if state.stop {
            return;
        }
        let Some(mut batch) = state.queue.pop_front() else {
            state.idle += 1;
            state = shared
                .work
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        state.busy += 1;
        batch.by_thread = true;
        #[cfg(test)]
        let panic = state.panic;
        shared.wake_one(state);
        let generated = catch_unwind(AssertUnwindSafe(|| {
            batch.generate(&mut generator);
            #[cfg(test)]
            assert!(!panic, "as the test asked for");
        }));
        if generated.is_err() {
            // The recording thread tries again: it finishes the batch, or panics like a scene
            // without threads.
            batch.failed = true;
            generator = StripGenerator::new(1, 1, level);
        }
        state = shared.lock();
        state.busy -= 1;
        state.put(batch);
        shared.finished.notify_one();
    }
}
