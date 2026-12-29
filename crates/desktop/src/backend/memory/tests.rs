//! What the window hears of the memory, and when. Time is paused: a minute costs nothing.
use super::*;
use crate::{
    backend::tests::channel,
    source::{Change, Export, ProjectRef, SnapshotRead, SourceError},
};
use fagent_server::embed::{ResidentMemory, ResidentProject};
use futures_util::{future::BoxFuture, stream::BoxStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::mpsc::UnboundedReceiver;

type Result<T> = std::result::Result<T, SourceError>;

/// Only its memory is ever asked for.
struct Ram {
    /// `None`: in another process.
    megabytes: Mutex<Option<Vec<f64>>>,
    reads: AtomicUsize,
}

impl Ram {
    fn new(megabytes: Option<Vec<f64>>) -> Arc<Self> {
        Arc::new(Self {
            megabytes: Mutex::new(megabytes),
            reads: AtomicUsize::new(0),
        })
    }

    fn set(&self, megabytes: &[f64]) {
        *self.megabytes.lock().unwrap() = Some(megabytes.to_vec());
    }

    /// Reads since the last time.
    fn reads(&self) -> usize {
        self.reads.swap(0, Ordering::Relaxed)
    }
}

impl Source for Ram {
    fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>> {
        unreachable!()
    }
    fn snapshot<'a>(
        &'a self,
        _: &'a str,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SnapshotRead>> {
        unreachable!()
    }
    fn font<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        unreachable!()
    }
    fn asset<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        unreachable!()
    }
    fn export<'a>(&'a self, _: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>> {
        unreachable!()
    }
    fn follow(&self, _: &str, _: u64) -> BoxStream<'static, Change> {
        unreachable!()
    }
    fn workspace(&self) -> BoxStream<'static, ()> {
        unreachable!()
    }
    fn memory(&self) -> Option<ResidentMemory> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let megabytes = self.megabytes.lock().unwrap().clone()?;
        let projects = megabytes.iter().enumerate();
        let projects = projects.map(|(index, megabytes)| ResidentProject {
            project_id: format!("p{index}"),
            bytes: (megabytes * 1024.0 * 1024.0) as u64,
        });
        Some(ResidentMemory {
            projects: projects.collect(),
            ..ResidentMemory::default()
        })
    }
}

/// The totals that were sent since the last time.
async fn told(messages: &mut UnboundedReceiver<Message>) -> Vec<String> {
    // Lets the meter run at this moment.
    sleep(Duration::from_millis(1)).await;
    let mut totals = Vec::new();
    while let Ok(message) = messages.try_recv() {
        let Message::Memory(usage) = message else {
            panic!("another message");
        };
        totals.push(usage.total.to_string());
    }
    totals
}

const MINUTES: Duration = Duration::from_secs(600);

#[tokio::test(start_paused = true)]
async fn an_app_at_rest_hears_nothing_and_a_hidden_one_does_not_even_look() {
    let (notify, mut messages) = channel();
    let (ram, mut meter) = (Ram::new(Some(vec![20.0, 10.0])), Meter::new());
    meter.follow(ram.clone(), notify);
    assert!(told(&mut messages).await.is_empty(), "nothing is on screen");
    ram.reads();
    sleep(MINUTES).await;
    ram.set(&[90.0]);
    meter.signal().notify_one();
    sleep(MINUTES).await;
    assert_eq!((ram.reads(), told(&mut messages).await.len()), (0, 0));

    meter.watch(Watched::Total);
    assert_eq!(told(&mut messages).await, ["90 MB"], "at once");
    for (watched, most) in [(Watched::Total, 45), (Watched::Projects, 605)] {
        meter.watch(watched);
        ram.reads();
        sleep(MINUTES).await;
        assert!(ram.reads() <= most, "{watched:?}");
        assert!(told(&mut messages).await.is_empty(), "{watched:?}");
    }
    meter.watch(Watched::Nothing);
    told(&mut messages).await;
    ram.reads();
    sleep(MINUTES).await;
    assert_eq!(ram.reads(), 0);
}

#[tokio::test(start_paused = true)]
async fn only_what_changes_on_screen_is_told_and_soon_while_the_list_is_open() {
    let (notify, mut messages) = channel();
    let (ram, mut meter) = (Ram::new(Some(vec![20.0, 10.0])), Meter::new());
    meter.watch(Watched::Total);
    meter.follow(ram.clone(), notify);
    assert_eq!(told(&mut messages).await, ["30 MB"]);
    // Less than what is shown, then one that only the list shows.
    for megabytes in [[20.3, 9.7], [21.0, 9.0]] {
        ram.set(&megabytes);
        meter.signal().notify_one();
        assert!(told(&mut messages).await.is_empty());
    }
    meter.watch(Watched::Projects);
    assert_eq!(
        told(&mut messages).await,
        ["30 MB"],
        "with the rows as they are"
    );

    ram.set(&[22.0, 8.0]);
    sleep(OFTEN).await;
    assert_eq!(told(&mut messages).await, ["30 MB"]);
    meter.watch(Watched::Total);
    ram.set(&[22.0]);
    sleep(RARELY).await;
    assert_eq!(
        told(&mut messages).await,
        ["22 MB"],
        "an idle project has left"
    );
    ram.set(&[25.0]);
    meter.signal().notify_one();
    assert_eq!(
        told(&mut messages).await,
        ["25 MB"],
        "after an event at once"
    );
}

#[tokio::test(start_paused = true)]
async fn the_projects_of_another_server_are_never_told_of() {
    let (notify, mut messages) = channel();
    let (local, external) = (Ram::new(Some(vec![20.0])), Ram::new(None));
    let mut meter = Meter::new();
    meter.watch(Watched::Projects);
    meter.follow(external.clone(), notify.clone());
    external.reads();
    sleep(MINUTES).await;
    assert_eq!((external.reads(), told(&mut messages).await.len()), (0, 0));

    // Back and forth: the window forgets with every switch.
    for _ in 0..2 {
        meter.stop();
        meter.follow(local.clone(), notify.clone());
        assert_eq!(told(&mut messages).await, ["20 MB"]);
        meter.stop();
        meter.follow(external.clone(), notify.clone());
        local.reads();
        sleep(MINUTES).await;
        assert_eq!((local.reads(), told(&mut messages).await.len()), (0, 0));
    }
    // A restart over the same storage is no news.
    meter.stop();
    meter.follow(local.clone(), notify.clone());
    assert_eq!(told(&mut messages).await.len(), 1);
    meter.follow(local, notify);
    assert!(told(&mut messages).await.is_empty());
}

/// Stopping does not wait for a look that has begun on another thread.
#[tokio::test(start_paused = true)]
async fn a_look_at_the_source_before_does_not_hide_the_next_one() {
    let (notify, mut messages) = channel();
    let (before, next) = (Ram::new(Some(vec![20.0])), Ram::new(Some(vec![20.0])));
    let mut meter = Meter::new();
    meter.watch(Watched::Total);
    meter.follow(before.clone(), notify.clone());
    assert_eq!(told(&mut messages).await, ["20 MB"]);
    let looking = meter.sent.clone();
    meter.stop();
    tell(&*before, Watched::Total, &looking, &notify);
    told(&mut messages).await;
    // The window has forgotten all of it by now.
    meter.follow(next, notify);
    assert_eq!(told(&mut messages).await, ["20 MB"]);
}
