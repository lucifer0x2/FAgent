//! The timer of node memory. Reads and batches drop idle projects as they pass; this does it
//! when there are none, for example once every tab is closed and no agent works.
use fagent_storage::Storage;
use std::time::Duration;
use tokio::{
    sync::watch,
    time::{interval_at, Instant, MissedTickBehavior},
};

/// How far a project can outlive its idle time.
const EVERY: Duration = Duration::from_secs(60);

/// Sweeps the node memory of `storage` until `stop` turns true or its sender is gone, or until
/// everybody else let go of the storage, which this never keeps open.
pub(crate) fn spawn(storage: &Storage, mut stop: watch::Receiver<bool>) {
    let sweep = storage.memory_sweep();
    tokio::spawn(async move {
        let mut ticks = interval_at(Instant::now() + EVERY, EVERY);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = stop.wait_for(|stop| *stop) => return,
                _ = ticks.tick() => {}
            }
            let sweep = sweep.clone();
            // It frees what it drops, and may be the last to close the storage.
            let swept = tokio::task::spawn_blocking(move || sweep.run()).await;
            if matches!(swept, Ok(false)) {
                return;
            }
        }
    });
}
