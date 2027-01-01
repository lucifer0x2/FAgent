//! A thread that makes the pictures that effects need: what is behind a glass, blurred and bent, takes 4 ms on
//! average and up to 30, which no frame has. The thread that draws hands over what the view needs in
//! every frame, in place of what it asked for before, and never waits: a frame shows what there is.
//!
//! What was made waits in the frame of the board that it is of ([`order_pictures`]), so a new version of that, a closed tab
//! or another GPU have nothing to call off here.
//!
//! [`order_pictures`]: fagent_engine_wasm::order_pictures
use crate::guard::guarded;
use fagent_engine_wasm::Order;
use fagent_paint_vello::{Resources, Sources};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

/// Called from the other thread when a frame would show more.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Pictures {
    shared: Arc<Shared>,
    started: bool,
    wake: Option<Wake>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    /// There is something to do, or nothing ever again.
    asked: Condvar,
    /// There is nothing left to do.
    rests: Condvar,
    #[cfg(test)]
    gate: tests::Gate,
}

#[derive(Default)]
struct Queue {
    orders: VecDeque<Order>,
    /// The fonts and images for those.
    sources: Option<Arc<Sources>>,
    wake: Option<Wake>,
    is_busy: bool,
    is_closed: bool,
}

enum Next {
    Make(Order, Option<Arc<Sources>>, Option<Wake>),
    /// Nothing for now. The fonts and images may be those of a project that is closed.
    Rest,
    End,
}

/// The fonts and images of the last orders are kept for so long.
const WHILE: Duration = Duration::from_millis(if cfg!(test) { 40 } else { 20_000 });

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What to do next, once there is something, or after a [`WHILE`].
    fn next(&self) -> Next {
        let mut queue = self.queue();
        loop {
            if queue.is_closed {
                return Next::End;
            }
            if let Some(order) = queue.orders.pop_front() {
                queue.is_busy = true;
                let sources = queue.sources.clone();
                return Next::Make(order, sources, queue.wake.clone());
            }
            queue.is_busy = false;
            self.rests.notify_all();
            if queue.sources.is_none() {
                queue = (self.asked.wait(queue)).unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            let waited = self.asked.wait_timeout(queue, WHILE);
            let (woken, waited) = waited.unwrap_or_else(PoisonError::into_inner);
            queue = woken;
            if waited.timed_out() && queue.orders.is_empty() && !queue.is_closed {
                queue.sources = None;
                return Next::Rest;
            }
        }
    }

    fn work(&self) {
        let mut resources = Resources::default();
        let mut adopted: Option<Arc<Sources>> = None;
        loop {
            let (order, sources, wake) = match self.next() {
                Next::Make(order, sources, wake) => (order, sources, wake),
                Next::Rest => {
                    (resources, adopted) = (Resources::default(), None);
                    continue;
                }
                Next::End => return,
            };
            if !order.begin() {
                continue;
            }
            let made = guarded("a picture for an effect", || {
                if let Some(sources) = sources {
                    let is_known = |known| Arc::ptr_eq(known, &sources);
                    if !adopted.as_ref().is_some_and(is_known) {
                        resources.adopt(&sources);
                        adopted = Some(sources);
                    }
                }
                resources.start_picture();
                #[cfg(test)]
                self.gate.pass();
                order.make(&mut resources)
            });
            let is_awaited = made.unwrap_or_else(|_| {
                // The effect is left out. What was in the middle of something is made anew.
                (resources, adopted) = (Resources::default(), None);
                order.give_up()
            });
            let wake = wake.filter(|_| is_awaited);
            // The frame may be gone, and is then let go of here.
            drop(order);
            if let Some(wake) = wake {
                wake();
            }
        }
    }
}

impl Pictures {
    /// Without `wake` nobody would draw what was made, so [`Pictures::rest`] has to be waited for.
    pub fn wake_with(&mut self, wake: Wake) {
        self.wake = Some(wake);
    }

    pub fn wakes(&self) -> bool {
        self.wake.is_some()
    }

    /// Whether the thread has nothing to do.
    pub fn is_idle(&self) -> bool {
        let queue = self.shared.queue();
        queue.orders.is_empty() && !queue.is_busy
    }

    /// Has it make `orders` next, with `sources`. What was ordered before for a frame that was in view and is not
    /// begun is wanted no more, or is among them.
    pub fn order(&mut self, orders: Vec<Order>, sources: impl FnOnce() -> Sources) {
        if orders.is_empty() {
            let mut queue = self.shared.queue();
            queue.orders.retain(|order| !order.is_seen);
            return;
        }
        if !self.started {
            let shared = self.shared.clone();
            let name = thread::Builder::new().name("pictures".into());
            match name.spawn(move || shared.work()) {
                Ok(_) => self.started = true,
                Err(error) => {
                    eprintln!("no thread for pictures: {error}");
                    return;
                }
            }
        }
        let sources = Some(Arc::new(sources()));
        let mut queue = self.shared.queue();
        queue.orders = orders.into();
        (queue.sources, queue.wake) = (sources, self.wake.clone());
        self.shared.asked.notify_all();
    }

    /// Forgets what was ordered, but for what is being made.
    pub fn clear(&mut self) {
        self.shared.queue().orders.clear();
    }

    /// Waits until everything is made. Not for a thread that has a window to draw.
    pub fn rest(&self) {
        let mut queue = self.shared.queue();
        while self.started && (queue.is_busy || !queue.orders.is_empty()) {
            queue = (self.shared.rests.wait(queue)).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Pictures {
    /// The thread ends after what it is at. Nobody waits for that.
    fn drop(&mut self) {
        let mut queue = self.shared.queue();
        queue.is_closed = true;
        queue.orders.clear();
        self.shared.asked.notify_all();
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
pub(super) mod tests;
