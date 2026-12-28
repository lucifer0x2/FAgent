//! The app's background half: a thread with a tokio runtime that owns the [`Service`] and all
//! I/O. The UI thread sends [`Command`]s and gets [`Message`]s; neither ever blocks the other.
use crate::{
    board::{Document, Resource, ResourceKind},
    covers::{Cover, Request},
    secrets::SecretStore,
    service::{
        own_server, test_database, test_external, test_port, Applied, ApplyError, DatabaseReport,
        Prepared, Service, Status, Target,
    },
    session::Session,
    settings::{Draft, Settings},
    source::{Export, ProjectRef, Source, SourceError},
};
use fagent_paint_core::{decode_image, DecodedImage, RenderOptions};
use fagent_server::embed::SqliteProbe;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, future::Future, path::PathBuf, sync::Arc, thread, time::Duration};
use tokio::{
    sync::{mpsc, watch as state, Semaphore},
    task::{JoinHandle, JoinSet},
};

mod covers;
mod export;
mod watch;

use covers::Covers;
pub use watch::Live;
use watch::Watch;

/// Fonts and images fetched at once.
const FETCHES: usize = 6;
/// Pauses before one is asked for again that the server could not send at that moment. Its frame
/// waits meanwhile; what fails after that is asked for again by a reload or a new connection.
const REFETCH: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];
/// What an Apply that is on its way when the app quits may still take for each of its steps.
const QUIT_GRACE: Duration = Duration::from_secs(2);
/// Hints about the project list arrive in bursts while an agent works.
const LIST_DEBOUNCE: Duration = Duration::from_millis(300);

pub enum Command {
    /// Runs the saved settings at launch; nothing is saved again.
    Start(Box<Draft>),
    /// Runs and then saves what the settings screen holds.
    Apply(Box<Draft>),
    /// Loads a project and follows it until `Close`.
    Open(String),
    Close(String),
    /// Reads the project again now (a server without live updates, or after a failure).
    Reload(String),
    Fetch {
        project: String,
        resource: Resource,
        /// An image's media type.
        media: Option<String>,
    },
    /// Saves a node's image file at the path the user chose.
    Export {
        export: Export,
        path: PathBuf,
    },
    /// Makes a library cover, instead of the one on its way.
    Cover(Request),
    StopCover,
    /// Reads the project list again where nothing follows it (a server without live updates).
    List,
    /// `id` comes back with the answer.
    TestPort {
        id: u64,
        port: u16,
    },
    TestDatabase {
        id: u64,
        draft: Box<Draft>,
    },
    TestExternal {
        id: u64,
        draft: Box<Draft>,
    },
    Quit,
}

pub enum Message {
    /// The result of `Start` or `Apply`, and what runs now. After an error that is what ran
    /// before, as it was; [`Applied::Switched`] closes every tab.
    Applied {
        result: Result<Applied, ApplyError>,
        status: Status,
        /// The settings `Apply` saved.
        saved: Option<Box<Settings>>,
    },
    /// A draft that cannot be run at all (a missing URL, a locked keychain).
    Rejected(String),
    Projects(Result<Vec<ProjectRef>, SourceError>),
    Snapshot {
        project: String,
        document: Arc<Document>,
        json: String,
    },
    Live {
        project: String,
        live: Live,
    },
    Font {
        project: String,
        resource: Resource,
        bytes: Option<Vec<u8>>,
    },
    Image {
        project: String,
        resource: Resource,
        image: Option<DecodedImage>,
    },
    /// An export ended: the file it wrote, or why there is none.
    Exported {
        export: Export,
        result: Result<PathBuf, String>,
    },
    /// A library cover; see [`crate::covers::Covers::receive`].
    Cover {
        project: String,
        cover: Option<Cover>,
        last: bool,
    },
    Tested {
        id: u64,
        test: Test,
    },
    /// The listener is closed and the storage released; the process may exit.
    Stopped,
}

/// The result of a "Test" button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Test {
    Port { ok: bool, text: String },
    Database { ok: bool, text: String },
    External { ok: bool, text: String },
}

pub type Notify = Arc<dyn Fn(Message) + Send + Sync>;

/// The sending side of the background thread.
pub struct Backend {
    commands: mpsc::UnboundedSender<Command>,
    /// `Quit` was sent; an `Apply` before it may still wait for its server.
    quits: state::Sender<bool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Backend {
    /// `notify` is called on background threads. `config_dir` receives `desktop.json`.
    pub fn spawn(
        service: Service,
        secrets: Arc<dyn SecretStore>,
        config_dir: PathBuf,
        notify: Notify,
    ) -> std::io::Result<Self> {
        let (commands, receiver) = mpsc::unbounded_channel();
        let (quits, quit) = state::channel(false);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .thread_name("fagent-backend")
            .enable_all()
            .build()?;
        let worker = Worker {
            covers: Covers::new(&config_dir),
            service,
            secrets,
            config_dir,
            notify,
            source: None,
            connection: String::new(),
            watches: HashMap::new(),
            fetches: JoinSet::new(),
            slots: Arc::new(Semaphore::new(FETCHES)),
            list: None,
            quit,
        };
        let thread = thread::Builder::new()
            .name("fagent-backend-main".into())
            .spawn(move || {
                runtime.block_on(worker.run(receiver));
                // Storage calls still running on blocking threads must not hold up the exit.
                runtime.shutdown_timeout(Duration::from_secs(1));
            })?;
        Ok(Self {
            commands,
            quits,
            thread: Some(thread),
        })
    }

    pub fn send(&self, command: Command) {
        if matches!(command, Command::Quit) {
            self.quits.send_replace(true);
        }
        // The thread ends only after `Quit`; commands after it have no meaning.
        let _ = self.commands.send(command);
    }

    /// Waits for the thread after `Quit`.
    pub fn join(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker {
    service: Service,
    secrets: Arc<dyn SecretStore>,
    config_dir: PathBuf,
    notify: Notify,
    source: Option<Arc<dyn Source>>,
    /// The name of what `source` reads ([`Session::connection`]).
    connection: String,
    covers: Covers,
    watches: HashMap<String, Watch>,
    fetches: JoinSet<()>,
    slots: Arc<Semaphore>,
    list: Option<JoinHandle<()>>,
    quit: state::Receiver<bool>,
}

impl Worker {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        while let Some(command) = commands.recv().await {
            while self.fetches.try_join_next().is_some() {}
            match command {
                Command::Start(draft) => self.apply(*draft, false).await,
                Command::Apply(draft) => self.apply(*draft, true).await,
                Command::Open(project) | Command::Reload(project) => self.watch(project),
                Command::Close(project) => {
                    self.watches.remove(&project);
                }
                Command::Fetch {
                    project,
                    resource,
                    media,
                } => self.fetch(project, resource, media),
                Command::Export { export, path } => {
                    export::start(self.source.clone(), export, path, self.notify.clone());
                }
                Command::Cover(request) => {
                    if let Some(source) = self.source.clone() {
                        let notify = self.notify.clone();
                        self.covers.make(source, &self.connection, request, notify);
                    }
                }
                Command::StopCover => self.covers.stop(),
                Command::List => {
                    let ended = |list: &JoinHandle<()>| list.is_finished();
                    if self.list.as_ref().is_none_or(ended) {
                        self.list_projects();
                    }
                }
                Command::TestPort { id, port } => self.test_port(id, port),
                Command::TestDatabase { id, draft } => self.test_database(id, *draft),
                Command::TestExternal { id, draft } => self.test_external(id, *draft),
                Command::Quit => break,
            }
        }
        self.release();
        self.service.close().await;
        (self.notify)(Message::Stopped);
    }

    async fn apply(&mut self, draft: Draft, save: bool) {
        let quit = self.quit.clone();
        let target = resolve(draft.clone(), self.secrets.clone());
        let target = match unless(&quit, target).await {
            Some(Ok(target)) => target,
            Some(Err(message)) => {
                (self.notify)(Message::Rejected(message));
                // As below: the list that failed is still the one to show.
                return self.list_projects();
            }
            None => return,
        };
        let Some(prepared) = unless(&quit, self.service.prepare(target)).await else {
            return;
        };
        let changed = match prepared {
            Ok(prepared) => self.change(draft, prepared, save).await,
            Err(error) => Err(error),
        };
        let (result, saved) = match changed {
            Ok((applied, settings)) => (Ok(applied), save.then(|| Box::new(settings))),
            Err(error) => (Err(error), None),
        };
        (self.notify)(Message::Applied {
            result,
            status: self.service.status(),
            saved,
        });
        // Only now: `Applied` empties the list of another database or server. With nothing
        // changed, this is "Try again" on a list that failed.
        self.list_projects();
    }

    /// Runs what was `prepared` and saves it. All that can fail comes before the first change to
    /// what runs, so an error means that nothing changed.
    async fn change(
        &mut self,
        draft: Draft,
        prepared: Prepared,
        save: bool,
    ) -> Result<(Applied, Settings), ApplyError> {
        let settings = if save {
            self.save(draft).await
        } else {
            draft.saved()
        };
        let settings = match settings {
            Ok(settings) => settings,
            Err(message) => {
                prepared.discard().await;
                return Err(ApplyError::NotSaved(message));
            }
        };
        if prepared.applied() == Applied::Switched {
            self.release();
        }
        let applied = self.service.install(prepared).await;
        // From what is saved: it names a database that was only typed until now.
        self.connection = Session::connection(&settings);
        if applied != Applied::Unchanged {
            self.replace_source();
        }
        Ok((applied, settings))
    }

    async fn save(&self, draft: Draft) -> Result<Settings, String> {
        let (dir, secrets) = (self.config_dir.clone(), self.secrets.clone());
        tokio::task::spawn_blocking(move || draft.commit(&dir, &*secrets))
            .await
            .unwrap_or_else(|_| Err("The settings could not be saved".into()))
    }

    /// Ends everything that reads from the current source and lets go of it. Otherwise it
    /// keeps the storage open that the service is about to close and waits for.
    fn release(&mut self) {
        self.fetches.abort_all();
        self.covers.stop();
        self.watches.clear();
        if let Some(list) = self.list.take() {
            list.abort();
        }
        self.source = None;
    }

    /// Continues on the service's new source. After a restart the same storage answers the
    /// old source's reads, so they go on and the tabs follow from where they are.
    fn replace_source(&mut self) {
        // The library asks for its cover again.
        self.covers.stop();
        self.source = self.service.source();
        let Some(source) = &self.source else {
            return;
        };
        for (project, watch) in &mut self.watches {
            watch.follow(project, source.clone(), self.notify.clone());
        }
    }

    /// Reads the project list now and follows it.
    fn list_projects(&mut self) {
        let Some(source) = self.source.clone() else {
            return;
        };
        if let Some(list) = self.list.take() {
            list.abort();
        }
        self.list = Some(tokio::spawn(list(source, self.notify.clone())));
    }

    fn watch(&mut self, project: String) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let watch = self.watches.entry(project.clone()).or_default();
        watch.follow(&project, source, self.notify.clone());
    }

    fn fetch(&mut self, project: String, resource: Resource, media: Option<String>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let (notify, slots) = (self.notify.clone(), self.slots.clone());
        self.fetches.spawn(async move {
            let mut pauses = REFETCH.into_iter();
            let (_slot, bytes) = loop {
                let slot = slots.clone().acquire_owned().await;
                let bytes = match resource.kind {
                    ResourceKind::Font => source.font(&project, &resource.id).await,
                    ResourceKind::Image => source.asset(&project, &resource.id).await,
                };
                let bytes = bytes
                    .inspect_err(|error| eprintln!("{:?} {}: {error}", resource.kind, resource.id));
                let again = bytes.as_ref().is_err_and(SourceError::is_temporary);
                let Some(pause) = pauses.next().filter(|_| again) else {
                    break (slot, bytes.ok());
                };
                drop(slot);
                tokio::time::sleep(pause).await;
            };
            notify(match resource.kind {
                // The engine checks the hash when it loads the font.
                ResourceKind::Font => Message::Font {
                    project,
                    resource,
                    bytes,
                },
                ResourceKind::Image => {
                    let hash = resource.hash.clone();
                    let image = tokio::task::spawn_blocking(move || {
                        decode(&bytes?, &hash, media.as_deref()?)
                    })
                    .await
                    .unwrap_or_default();
                    Message::Image {
                        project,
                        resource,
                        image,
                    }
                }
            });
        });
    }

    fn test_port(&self, id: u64, port: u16) {
        let own = self.service.status().listener.and_then(|origin| {
            let (_, port) = origin.rsplit_once(':')?;
            port.parse().ok()
        });
        let notify = self.notify.clone();
        tokio::spawn(async move {
            let text = test_port(port, own).await;
            let ok = text == "Free" || own == Some(port);
            let test = Test::Port { ok, text };
            notify(Message::Tested { id, test });
        });
    }

    fn test_database(&self, id: u64, draft: Draft) {
        let open = self
            .service
            .storage()
            .map(|(options, storage)| (options.clone(), storage.clone()));
        let (notify, secrets) = (self.notify.clone(), self.secrets.clone());
        tokio::spawn(async move {
            let (ok, text) = match resolve(draft, secrets).await {
                Ok(Target::Local { database, .. }) => {
                    let report = test_database(&database, open).await;
                    let bad = matches!(
                        report,
                        DatabaseReport::Failed(_) | DatabaseReport::Sqlite(SqliteProbe::Locked)
                    );
                    (!bad, report.to_string())
                }
                Ok(Target::External { .. }) => return,
                Err(message) => (false, message),
            };
            let test = Test::Database { ok, text };
            notify(Message::Tested { id, test });
        });
    }

    fn test_external(&self, id: u64, draft: Draft) {
        let (notify, secrets) = (self.notify.clone(), self.secrets.clone());
        let own = self.service.is_own(&draft.settings.external_url);
        tokio::spawn(async move {
            let result = match resolve(draft, secrets).await {
                Ok(Target::External { .. }) if own => Err(own_server().message),
                Ok(Target::External { url, password }) => test_external(&url, password)
                    .await
                    .map_err(|error| error.message),
                Ok(Target::Local { .. }) => return,
                Err(message) => Err(message),
            };
            let (ok, text) = match result {
                Ok(info) => {
                    let version = info.version.as_deref().unwrap_or("(older version)");
                    let access = if info.read_only { " · Read only" } else { "" };
                    let live = if info.live_updates { "on" } else { "off" };
                    let text = format!("FAgent {version}{access} · Live updates {live}");
                    (true, text)
                }
                Err(message) => (false, message),
            };
            let test = Test::External { ok, text };
            notify(Message::Tested { id, test });
        });
    }
}

/// `work`, or `None` when the app quits and it takes longer than [`QUIT_GRACE`] from then on: a
/// server that does not answer, or a keychain that asks the user, must not hold that up.
async fn unless<T>(quit: &state::Receiver<bool>, work: impl Future<Output = T>) -> Option<T> {
    let mut quit = quit.clone();
    let mut work = std::pin::pin!(work);
    tokio::select! {
        biased;
        done = &mut work => return Some(done),
        _ = quit.wait_for(|quit| *quit) => {}
    }
    tokio::time::timeout(QUIT_GRACE, work).await.ok()
}

/// The keychain may ask the user for access, so it is read off the runtime's threads.
async fn resolve(draft: Draft, secrets: Arc<dyn SecretStore>) -> Result<Target, String> {
    tokio::task::spawn_blocking(move || draft.target(&*secrets))
        .await
        .map_err(|_| "The settings could not be read".to_owned())?
}

/// Sends the project list now and after every hint that it changed.
async fn list(source: Arc<dyn Source>, notify: Notify) {
    // Subscribed before the first read, so no change falls between them.
    let mut hints = source.workspace();
    loop {
        notify(Message::Projects(source.projects().await));
        if hints.next().await.is_none() {
            return;
        }
        let quiet = tokio::time::sleep(LIST_DEBOUNCE);
        let mut quiet = std::pin::pin!(quiet);
        loop {
            tokio::select! {
                () = &mut quiet => break,
                hint = hints.next() => if hint.is_none() { break },
            }
        }
    }
}

fn decode(bytes: &[u8], hash: &str, media: &str) -> Option<DecodedImage> {
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !digest.eq_ignore_ascii_case(hash) {
        eprintln!("image: the bytes do not match their manifest");
        return None;
    }
    decode_image(bytes, media, &RenderOptions::default())
        .inspect_err(|error| eprintln!("image: {error:?}"))
        .ok()
}

#[cfg(test)]
mod tests;
