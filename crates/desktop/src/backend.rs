//! The app's background half: a thread with a tokio runtime that owns the [`Service`] and all
//! I/O. The UI thread sends [`Command`]s and gets [`Message`]s; neither ever blocks the other.
use crate::{
    agents,
    board::{Document, Resource},
    covers::{Cover, Request},
    memory::{Usage, Watched},
    secrets::SecretStore,
    selected::Selected,
    service::{Applied, ApplyError, DatabaseTarget, Prepared, Service, Status, Target},
    session::Session,
    settings::{Before, Draft, Settings},
    source::{Export, Finding, ProjectRef, Source, SourceError},
};
use fagent_paint_core::DecodedImage;
use futures_util::StreamExt;
use std::{collections::HashMap, future::Future, path::PathBuf, sync::Arc, thread, time::Duration};
use tokio::{
    sync::{mpsc, watch as state, Semaphore},
    task::{JoinHandle, JoinSet},
};

mod check;
mod covers;
mod export;
mod fetch;
mod memory;
mod watch;

use covers::Covers;
use fetch::{decode, FETCHES};
use memory::Meter;
pub use watch::Live;
use watch::Watch;

/// What an Apply that is on its way when the app quits may still take for each of its steps, and
/// an export.
const QUIT_GRACE: Duration = Duration::from_secs(2);
/// Hints about the project list arrive in bursts while an agent works.
const LIST_DEBOUNCE: Duration = Duration::from_millis(300);

pub enum Command {
    /// Runs the saved settings at launch; nothing is saved again. Where it waits for a server,
    /// PostgreSQL or the keychain, the next `Start` or `Apply` ends it.
    Start(Box<Draft>),
    /// Runs and then saves what the settings screen holds.
    Apply(Box<Draft>),
    /// Loads a project and follows it until `Close`.
    Open(String),
    Close(String),
    /// Drops a project whose tabs are closed from RAM, for good: nothing the app still does with
    /// it loads it again. `Open` does.
    Unload(String),
    /// What the window shows of the projects in RAM.
    Watch(Watched),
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
    /// Looks for Claude Code and Codex, or changes one of them. It has nothing to do with what
    /// runs, and goes on beside everything else.
    Agents(agents::Task),
    Quit,
}

/// Every `Start` and `Apply` gets one of the first three, in the order they were sent, unless the
/// app quits.
pub enum Message {
    /// The result of `Start` or `Apply`, and what runs now. After an error that is what ran
    /// before, as it was, or nothing if [its folder has moved](Service::has_moved_to);
    /// [`Applied::Switched`] closes every tab.
    Applied {
        result: Result<Applied, ApplyError>,
        status: Status,
        /// The settings `Apply` saved.
        saved: Option<Box<Settings>>,
    },
    /// A draft that cannot be run at all (a missing URL, a locked keychain).
    Rejected(String),
    /// A `Start` that still waited when the next one or an `Apply` was sent. Nothing changed.
    GivenUp,
    Projects(Result<Vec<ProjectRef>, SourceError>),
    Snapshot {
        project: String,
        document: Arc<Document>,
    },
    /// The latest revision is nothing this app understands: a newer server, for example.
    Unreadable {
        project: String,
        error: String,
    },
    Live {
        project: String,
        live: Live,
    },
    /// The validation of a followed project found stored data that breaks a rule.
    Found {
        project: String,
        finding: Finding,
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
    /// The projects in RAM, when that looks different from the last time.
    Memory(Usage),
    Agents(agents::Answer),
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

/// What was sent so far, known before its turn comes: what waits for somebody else looks at it.
#[derive(Clone, Copy, Default)]
struct Sent {
    /// How many `Start` and `Apply`.
    runs: u64,
    quit: bool,
}

/// The sending side of the background thread.
pub struct Backend {
    commands: mpsc::UnboundedSender<Command>,
    sent: state::Sender<Sent>,
    selected: Selected,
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
        let (sent, seen) = state::channel(Sent::default());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .thread_name("fagent-backend")
            .enable_all()
            .build()?;
        let selected = service.selected().clone();
        let worker = Worker::new(service, secrets, config_dir, notify, seen);
        let thread = thread::Builder::new()
            .name("fagent-backend-main".into())
            .spawn(move || {
                runtime.block_on(worker.run(receiver));
                // Storage calls still running on blocking threads must not hold up the exit.
                runtime.shutdown_timeout(Duration::from_secs(1));
            })?;
        Ok(Self {
            commands,
            sent,
            selected,
            thread: Some(thread),
        })
    }

    /// Carries nothing out: the commands come out at the other end.
    #[cfg(test)]
    pub(crate) fn recording() -> (Self, mpsc::UnboundedReceiver<Command>) {
        let (commands, receiver) = mpsc::unbounded_channel();
        let backend = Self {
            commands,
            sent: state::Sender::new(Sent::default()),
            selected: Selected::default(),
            thread: None,
        };
        (backend, receiver)
    }

    pub fn send(&self, command: Command) {
        match command {
            Command::Start(_) | Command::Apply(_) => self.sent.send_modify(|sent| sent.runs += 1),
            Command::Quit => self.sent.send_modify(|sent| sent.quit = true),
            _ => {}
        }
        // The thread ends only after `Quit`; commands after it have no meaning.
        let _ = self.commands.send(command);
    }

    /// Where the window writes down what is selected, for the agents of its server.
    pub fn selected(&self) -> &Selected {
        &self.selected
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
    meter: Meter,
    /// The projects on their way out of RAM.
    unloads: HashMap<String, JoinHandle<()>>,
    /// Fonts and images on their way, by project.
    fetches: HashMap<String, JoinSet<()>>,
    slots: Arc<Semaphore>,
    exports: JoinSet<()>,
    /// Changes to the settings of agents.
    changes: JoinSet<()>,
    list: Option<JoinHandle<()>>,
    sent: state::Receiver<Sent>,
    /// How many `Start` and `Apply` have had their turn.
    runs: u64,
}

impl Worker {
    fn new(
        service: Service,
        secrets: Arc<dyn SecretStore>,
        config_dir: PathBuf,
        notify: Notify,
        sent: state::Receiver<Sent>,
    ) -> Self {
        let meter = Meter::new();
        Self {
            covers: Covers::new(&config_dir),
            service,
            secrets,
            config_dir,
            notify: memory::heard(notify, meter.signal()),
            source: None,
            connection: String::new(),
            watches: HashMap::new(),
            meter,
            unloads: HashMap::new(),
            fetches: HashMap::new(),
            slots: Arc::new(Semaphore::new(FETCHES)),
            exports: JoinSet::new(),
            changes: JoinSet::new(),
            list: None,
            sent,
            runs: 0,
        }
    }

    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        while let Some(command) = commands.recv().await {
            for tasks in self
                .fetches
                .values_mut()
                .chain([&mut self.exports, &mut self.changes])
            {
                while tasks.try_join_next().is_some() {}
            }
            match command {
                Command::Start(draft) => self.apply(*draft, false).await,
                Command::Apply(draft) => self.apply(*draft, true).await,
                Command::Open(project) | Command::Reload(project) => self.watch(project),
                Command::Close(project) => self.close(&project),
                Command::Unload(project) => self.unload(project),
                Command::Watch(watched) => self.meter.watch(watched),
                Command::Fetch {
                    project,
                    resource,
                    media,
                } => self.fetch(project, resource, media),
                Command::Export { export, path } => {
                    let (source, notify) = (self.source.clone(), self.notify.clone());
                    self.exports
                        .spawn(export::run(source, export, path, notify));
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
                Command::Agents(task) => self.agents(task),
                Command::Quit => break,
            }
        }
        let exported = async { while self.exports.join_next().await.is_some() {} };
        // The user has already said where to save it.
        let _ = tokio::time::timeout(QUIT_GRACE, exported).await;
        // One that is stopped between two steps would lose the entry the user had. Each of its
        // programs has a time limit.
        while self.changes.join_next().await.is_some() {}
        self.release();
        self.service.close().await;
        (self.notify)(Message::Stopped);
    }

    fn agents(&mut self, task: agents::Task) {
        let notify = self.notify.clone();
        let is_change = task.is_change();
        let work = async move { notify(Message::Agents(task.run().await)) };
        if is_change {
            self.changes.spawn(work);
        } else {
            tokio::spawn(work);
        }
    }

    async fn apply(&mut self, draft: Draft, save: bool) {
        self.runs += 1;
        let mut wait = Wait {
            sent: self.sent.clone(),
            run: (!save).then_some(self.runs),
        };
        let target = resolve(draft.clone(), self.secrets.clone());
        let target = match wait.unless(target).await {
            Some(Ok(target)) => target,
            Some(Err(message)) => {
                (self.notify)(Message::Rejected(message));
                // As below: the list that failed is still the one to show.
                return self.list_projects();
            }
            None => return self.give_up(save),
        };
        if let Target::Local {
            database: DatabaseTarget::Sqlite { .. },
            ..
        } = target
        {
            // It waits for nobody, and given up half open it would lock its folder for the next.
            wait.run = None;
        }
        if self.service.has_moved_to(&target) {
            self.release();
        }
        let Some(prepared) = wait.unless(self.service.prepare(target)).await else {
            return self.give_up(save);
        };
        let changed = match prepared {
            Ok(prepared) => match self.change(draft, prepared, save, &wait).await {
                Some(changed) => changed,
                None => return,
            },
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
        // Only now: `Applied` empties the list of another database or server, and what is known
        // of its RAM. With nothing changed, this is "Try again" on a list that failed.
        self.list_projects();
        if let Some(source) = self.source.clone() {
            self.meter.follow(source, self.notify.clone());
        }
    }

    /// An `Apply` only ends with the app, which waits for no answer.
    fn give_up(&self, save: bool) {
        if !save {
            (self.notify)(Message::GivenUp);
        }
    }

    /// Runs what was `prepared` and saves it. All that can fail comes before the first change to
    /// what runs, so an error means that nothing changed, and so does `None`: the app quits while
    /// the keychain asks the user.
    async fn change(
        &mut self,
        draft: Draft,
        prepared: Prepared,
        save: bool,
        wait: &Wait,
    ) -> Option<Result<(Applied, Settings), ApplyError>> {
        let settings = if save {
            let before = Before::read(&self.config_dir);
            let settings = wait.unless(self.save(draft)).await;
            if let (None, Ok(before)) = (&settings, before) {
                if let Err(error) = before.put_back() {
                    eprintln!("settings: {error}");
                }
            }
            settings
        } else {
            Some(draft.saved())
        };
        let settings = match settings {
            Some(Ok(settings)) => settings,
            Some(Err(message)) => {
                prepared.discard().await;
                return Some(Err(ApplyError::NotSaved(message)));
            }
            None => {
                prepared.discard().await;
                return None;
            }
        };
        if prepared.applied() == Applied::Switched {
            self.release();
        }
        self.service.set_validate_on_load(settings.validate_on_load);
        let applied = self.service.install(prepared).await;
        // From what is saved: it names a database that was only typed until now.
        self.connection = Session::connection(&settings);
        if applied != Applied::Unchanged {
            self.replace_source();
        }
        Some(Ok((applied, settings)))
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
        self.fetches.clear();
        self.covers.clear();
        self.watches.clear();
        self.meter.stop();
        for (_, unload) in self.unloads.drain() {
            unload.abort();
        }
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
        // The project is wanted again. An unload that has begun ends before the first read.
        if let Some(unload) = self.unloads.remove(&project) {
            unload.abort();
        }
        self.covers.opened(&project);
        let watch = self.watches.entry(project.clone()).or_default();
        watch.follow(&project, source, self.notify.clone());
    }

    /// Ends what is done for a tab. A new one asks for its fonts and images again.
    fn close(&mut self, project: &str) {
        self.watches.remove(project);
        self.fetches.remove(project);
    }

    /// Takes a project out of RAM. What followed it ends first; the source then waits for a read
    /// that is on its way all the same.
    fn unload(&mut self, project: String) {
        self.close(&project);
        self.unloads.retain(|_, unload| !unload.is_finished());
        let Some(source) = self.source.clone() else {
            return;
        };
        let (id, done) = (project.clone(), self.meter.signal());
        let left = self.covers.unloaded(&project);
        let unload = tokio::spawn(async move {
            source.unload(&id).await;
            done.notify_one();
            let projects = source.projects().await.unwrap_or_default();
            let project = projects.iter().find(|project| project.project_id == id);
            // Without the list, what the window knows has to do.
            let _ = left.set(project.map_or(0, |project| project.revision));
        });
        if let Some(before) = self.unloads.insert(project, unload) {
            before.abort();
        }
        // The list on screen can be behind the last commits, and the window asks for covers by it
        // (`crate::covers::Covers::listed`).
        self.list_projects();
    }
}

/// Ends what waits for a server that does not answer, or for a keychain that asks the user.
struct Wait {
    sent: state::Receiver<Sent>,
    /// The turn of a `Start`, which ends for the next one; `None` goes on until the app quits.
    run: Option<u64>,
}

impl Wait {
    /// `work`, or `None` when it was ended: by the next `Start` or `Apply`, or because the app
    /// quits and it takes longer than [`QUIT_GRACE`] from then on.
    async fn unless<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut sent = self.sent.clone();
        let next = |sent: &Sent| self.run.is_some_and(|run| sent.runs > run);
        let mut work = std::pin::pin!(work);
        tokio::select! {
            biased;
            done = &mut work => return Some(done),
            sent = sent.wait_for(|sent| sent.quit || next(sent)) => {
                if sent.is_ok_and(|sent| !sent.quit) {
                    return None;
                }
            }
        }
        tokio::time::timeout(QUIT_GRACE, work).await.ok()
    }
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

#[cfg(test)]
mod tests;
#[cfg(test)]
mod unload_tests;
